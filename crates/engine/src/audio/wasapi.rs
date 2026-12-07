use super::devices;
use super::timeline::{AudioTimeline, RATE};
use crate::clock::TICKS_PER_SEC;
use crate::error::{EngineError, Result, WinContext};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;
use windows::core::{implement, w, Interface, HRESULT};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::{
    eCapture, eRender, ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioCaptureClient, IAudioClient, AUDCLNT_BUFFERFLAGS_SILENT,
    AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{CoInitializeEx, BLOB, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
    GetCurrentProcessId, WaitForSingleObject,
};
use windows::Win32::System::Variant::VT_BLOB;

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Loopback(Option<String>),
    AllButUs,
    Process(u32),
    Microphone(Option<String>),
}

struct Chunk {
    at: Option<i64>,
    samples: Vec<[f32; 2]>,
    frames: u32,
}

enum Reader {
    Device(IAudioCaptureClient),
    Eager(Collector),
}

pub struct CaptureStream {
    client: Option<IAudioClient>,
    reader: Reader,
    source: Source,
    device: String,
    anchored: bool,
}

unsafe impl Send for CaptureStream {}

fn format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
        nChannels: 2,
        nSamplesPerSec: RATE as u32,
        nAvgBytesPerSec: RATE as u32 * 8,
        nBlockAlign: 8,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

const BUFFER_TICKS: i64 = TICKS_PER_SEC;

impl CaptureStream {
    pub fn open(source: &Source) -> Result<Self> {
        let default_id = |flow| {
            devices::default_device(flow)
                .map(|d| devices::device_id(&d))
                .unwrap_or_default()
        };
        match source {
            Source::Process(pid) => return Self::eager(source, *pid, false, String::new()),
            Source::AllButUs => {
                let own = unsafe { GetCurrentProcessId() };
                return Self::eager(source, own, true, default_id(eRender));
            }
            Source::Loopback(None) => {
                let device = devices::default_device(eRender)?;
                if !devices::is_virtual(&device) {
                    let own = unsafe { GetCurrentProcessId() };
                    match Self::eager(source, own, true, devices::device_id(&device)) {
                        Ok(s) => return Ok(s),
                        Err(e) => log::info!("our own sounds will be recorded: {e}"),
                    }
                }
            }
            _ => {}
        }
        let convert = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        let (flow, id, flags, what) = match source {
            Source::Microphone(id) => (eCapture, id, convert, "Open microphone"),
            Source::Loopback(id) => (
                eRender,
                id,
                AUDCLNT_STREAMFLAGS_LOOPBACK | convert,
                "Open desktop audio",
            ),
            _ => return Err(EngineError::other("not a device")),
        };
        let d = devices::find(flow, id.as_deref())?;
        unsafe {
            let client: IAudioClient = d.Activate(CLSCTX_ALL, None).ctx(what)?;
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    flags,
                    BUFFER_TICKS,
                    0,
                    &format(),
                    None,
                )
                .ctx("Start audio capture")?;
            let capture = client.GetService().ctx("Start audio capture")?;
            client.Start().ctx("Start audio capture")?;
            Ok(Self {
                client: Some(client),
                reader: Reader::Device(capture),
                source: source.clone(),
                device: devices::device_id(&d),
                anchored: false,
            })
        }
    }

    fn eager(source: &Source, pid: u32, exclude: bool, device: String) -> Result<Self> {
        Ok(Self {
            client: None,
            reader: Reader::Eager(Collector::start(pid, exclude)?),
            source: source.clone(),
            device,
            anchored: false,
        })
    }

    pub fn exact(&self) -> bool {
        matches!(self.reader, Reader::Eager(_))
    }

    pub fn drain(&mut self, origin: i64, timeline: &mut AudioTimeline) -> Result<()> {
        let anchored = &mut self.anchored;
        let mut place = |at: Option<i64>, frames: u32, samples: Option<&[[f32; 2]]>| {
            let at = match at {
                None => (!*anchored).then(|| {
                    let now = crate::clock::now() - origin;
                    now * RATE / TICKS_PER_SEC - frames as i64
                }),
                Some(t) => Some((t - origin) * RATE / TICKS_PER_SEC),
            };
            *anchored = true;
            match samples {
                Some(s) => timeline.write(at, s.iter().copied()),
                None => timeline.write(at, (0..frames as usize).map(|_| [0.0; 2])),
            }
        };
        match &self.reader {
            Reader::Device(capture) => unsafe {
                read_packets(capture, |at, frames, samples| place(at, frames, samples))
            },
            Reader::Eager(c) => {
                for chunk in c.take()? {
                    let samples = (!chunk.samples.is_empty()).then_some(chunk.samples.as_slice());
                    place(chunk.at, chunk.frames, samples);
                }
                Ok(())
            }
        }
    }

    pub fn samples(&mut self, out: &mut Vec<[f32; 2]>) -> Result<()> {
        match &self.reader {
            Reader::Device(capture) => unsafe {
                read_packets(capture, |_, frames, samples| match samples {
                    Some(s) => out.extend_from_slice(s),
                    None => out.extend(std::iter::repeat_n([0.0; 2], frames as usize)),
                })
            },
            Reader::Eager(c) => {
                for chunk in c.take()? {
                    if chunk.samples.is_empty() {
                        out.extend(std::iter::repeat_n([0.0; 2], chunk.frames as usize));
                    } else {
                        out.extend_from_slice(&chunk.samples);
                    }
                }
                Ok(())
            }
        }
    }

    pub fn default_changed(&self) -> bool {
        let flow = match &self.source {
            Source::Loopback(None) | Source::AllButUs => eRender,
            Source::Microphone(None) => eCapture,
            _ => return false,
        };
        devices::default_device(flow).is_ok_and(|d| devices::device_id(&d) != self.device)
    }
}

impl Drop for CaptureStream {
    fn drop(&mut self) {
        if let Some(c) = &self.client {
            unsafe {
                let _ = c.Stop();
            }
        }
    }
}

unsafe fn read_packets(
    capture: &IAudioCaptureClient,
    mut each: impl FnMut(Option<i64>, u32, Option<&[[f32; 2]]>),
) -> Result<()> {
    loop {
        if capture.GetNextPacketSize().ctx("Read audio")? == 0 {
            return Ok(());
        }
        let mut data = std::ptr::null_mut();
        let (mut frames, mut flags, mut qpc) = (0u32, 0u32, 0u64);
        capture
            .GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut qpc))
            .ctx("Read audio")?;
        let untimed = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 || qpc == 0;
        let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
        let samples = (!silent)
            .then(|| std::slice::from_raw_parts(data as *const [f32; 2], frames as usize));
        each((!untimed).then_some(qpc as i64), frames, samples);
        capture.ReleaseBuffer(frames).ctx("Read audio")?;
    }
}

const MAX_WAITING: usize = 500;

#[derive(Default)]
struct Waiting {
    stop: AtomicBool,
    chunks: Mutex<VecDeque<Chunk>>,
    failed: Mutex<Option<EngineError>>,
}

struct Collector {
    waiting: Arc<Waiting>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Collector {
    fn start(pid: u32, exclude: bool) -> Result<Self> {
        let waiting = Arc::new(Waiting::default());
        let w = waiting.clone();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("audio-collect".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let stream = match open_process_loopback(pid, exclude) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                let _ = tx.send(Ok(()));
                let mut task = 0u32;
                let mmcss = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task);
                collect(&stream, &w);
                let _ = stream.client.Stop();
                if let Ok(h) = mmcss {
                    let _ = AvRevertMmThreadCharacteristics(h);
                }
            })?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| EngineError::other("Windows did not respond when opening game audio"))??;
        Ok(Self {
            waiting,
            thread: Some(thread),
        })
    }

    fn take(&self) -> Result<VecDeque<Chunk>> {
        if let Some(e) = self.waiting.failed.lock().take() {
            return Err(e);
        }
        Ok(std::mem::take(&mut *self.waiting.chunks.lock()))
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        self.waiting.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct ProcessLoopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    ready: HANDLE,
}

impl Drop for ProcessLoopback {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.ready);
        }
    }
}

unsafe fn open_process_loopback(pid: u32, exclude: bool) -> Result<ProcessLoopback> {
    let client = activate_process_loopback(pid, exclude)?;
    client
        .Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            BUFFER_TICKS,
            0,
            &format(),
            None,
        )
        .ctx("Start game audio")?;
    let ready = CreateEventW(None, false, false, None).ctx("Start game audio")?;
    let capture = match client.GetService() {
        Ok(c) => c,
        Err(source) => {
            let _ = CloseHandle(ready);
            return Err(source).ctx("Start game audio");
        }
    };
    let stream = ProcessLoopback {
        client,
        capture,
        ready,
    };
    stream.client.SetEventHandle(ready).ctx("Start game audio")?;
    stream.client.Start().ctx("Start game audio")?;
    Ok(stream)
}

unsafe fn collect(stream: &ProcessLoopback, waiting: &Waiting) {
    while !waiting.stop.load(Relaxed) {
        WaitForSingleObject(stream.ready, 100);
        let result = read_packets(&stream.capture, |at, frames, samples| {
            let chunk = Chunk {
                at,
                samples: samples.map(<[_]>::to_vec).unwrap_or_default(),
                frames,
            };
            let mut all = waiting.chunks.lock();
            if all.len() >= MAX_WAITING {
                all.pop_front();
            }
            all.push_back(chunk);
        });
        if let Err(e) = result {
            *waiting.failed.lock() = Some(e);
            return;
        }
    }
}

pub fn device_lost(e: &EngineError) -> bool {
    matches!(e, EngineError::Windows { source, .. } if source.code() == AUDCLNT_E_DEVICE_INVALIDATED)
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(std::sync::mpsc::SyncSender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(
        &self,
        _: windows::core::Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.try_send(());
        Ok(())
    }
}

fn activate_process_loopback(pid: u32, exclude: bool) -> Result<IAudioClient> {
    unsafe {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: if exclude {
                        PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
                    } else {
                        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
                    },
                },
            },
        };
        let variant = ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 {
                        blob: BLOB {
                            cbSize: std::mem::size_of_val(&params) as u32,
                            pBlobData: &mut params as *mut _ as *mut u8,
                        },
                    },
                }),
            },
        });
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let handler: IActivateAudioInterfaceCompletionHandler = Activated(tx).into();
        let op = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*variant),
            &handler,
        )
        .ctx("Open game audio")?;
        rx.recv_timeout(Duration::from_secs(3))
            .map_err(|_| EngineError::other("Windows did not respond when opening game audio"))?;
        let mut hr = HRESULT(0);
        let mut unknown = None;
        op.GetActivateResult(&mut hr, &mut unknown)
            .ctx("Open game audio")?;
        hr.ok().ctx("Open game audio")?;
        unknown
            .ok_or_else(|| EngineError::other("Windows returned no audio interface"))?
            .cast()
            .ctx("Open game audio")
    }
}
