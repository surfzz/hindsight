use crate::audio::wasapi::Source;
use crate::audio::worker::{self, AudioPlan, Controls};
pub use crate::audio::worker::AudioTracks;
use crate::capture::{self, BlackProbe, CaptureMethod, CaptureOptions, Fault, FrameSource, NoSource};
use crate::clock::{self, HighResTimer, TICKS_PER_SEC};
use crate::convert::{output_size, Converter};
use crate::d3d::D3d;
use crate::encode::nal::{NalCodec, ParameterSets};
use crate::encode::video::{VideoEncoder, VideoSettings};
use crate::encode::{self, EncoderPreference, VideoCodec};
use crate::error::{EngineError, Result};
use crate::grade::{Grade, Grader, Overlay, OverlayKey};
use crate::picture::Animation;
use crate::mux::{self, RecordingWriter, WrittenFile};
use crate::packet::{Packet, Payload, TrackCodec, TrackInfo};
use crate::ring::{ReplayRing, RingInfo, Spooler};
use crate::stats::{Stats, StatsSnapshot};
use crate::targets::{self, CaptureTarget};
use crossbeam_channel::{unbounded, Receiver, Sender};
use parking_lot::Mutex;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::w;
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, GetCurrentThread,
    SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
};

#[derive(Debug, Clone)]
pub struct VideoConfig {
    pub target: CaptureTarget,
    pub method: CaptureMethod,
    pub max_height: Option<u32>,
    pub fps: u32,
    pub codec: VideoCodec,
    pub encoder: EncoderPreference,
    pub bitrate_kbps: u32,
    pub quality_vs_speed: u32,
    pub gop_seconds: u32,
    pub min_qp: u32,
    pub cursor: bool,
    pub gpu_priority: i32,
    pub grade: Grade,
}

#[derive(Debug, Clone)]
pub struct AudioConfig {
    pub desktop: Option<Source>,
    pub microphone: Option<Source>,
    pub mic_muted: bool,
    pub desktop_gain: f32,
    pub mic_gain: f32,
    pub tracks: AudioTracks,
    pub bitrate_kbps: u32,
}

#[derive(Debug, Clone)]
pub enum BufferStorage {
    Memory,
    Disk(PathBuf),
}

#[derive(Debug, Clone)]
pub struct BufferConfig {
    pub seconds: u32,
    pub max_bytes: usize,
    pub storage: BufferStorage,
}

#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub video: VideoConfig,
    pub audio: AudioConfig,
    pub buffer: Option<BufferConfig>,
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    TargetLost,
    Failed { message: String, recoverable: bool },
    RecordingFailed { message: String },
}

pub type EventSink = Arc<dyn Fn(EngineEvent) + Send + Sync>;

#[derive(Default)]
struct CaptureControl {
    refresh: Mutex<Option<String>>,
    fault: Mutex<Option<Fault>>,
    grade: Mutex<Grade>,
    /// The user's own picture, drawn first.
    picture: Mutex<Option<Overlay>>,
    /// The keys and mouse the user chose to show, drawn over the picture.
    input: Mutex<Option<Overlay>>,
    /// Now playing, drawn on top.
    overlay: Mutex<Option<Overlay>>,
    /// When the picture moves: all its frames and when it started.
    moving: Mutex<Option<(Arc<Animation>, i64)>>,
}

impl CaptureControl {
    fn layers(&self) -> [Option<Overlay>; 3] {
        let visible = |o: &Option<Overlay>| o.clone().filter(|o| o.alpha > 0.002);
        let mut picture = visible(&self.picture.lock());
        if let (Some(p), Some((frames, start))) = (picture.as_mut(), self.moving.lock().as_ref()) {
            let ms = (clock::now() - start).max(0) / (TICKS_PER_SEC / 1000);
            if let Some(frame) = frames.frame_at(ms as u64) {
                p.image = frame.clone();
            }
        }
        [picture, visible(&self.input.lock()), visible(&self.overlay.lock())]
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub encoder: String,
    pub hardware: bool,
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub capture: String,
    pub gpu: String,
    pub audio_tracks: Vec<String>,
}

pub struct Replay {
    ring: Arc<ReplayRing>,
    tracks: Arc<Mutex<Option<Vec<TrackInfo>>>>,
    origin: i64,
    force_key: Arc<AtomicBool>,
    saved_until: AtomicI64,
}

const NEVER: i64 = i64::MIN;
const SHORTEST_FRESH: f64 = 1.0;

impl Replay {
    pub fn info(&self) -> RingInfo {
        self.ring.info()
    }

    fn after(&self, fresh: bool) -> Option<i64> {
        let t = self.saved_until.load(Relaxed);
        (fresh && t != NEVER).then_some(t)
    }

    pub fn available(&self, fresh: bool) -> f64 {
        self.ring.seconds_since(self.after(fresh))
    }

    pub fn grab(self: &Arc<Self>, seconds: u32, fresh: bool) -> Result<PendingReplay> {
        let pressed = clock::now() - self.origin;
        let after = self.after(fresh);
        if after.is_some() && self.available(fresh) < SHORTEST_FRESH {
            return Err(EngineError::AlreadySaved);
        }
        let packets = self
            .ring
            .snapshot(seconds, after)
            .ok_or(EngineError::BufferEmpty)?;
        let before = self.saved_until.swap(pressed, Relaxed);
        self.force_key.store(true, Relaxed);
        Ok(PendingReplay {
            replay: self.clone(),
            packets,
            pressed,
            seconds,
            after,
            before,
            fresh,
        })
    }

    pub fn save(self: &Arc<Self>, seconds: u32, fresh: bool, path: &Path) -> Result<WrittenFile> {
        self.grab(seconds, fresh)?.write(path)
    }
}

pub struct PendingReplay {
    replay: Arc<Replay>,
    packets: Vec<Vec<Packet>>,
    pressed: i64,
    seconds: u32,
    after: Option<i64>,
    before: i64,
    fresh: bool,
}

impl PendingReplay {
    pub fn write(mut self, path: &Path) -> Result<WrittenFile> {
        let result = self.write_file(path);
        let replay = &self.replay;
        if result.is_err() {
            let _ = replay.saved_until.compare_exchange(
                self.pressed,
                self.before,
                Relaxed,
                Relaxed,
            );
        } else if self.fresh {
            replay.ring.forget_before(self.pressed);
        }
        result
    }

    fn write_file(&mut self, path: &Path) -> Result<WrittenFile> {
        let replay = &self.replay;
        let tracks = replay
            .tracks
            .lock()
            .clone()
            .ok_or(EngineError::BufferEmpty)?;
        std::thread::sleep(Duration::from_millis(150));
        if let Some(later) = replay.ring.snapshot(self.seconds, self.after) {
            for (have, more) in self.packets.iter_mut().zip(later) {
                extend_until(have, more, self.pressed);
            }
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        mux::write_clip(path, &tracks, &self.packets)
    }
}

fn extend_until(have: &mut Vec<Packet>, more: Vec<Packet>, end: i64) {
    let last = have.last().map_or(i64::MIN, |p| p.pts);
    have.extend(more.into_iter().filter(|p| p.pts > last && p.pts <= end));
}

enum WriterMessage {
    Packet(Packet),
    Finish(Sender<Result<WrittenFile>>),
}

struct ActiveRecording {
    tx: Sender<WriterMessage>,
    path: PathBuf,
    paused: bool,
    waiting_for_key: bool,
    video_start: Option<i64>,
    video_end: i64,
    cut_at: i64,
    resume_at: i64,
    offset_before: i64,
    offset: i64,
    stop_at: Option<i64>,
    failed: Arc<AtomicBool>,
    bytes: Arc<std::sync::atomic::AtomicU64>,
}

impl ActiveRecording {
    fn accept(&mut self, p: &Packet) -> Option<Packet> {
        if p.track == 0 {
            if self.stop_at.is_some() || self.paused {
                return None;
            }
            if self.waiting_for_key {
                if !p.keyframe {
                    return None;
                }
                self.waiting_for_key = false;
                self.cut_at = self.video_end;
                self.offset_before = self.offset;
                self.offset += p.pts - self.video_end;
                self.resume_at = p.pts;
            }
            if self.video_start.is_none() && p.keyframe {
                self.video_start = Some(p.pts);
            }
            self.video_end = p.pts + p.duration;
            let mut out = p.clone();
            out.pts -= self.offset;
            return Some(out);
        }
        if let Some(stop) = self.stop_at {
            if p.pts >= stop {
                return None;
            }
        }
        let offset = if p.pts >= self.resume_at {
            if (self.paused || self.waiting_for_key) && p.pts >= self.video_end {
                return None;
            }
            self.offset
        } else if p.pts < self.cut_at {
            self.offset_before
        } else {
            return None;
        };
        let mut out = p.clone();
        out.pts -= offset;
        Some(out)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStatus {
    pub path: PathBuf,
    pub seconds: f64,
    pub paused: bool,
    pub bytes: u64,
}

struct Hub {
    ring: Option<Arc<ReplayRing>>,
    tracks: Arc<Mutex<Option<Vec<TrackInfo>>>>,
    recording: Mutex<Option<ActiveRecording>>,
    force_key: Arc<AtomicBool>,
}

impl Hub {
    fn deliver(&self, packet: Packet) {
        if let Some(rec) = self.recording.lock().as_mut() {
            if let Some(p) = rec.accept(&packet) {
                let _ = rec.tx.send(WriterMessage::Packet(p));
            }
        }
        if let Some(ring) = &self.ring {
            ring.push(packet);
        }
    }
}

pub struct Recorder {
    hub: Arc<Hub>,
    stats: Arc<Stats>,
    controls: Arc<Controls>,
    capture: Arc<CaptureControl>,
    stop: Arc<AtomicBool>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    _spooler: Option<Spooler>,
    replay: Option<Arc<Replay>>,
    info: SessionInfo,
    events: EventSink,
    origin: i64,
}

impl Recorder {
    pub fn start(config: SessionConfig, events: EventSink) -> Result<Self> {
        encode::init_media_foundation()?;
        let v = &config.video;
        let adapter = capture::adapter_for(&v.target)?;
        let d3d = D3d::new(&adapter, v.gpu_priority)?;
        let options = CaptureOptions {
            method: v.method,
            cursor: v.cursor,
            fps: v.fps,
        };
        let source = capture::open(&d3d, &v.target, &options)?;
        let (sw, sh) = source.size();
        let (width, height) = output_size(sw, sh, v.max_height);
        let encoder = VideoEncoder::open(
            &d3d,
            &VideoSettings {
                width,
                height,
                fps: v.fps,
                codec: v.codec,
                preference: v.encoder,
                bitrate_kbps: v.bitrate_kbps,
                quality_vs_speed: v.quality_vs_speed,
                gop_seconds: v.gop_seconds,
                min_qp: v.min_qp,
            },
        )?;
        let converter = Converter::new(&d3d, width, height, v.fps)?;

        let plan = AudioPlan {
            desktop: config.audio.desktop.clone(),
            microphone: config.audio.microphone.clone(),
            tracks: config.audio.tracks,
            bitrate_kbps: config.audio.bitrate_kbps,
        };
        let (audio_infos, audio_worker) = match worker::prepare(&plan) {
            Ok((infos, w)) => (infos, Some(w)),
            Err(e) => {
                log::error!("audio disabled: {e}");
                (Vec::new(), None)
            }
        };

        let info = SessionInfo {
            encoder: encoder.info().label.clone(),
            hardware: encoder.info().hardware,
            codec: encoder.info().codec,
            width,
            height,
            fps: v.fps,
            bitrate_kbps: v.bitrate_kbps,
            capture: source.name().to_string(),
            gpu: d3d.info.name.clone(),
            audio_tracks: audio_infos.iter().map(|t| t.name.clone()).collect(),
        };

        let origin = clock::now();
        let tracks = Arc::new(Mutex::new(None));
        let mut spooler = None;
        let ring = match &config.buffer {
            Some(b) => {
                let ring = Arc::new(ReplayRing::new(
                    1 + audio_infos.len(),
                    b.seconds,
                    b.max_bytes,
                ));
                if let BufferStorage::Disk(dir) = &b.storage {
                    spooler = Some(Spooler::start(ring.clone(), dir)?);
                }
                Some(ring)
            }
            None => None,
        };
        let force_key = Arc::new(AtomicBool::new(false));
        let replay = ring.clone().map(|ring| {
            Arc::new(Replay {
                ring,
                tracks: tracks.clone(),
                origin,
                force_key: force_key.clone(),
                saved_until: AtomicI64::new(NEVER),
            })
        });
        let hub = Arc::new(Hub {
            ring,
            tracks,
            recording: Mutex::new(None),
            force_key,
        });
        let stats = Arc::new(Stats::default());
        let controls = Arc::new(Controls::new(
            config.audio.mic_gain,
            config.audio.desktop_gain,
            config.audio.mic_muted,
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let capture = Arc::new(CaptureControl::default());
        *capture.grade.lock() = v.grade.clone();

        let audio_thread = match audio_worker {
            Some(w) if !audio_infos.is_empty() => {
                let (hub, stats, controls) = (hub.clone(), stats.clone(), controls.clone());
                Some(
                    std::thread::Builder::new()
                        .name("audio".into())
                        .spawn(move || {
                            let _ = encode::init_media_foundation();
                            unsafe {
                                let _ = SetThreadPriority(
                                    GetCurrentThread(),
                                    THREAD_PRIORITY_ABOVE_NORMAL,
                                );
                            }
                            if let Err(e) =
                                w.run(origin, controls, stats, |p| hub.deliver(p))
                            {
                                log::error!("audio stopped: {e}");
                            }
                        })?,
                )
            }
            _ => None,
        };

        let video_thread = {
            let pipeline = VideoPipeline {
                probe: BlackProbe::new(&d3d),
                d3d: d3d.clone(),
                target: v.target.clone(),
                options,
                control: capture.clone(),
                source,
                converter,
                grader: None,
                grader_failed: false,
                applied: Look { grade: v.grade.clone(), overlay: [None, None, None] },
                last_frame: None,
                held: None,
                encoder,
                hub: hub.clone(),
                stats: stats.clone(),
                stop: stop.clone(),
                audio_infos,
                fps: v.fps as i64,
                gop_ticks: v.gop_seconds.max(1) as i64 * TICKS_PER_SEC,
                origin,
            };
            let sink = events.clone();
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("video".into())
                .spawn(move || {
                    let _ = encode::init_media_foundation();
                    match pipeline.run() {
                        Ok(Exit::Stopped) => {}
                        Ok(Exit::TargetLost) => sink(EngineEvent::TargetLost),
                        Err(e) => {
                            log::error!("capture stopped: {e}");
                            sink(EngineEvent::Failed {
                                recoverable: e.is_device_lost()
                                    || matches!(e, EngineError::Windows { .. }),
                                message: e.to_string(),
                            });
                        }
                    }
                    stop.store(true, Relaxed);
                })?
        };

        Ok(Self {
            hub,
            stats,
            controls,
            capture,
            stop,
            threads: Mutex::new(std::iter::once(video_thread).chain(audio_thread).collect()),
            _spooler: spooler,
            replay,
            info,
            events,
            origin,
        })
    }

    pub fn info(&self) -> &SessionInfo {
        &self.info
    }

    pub fn is_running(&self) -> bool {
        !self.stop.load(Relaxed)
    }

    pub fn replay(&self) -> Option<Arc<Replay>> {
        self.replay.clone()
    }

    pub fn stats(&self) -> StatsSnapshot {
        self.stats.snapshot()
    }

    pub fn uptime_seconds(&self) -> f64 {
        (clock::now() - self.origin) as f64 / TICKS_PER_SEC as f64
    }

    pub fn buffer_info(&self) -> RingInfo {
        self.hub.ring.as_ref().map(|r| r.info()).unwrap_or_default()
    }

    pub fn set_buffer_limits(&self, seconds: u32, max_bytes: usize) {
        if let Some(r) = &self.hub.ring {
            r.set_limits(seconds, max_bytes);
        }
    }

    pub fn refresh_capture(&self, reason: &str) {
        *self.capture.refresh.lock() = Some(reason.to_string());
    }

    pub fn simulate(&self, fault: Fault) {
        log::info!("capture: simulating {fault:?}");
        *self.capture.fault.lock() = Some(fault);
    }

    pub fn set_mic_muted(&self, muted: bool) {
        self.controls.mic_muted.store(muted, Relaxed);
    }

    pub fn set_desktop_muted(&self, muted: bool) {
        self.controls.desktop_muted.store(muted, Relaxed);
    }

    pub fn set_grade(&self, grade: Grade) {
        *self.capture.grade.lock() = grade;
    }

    pub fn set_overlay(&self, overlay: Option<Overlay>) {
        *self.capture.overlay.lock() = overlay;
    }

    /// The input overlay (keys and mouse), burned in between the picture and the now playing card.
    pub fn set_input(&self, input: Option<Overlay>) {
        *self.capture.input.lock() = input;
    }

    /// The user's picture, burned into every frame from now on, under the now playing card.
    pub fn set_picture(&self, picture: Option<Overlay>) {
        self.set_moving_picture(picture, None);
    }

    /// Like [`Self::set_picture`], for a picture that moves: each frame of `frames` is drawn in
    /// turn, looping, in place of the picture's own image. Setting the same animation again, for
    /// example after a size change, keeps it running where it was.
    pub fn set_moving_picture(&self, picture: Option<Overlay>, frames: Option<Arc<Animation>>) {
        let mut moving = self.capture.moving.lock();
        let same = matches!((moving.as_ref(), frames.as_ref()), (Some((a, _)), Some(b)) if Arc::ptr_eq(a, b));
        if !same {
            *moving = frames.map(|f| (f, clock::now()));
        }
        *self.capture.picture.lock() = picture;
    }

    pub fn set_app_gains(&self, gains: std::collections::HashMap<String, f32>) {
        *self.controls.apps.lock() = Arc::new(gains);
    }

    pub fn set_gains(&self, desktop: f32, mic: f32) {
        self.controls.desktop_gain.store(desktop.to_bits(), Relaxed);
        self.controls.mic_gain.store(mic.to_bits(), Relaxed);
    }

    pub fn start_recording(&self, path: &Path) -> Result<()> {
        if !self.is_running() {
            return Err(EngineError::NotRunning);
        }
        if self.hub.recording.lock().is_some() {
            return Err(EngineError::AlreadyRecording);
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let deadline = clock::now() + 4 * TICKS_PER_SEC;
        let tracks = loop {
            if let Some(t) = self.hub.tracks.lock().clone() {
                break t;
            }
            if clock::now() > deadline || !self.is_running() {
                return Err(EngineError::other(
                    "The capture source is not delivering any frames yet.",
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let writer = RecordingWriter::create(path, &tracks)?;
        let (tx, rx) = unbounded();
        let failed = Arc::new(AtomicBool::new(false));
        let bytes = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (flag, counter, events) = (failed.clone(), bytes.clone(), self.events.clone());
        std::thread::Builder::new()
            .name("recording-writer".into())
            .spawn(move || write_recording(writer, rx, flag, counter, events))?;
        let mut slot = self.hub.recording.lock();
        if slot.is_some() {
            return Err(EngineError::AlreadyRecording);
        }
        *slot = Some(ActiveRecording {
            tx,
            path: path.to_path_buf(),
            paused: false,
            waiting_for_key: false,
            video_start: None,
            video_end: 0,
            cut_at: i64::MIN / 2,
            resume_at: i64::MIN / 2,
            offset_before: 0,
            offset: 0,
            stop_at: None,
            failed,
            bytes,
        });
        self.hub.force_key.store(true, Relaxed);
        Ok(())
    }

    pub fn pause_recording(&self, paused: bool) -> Result<()> {
        let mut slot = self.hub.recording.lock();
        let rec = slot.as_mut().ok_or(EngineError::NotRecording)?;
        if rec.paused == paused {
            return Ok(());
        }
        rec.paused = paused;
        if !paused {
            rec.waiting_for_key = rec.video_end > 0;
            self.hub.force_key.store(true, Relaxed);
        }
        Ok(())
    }

    pub fn recording(&self) -> Option<RecordingStatus> {
        let slot = self.hub.recording.lock();
        let rec = slot.as_ref()?;
        let written = match rec.video_start {
            Some(start) => (rec.video_end - rec.offset - start).max(0),
            None => 0,
        };
        Some(RecordingStatus {
            path: rec.path.clone(),
            seconds: written as f64 / TICKS_PER_SEC as f64,
            paused: rec.paused,
            bytes: rec.bytes.load(Relaxed),
        })
    }

    pub fn stop_recording(&self) -> Result<WrittenFile> {
        {
            let mut slot = self.hub.recording.lock();
            let rec = slot.as_mut().ok_or(EngineError::NotRecording)?;
            rec.stop_at = Some(rec.video_end);
        }
        if self.is_running() {
            std::thread::sleep(Duration::from_millis(160));
        }
        let rec = self
            .hub
            .recording
            .lock()
            .take()
            .ok_or(EngineError::NotRecording)?;
        let (tx, rx) = unbounded();
        rec.tx
            .send(WriterMessage::Finish(tx))
            .map_err(|_| EngineError::other("The recording writer stopped unexpectedly."))?;
        let result = rx
            .recv_timeout(Duration::from_secs(60))
            .map_err(|_| EngineError::other("The recording could not be finalized in time."))?;
        if rec.failed.load(Relaxed) {
            log::warn!("recording ended early: {}", rec.path.display());
        }
        result
    }

    pub fn stop(&self) {
        if self.hub.recording.lock().is_some() {
            if let Err(e) = self.stop_recording() {
                log::error!("could not finalize recording: {e}");
            }
        }
        self.stop.store(true, Relaxed);
        self.controls.stop.store(true, Relaxed);
        let threads = std::mem::take(&mut *self.threads.lock());
        for t in threads {
            let _ = t.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

fn write_recording(
    mut writer: RecordingWriter,
    rx: Receiver<WriterMessage>,
    failed: Arc<AtomicBool>,
    bytes: Arc<std::sync::atomic::AtomicU64>,
    events: EventSink,
) {
    let mut broken = false;
    while let Ok(first) = rx.recv() {
        let mut next = Some(first);
        while let Some(message) = next {
            match message {
                WriterMessage::Packet(p) => {
                    if !broken {
                        if let Err(e) = writer.push(p) {
                            broken = true;
                            failed.store(true, Relaxed);
                            events(EngineEvent::RecordingFailed {
                                message: e.to_string(),
                            });
                        }
                    }
                }
                WriterMessage::Finish(reply) => {
                    let _ = reply.send(writer.finish());
                    return;
                }
            }
            next = rx.try_recv().ok();
        }
        bytes.store(writer.bytes(), Relaxed);
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = writer.finish();
}

enum Exit {
    Stopped,
    TargetLost,
}

#[derive(Clone, PartialEq)]
struct Look {
    grade: Grade,
    overlay: [Option<OverlayKey>; 3],
}

struct VideoPipeline {
    d3d: D3d,
    target: CaptureTarget,
    options: CaptureOptions,
    control: Arc<CaptureControl>,
    probe: BlackProbe,
    source: Box<dyn FrameSource>,
    converter: Converter,
    grader: Option<Grader>,
    grader_failed: bool,
    applied: Look,
    last_frame: Option<capture::Frame>,
    /// Our own copy of the last frame, for sources whose frames are only borrowed.
    held: Option<windows::Win32::Graphics::Direct3D11::ID3D11Texture2D>,
    encoder: VideoEncoder,
    hub: Arc<Hub>,
    stats: Arc<Stats>,
    stop: Arc<AtomicBool>,
    audio_infos: Vec<TrackInfo>,
    fps: i64,
    gop_ticks: i64,
    origin: i64,
}

struct Slot {
    texture: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    in_flight: u32,
}

const SLOTS: usize = 10;

impl VideoPipeline {
    fn graded(
        &mut self,
        texture: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
        size: (u32, u32),
        crop: Option<windows::Win32::Foundation::RECT>,
    ) -> windows::Win32::Graphics::Direct3D11::ID3D11Texture2D {
        let grade = self.control.grade.lock().clone();
        let layers = self.control.layers();
        self.applied = Look { grade: grade.clone(), overlay: layers.each_ref().map(|o| o.as_ref().map(Overlay::key)) };
        if (grade.is_neutral() && layers.iter().all(Option::is_none)) || self.grader_failed {
            return texture.clone();
        }
        if self.grader.is_none() {
            match Grader::new(&self.d3d) {
                Ok(g) => self.grader = Some(g),
                Err(e) => {
                    log::warn!("capture: color settings are not available: {e}");
                    self.grader_failed = true;
                    return texture.clone();
                }
            }
        }
        let Some(grader) = self.grader.as_mut() else {
            return texture.clone();
        };
        match grader.apply(texture, size, crop, grade, &[layers[0].as_ref(), layers[1].as_ref(), layers[2].as_ref()]) {
            Ok(t) => t,
            Err(e) => {
                log::warn!("capture: color settings failed: {e}");
                self.grader_failed = true;
                texture.clone()
            }
        }
    }

    fn look(&self) -> Look {
        Look {
            grade: self.control.grade.lock().clone(),
            overlay: self.control.layers().each_ref().map(|o| o.as_ref().map(Overlay::key)),
        }
    }

    fn run(mut self) -> Result<Exit> {
        let mut task = 0u32;
        let mmcss = unsafe { AvSetMmThreadCharacteristicsW(w!("Capture"), &mut task) };
        if mmcss.is_err() {
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
            }
        }
        let result = self.pace();
        if let Err(e) = &result {
            if e.is_device_lost() {
                let why = unsafe { self.d3d.device.GetDeviceRemovedReason() };
                log::error!("capture: graphics device lost ({:?})", why.err().map(|e| e.code()));
            }
        }
        if let Ok(h) = mmcss {
            unsafe {
                let _ = AvRevertMmThreadCharacteristics(h);
            }
        }
        result
    }

    fn frame_time(&self, n: i64) -> i64 {
        (n as i128 * TICKS_PER_SEC as i128 / self.fps as i128) as i64
    }

    fn pace(&mut self) -> Result<Exit> {
        let timer =
            HighResTimer::new().map_err(|e| EngineError::other(format!("Frame timer: {e}")))?;
        let mut slots: Vec<Slot> = Vec::with_capacity(SLOTS);
        let mut current: Option<usize> = None;
        let mut n: i64 = (clock::now() - self.origin) * self.fps / TICKS_PER_SEC + 1;
        let mut last_key_request = -self.gop_ticks;
        let mut last_new_frame: i64 = 0;
        let mut closed_check: i64 = 0;
        let mut watch = Watch::new(clock::now());
        loop {
            timer.sleep_until(self.origin + self.frame_time(n));
            if self.stop.load(Relaxed) {
                return Ok(Exit::Stopped);
            }
            let woke = clock::now();
            let late = (woke - self.origin) * self.fps / TICKS_PER_SEC - n;
            if late > 0 {
                self.stats.dropped_late.fetch_add(late as u64, Relaxed);
                n += late;
            }
            let pts = self.frame_time(n);
            let duration = self.frame_time(n + 1) - pts;

            self.encoder.poll()?;
            for slot in self.encoder.take_released() {
                if let Some(s) = slots.get_mut(slot) {
                    s.in_flight = s.in_flight.saturating_sub(1);
                }
            }
            self.collect();

            let fault = self.control.fault.lock().take();
            match fault {
                Some(Fault::Freeze) => watch.frozen = true,
                Some(Fault::Black) => watch.blacked = true,
                Some(Fault::Lost) => self.source.lose(),
                Some(Fault::DeviceLost) => return Err(EngineError::DeviceLost),
                None => {}
            }
            let refresh = self.control.refresh.lock().take();
            if let Some(reason) = refresh {
                if !self.reopen(&mut watch, woke, &reason, true)? {
                    return Ok(Exit::TargetLost);
                }
            }

            if woke - closed_check > TICKS_PER_SEC / 4 {
                closed_check = woke;
                let reason = if self.source.closed() {
                    match &self.target {
                        CaptureTarget::Monitor { device }
                            if targets::find_monitor(device.as_deref()).is_some() =>
                        {
                            Some("Windows closed the capture".to_string())
                        }
                        _ => return Ok(Exit::TargetLost),
                    }
                } else if watch.failing_since.is_some() {
                    Some("the last attempt failed".to_string())
                } else if self.idle() {
                    None
                } else {
                    watch.check(woke, &mut self.probe)
                };
                if let Some(reason) = reason {
                    if !self.reopen(&mut watch, woke, &reason, false)? {
                        return Ok(Exit::TargetLost);
                    }
                }
                self.stats
                    .captured
                    .store(self.source.captured(), Relaxed);
            }

            let mut submit = None;
            if self.encoder.can_accept() {
                let fresh = self.next_frame(&mut watch, woke)?;
                if let Some(f) = &fresh {
                    if self.source.keeps_latest() {
                        self.last_frame = fresh.clone();
                    } else {
                        // A moving picture, or keys pressed over a desktop that stays still, has
                        // to be drawn again on the same frame, and desktop duplication takes its
                        // frame back, so keep a copy. The picture may arrive after the last new
                        // frame did, so the copy is kept whether or not anything moves yet.
                        self.last_frame = match self.hold(f) {
                            Ok(copy) => Some(copy),
                            Err(e) => {
                                log::warn!("capture: could not keep the last frame: {e}");
                                None
                            }
                        };
                    }
                }
                let regrade = fresh.is_none()
                    && current.is_some()
                    && self.look() != self.applied;
                let frame = if regrade { self.last_frame.clone() } else { fresh };
                if let Some(frame) = frame {
                    let mut free = slots
                        .iter()
                        .enumerate()
                        .position(|(i, s)| s.in_flight == 0 && Some(i) != current);
                    if free.is_none() && slots.len() < SLOTS {
                        slots.push(Slot {
                            texture: self.converter.create_output()?,
                            in_flight: 0,
                        });
                        free = Some(slots.len() - 1);
                    }
                    match free {
                        Some(i) => {
                            let texture = slots[i].texture.clone();
                            let source = self.graded(&frame.texture, frame.size, frame.crop);
                            self.converter
                                .convert(&source, frame.size, frame.crop, &texture)?;
                            current = Some(i);
                            submit = Some(i);
                            last_new_frame = pts;
                            if woke >= watch.probe_at {
                                watch.probe_at = woke + PROBE_EVERY;
                                if let Err(e) = self.probe.sample(&frame.texture, frame.crop) {
                                    log::warn!("capture: black check failed: {e}");
                                }
                            }
                        }
                        None => {
                            self.stats.dropped_encoder.fetch_add(1, Relaxed);
                        }
                    }
                } else if let Some(i) = current {
                    let still = pts - last_new_frame > TICKS_PER_SEC / 2;
                    if !still || n % (self.fps / 10).max(1) == 0 {
                        self.stats.repeated.fetch_add(1, Relaxed);
                        submit = Some(i);
                    }
                }
            } else if current.is_some() {
                self.stats.dropped_encoder.fetch_add(1, Relaxed);
            }

            if let Some(i) = submit {
                let want_key = self.hub.force_key.swap(false, Relaxed)
                    || pts - last_key_request >= self.gop_ticks;
                if want_key {
                    last_key_request = pts;
                }
                slots[i].in_flight += 1;
                let texture = slots[i].texture.clone();
                self.encoder.submit(&texture, i, pts, duration, want_key)?;
                self.stats.encoded.fetch_add(1, Relaxed);
                self.collect();
            }

            let spent = ((clock::now() - woke) / 10) as u32;
            let avg = self.stats.frame_cpu_us.load(Relaxed);
            self.stats
                .frame_cpu_us
                .store((avg * 31 + spent) / 32, Relaxed);
            n += 1;
        }
    }

    fn idle(&self) -> bool {
        matches!(self.target, CaptureTarget::Window { hwnd } if targets::is_minimized(hwnd))
    }

    /// Copies `frame` into a texture of our own that stays valid after the source moves on.
    fn hold(&mut self, frame: &capture::Frame) -> Result<capture::Frame> {
        use windows::Win32::Graphics::Direct3D11::*;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { frame.texture.GetDesc(&mut desc) };
        let fits = |t: &ID3D11Texture2D| {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            unsafe { t.GetDesc(&mut d) };
            (d.Width, d.Height, d.Format, d.MipLevels, d.SampleDesc.Count)
                == (desc.Width, desc.Height, desc.Format, desc.MipLevels, desc.SampleDesc.Count)
        };
        let texture = match self.held.clone().filter(fits) {
            Some(t) => t,
            None => {
                let mut d = desc;
                d.Usage = D3D11_USAGE_DEFAULT;
                d.BindFlags = (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32;
                d.CPUAccessFlags = 0;
                d.MiscFlags = 0;
                d.ArraySize = 1;
                let mut tex = None;
                unsafe { self.d3d.device.CreateTexture2D(&d, None, Some(&mut tex)) }
                    .map_err(|source| EngineError::Windows { context: "Create held frame", source })?;
                let t = tex.ok_or_else(|| EngineError::other("Create held frame: no texture"))?;
                self.held = Some(t.clone());
                t
            }
        };
        unsafe { self.d3d.context.CopyResource(&texture, &frame.texture) };
        Ok(capture::Frame { texture, size: frame.size, crop: frame.crop })
    }

    fn next_frame(&mut self, watch: &mut Watch, now: i64) -> Result<Option<capture::Frame>> {
        let Some(mut frame) = self.source.latest()? else {
            return Ok(None);
        };
        if watch.frozen {
            return Ok(None);
        }
        watch.arrived(now);
        if watch.blacked {
            frame.texture = watch.black_texture(&self.d3d, &frame.texture)?;
        }
        Ok(Some(frame))
    }

    fn reopen(&mut self, watch: &mut Watch, now: i64, reason: &str, asked: bool) -> Result<bool> {
        if !asked && now < watch.retry_at {
            return Ok(true);
        }
        log::info!("capture: reopening {} because {reason}", self.source.name());
        let monitor = matches!(self.target, CaptureTarget::Monitor { .. });
        if monitor {
            self.source = Box::new(NoSource(self.source.size()));
        }
        match capture::open(&self.d3d, &self.target, &self.options) {
            Ok(s) => {
                log::info!("capture: reopened with {}", s.name());
                self.source = s;
                self.last_frame = None;
                self.held = None;
                self.converter.forget_inputs();
                if let Some(g) = self.grader.as_mut() {
                    g.forget_inputs();
                }
                self.stats.reopened.fetch_add(1, Relaxed);
                watch.reopened(now);
                Ok(true)
            }
            Err(EngineError::TargetGone) if !monitor && !targets::window_alive(self.window()) => {
                Ok(false)
            }
            Err(EngineError::TargetGone) if monitor => {
                log::info!("capture: the monitor is gone");
                Ok(false)
            }
            Err(e) => {
                let since = *watch.failing_since.get_or_insert(now);
                watch.retry_at = now + 2 * TICKS_PER_SEC;
                log::warn!("capture: could not reopen: {e}");
                if now - since > 60 * TICKS_PER_SEC {
                    return Err(e);
                }
                Ok(true)
            }
        }
    }

    fn window(&self) -> isize {
        match self.target {
            CaptureTarget::Window { hwnd } => hwnd,
            CaptureTarget::Monitor { .. } => 0,
        }
    }

    fn collect(&mut self) {
        while let Some(e) = self.encoder.next_output() {
            if self.hub.tracks.lock().is_none() {
                let Some(tracks) = self.build_tracks() else {
                    continue;
                };
                *self.hub.tracks.lock() = Some(tracks);
            }
            self.stats
                .video_bytes
                .fetch_add(e.data.len() as u64, Relaxed);
            self.hub.deliver(Packet {
                track: 0,
                pts: e.pts,
                duration: e.duration,
                keyframe: e.keyframe,
                data: Payload::Memory(e.data),
            });
        }
    }

    fn build_tracks(&mut self) -> Option<Vec<TrackInfo>> {
        let s = self.encoder.settings().clone();
        let nal = match s.codec {
            VideoCodec::H264 => NalCodec::H264,
            VideoCodec::Hevc => NalCodec::Hevc,
        };
        let ParameterSets { vps, sps, pps } = self.encoder.parameter_sets()?.clone();
        let codec = match nal {
            NalCodec::H264 => TrackCodec::H264 {
                width: s.width,
                height: s.height,
                fps: s.fps,
                sps,
                pps,
            },
            NalCodec::Hevc => TrackCodec::Hevc {
                width: s.width,
                height: s.height,
                fps: s.fps,
                vps,
                sps,
                pps,
            },
        };
        let mut tracks = vec![TrackInfo {
            codec,
            name: "Video".into(),
        }];
        tracks.extend(self.audio_infos.iter().cloned());
        Some(tracks)
    }
}

const REOPEN_AFTER: [i64; 5] = [5, 15, 45, 120, 300];
const PROBE_EVERY: i64 = TICKS_PER_SEC * 2;

struct Watch {
    last_picture: i64,
    reopened_at: i64,
    quiet_step: usize,
    black_since: Option<i64>,
    black_step: usize,
    probe_at: i64,
    failing_since: Option<i64>,
    retry_at: i64,
    frozen: bool,
    blacked: bool,
    black: Option<((u32, u32), windows::Win32::Graphics::Direct3D11::ID3D11Texture2D)>,
}

impl Watch {
    fn new(now: i64) -> Self {
        Self {
            last_picture: now,
            reopened_at: now,
            quiet_step: 0,
            black_since: None,
            black_step: 0,
            probe_at: now + PROBE_EVERY,
            failing_since: None,
            retry_at: 0,
            frozen: false,
            blacked: false,
            black: None,
        }
    }

    fn arrived(&mut self, now: i64) {
        self.last_picture = now;
        if now - self.reopened_at > TICKS_PER_SEC {
            self.quiet_step = 0;
        }
    }

    fn reopened(&mut self, now: i64) {
        self.reopened_at = now;
        self.last_picture = now;
        self.failing_since = None;
        self.retry_at = 0;
        self.frozen = false;
        self.blacked = false;
    }

    fn check(&mut self, now: i64, probe: &mut BlackProbe) -> Option<String> {
        match probe.result() {
            Some(true) => {
                self.black_since.get_or_insert(now);
            }
            Some(false) => {
                self.black_since = None;
                self.black_step = 0;
            }
            None => {}
        }
        self.decide(now)
    }

    fn decide(&mut self, now: i64) -> Option<String> {
        let last = REOPEN_AFTER.len() - 1;
        if let Some(since) = self.black_since {
            let wait = REOPEN_AFTER[self.black_step];
            if now - since >= wait * TICKS_PER_SEC {
                self.black_step = (self.black_step + 1).min(last);
                self.black_since = Some(now);
                return Some(format!("the picture has been black for {wait} s"));
            }
        }
        let wait = REOPEN_AFTER[self.quiet_step];
        if now - self.last_picture >= wait * TICKS_PER_SEC {
            self.quiet_step = (self.quiet_step + 1).min(last);
            return Some(format!("no new picture for {wait} s"));
        }
        None
    }

    fn black_texture(
        &mut self,
        d3d: &D3d,
        like: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    ) -> Result<windows::Win32::Graphics::Direct3D11::ID3D11Texture2D> {
        use windows::Win32::Graphics::Direct3D11::*;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { like.GetDesc(&mut desc) };
        if let Some((size, t)) = &self.black {
            if *size == (desc.Width, desc.Height) {
                return Ok(t.clone());
            }
        }
        desc.Usage = D3D11_USAGE_DEFAULT;
        desc.BindFlags = (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32;
        desc.CPUAccessFlags = 0;
        desc.MiscFlags = 0;
        desc.MipLevels = 1;
        desc.ArraySize = 1;
        let zeros = vec![0u8; desc.Width as usize * desc.Height as usize * 4];
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: zeros.as_ptr() as *const _,
            SysMemPitch: desc.Width * 4,
            SysMemSlicePitch: 0,
        };
        let mut tex = None;
        unsafe { d3d.device.CreateTexture2D(&desc, Some(&init), Some(&mut tex)) }
            .map_err(|source| EngineError::Windows {
                context: "Create black texture",
                source,
            })?;
        let tex = tex.ok_or_else(|| EngineError::other("Direct3D returned no texture"))?;
        self.black = Some(((desc.Width, desc.Height), tex.clone()));
        Ok(tex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;

    const V: i64 = TICKS_PER_SEC / 60;
    const A: i64 = 1024 * TICKS_PER_SEC / 48_000;

    fn packet(track: usize, pts: i64, duration: i64, keyframe: bool) -> Packet {
        Packet {
            track,
            pts,
            duration,
            keyframe,
            data: Payload::Memory(Bytes::from_static(b"x")),
        }
    }

    fn recording() -> ActiveRecording {
        ActiveRecording {
            tx: unbounded().0,
            path: PathBuf::new(),
            paused: false,
            waiting_for_key: false,
            video_start: None,
            video_end: 0,
            cut_at: i64::MIN / 2,
            resume_at: i64::MIN / 2,
            offset_before: 0,
            offset: 0,
            stop_at: None,
            failed: Arc::new(AtomicBool::new(false)),
            bytes: Default::default(),
        }
    }

    #[test]
    fn pausing_leaves_no_gap_and_keeps_audio_aligned() {
        let mut rec = recording();
        let mut video = Vec::new();
        let mut audio = Vec::new();
        let mut a = 0i64;
        for n in 0..600i64 {
            let t = n * V;
            if n == 180 {
                rec.paused = true;
            }
            if n == 360 {
                rec.paused = false;
                rec.waiting_for_key = true;
            }
            if let Some(p) = rec.accept(&packet(0, t, V, n % 60 == 0)) {
                video.push(p);
            }
            while a * A < t - TICKS_PER_SEC / 10 {
                if let Some(p) = rec.accept(&packet(1, a * A, A, true)) {
                    audio.push(p);
                }
                a += 1;
            }
        }
        for w in video.windows(2) {
            assert!((w[1].pts - w[0].pts - V).abs() <= 2);
        }
        assert_eq!(video.len(), 180 + 240);
        for w in audio.windows(2) {
            let gap = w[1].pts - w[0].pts;
            assert!((gap - A).abs() < 2 * A, "audio gap {gap}");
        }
        let end = video.last().unwrap().pts;
        assert!((audio.last().unwrap().pts - end).abs() < TICKS_PER_SEC / 5);
    }

    #[test]
    fn a_replay_keeps_its_start_when_writing_begins_late() {
        let ring = Arc::new(ReplayRing::new(1, 5, usize::MAX));
        for n in 0..300 {
            ring.push(packet(0, n * V, V, n % 60 == 0));
        }
        let have = ring.snapshot(5, None).unwrap().remove(0);
        for n in 300..480 {
            ring.push(packet(0, n * V, V, n % 60 == 0));
        }
        let mut grabbed = have.clone();
        extend_until(&mut grabbed, ring.snapshot(5, None).unwrap().remove(0), 305 * V);
        assert_eq!(grabbed[0].pts, have[0].pts);
        assert_eq!(grabbed.last().unwrap().pts, 305 * V);
        assert!(grabbed.windows(2).all(|w| w[1].pts > w[0].pts));
    }

    fn replay(seconds: i64) -> Arc<Replay> {
        let ring = Arc::new(ReplayRing::new(1, 60, usize::MAX));
        for n in 0..seconds * 60 {
            ring.push(packet(0, n * V, V, n % 60 == 0));
        }
        Arc::new(Replay {
            ring,
            tracks: Arc::default(),
            origin: clock::now() - seconds * TICKS_PER_SEC,
            force_key: Arc::default(),
            saved_until: AtomicI64::new(NEVER),
        })
    }

    #[test]
    fn saving_twice_in_a_row_gives_nothing_the_second_time() {
        let r = replay(20);
        assert!(r.available(true) > 19.0);
        let first = r.grab(30, true).unwrap();
        assert_eq!(first.packets[0].len(), 1200);
        assert!(r.force_key.load(Relaxed));
        assert!(r.available(true) < 0.1);
        assert!(matches!(r.grab(30, true), Err(EngineError::AlreadySaved)));
        assert_eq!(r.grab(30, false).unwrap().packets[0].len(), 1200);
        assert!(r.available(false) > 19.0);
    }

    #[test]
    fn a_failed_save_does_not_swallow_the_moment() {
        let r = replay(20);
        let pending = r.grab(30, true).unwrap();
        assert!(pending.write(Path::new("unused.mp4")).is_err());
        assert!(r.available(true) > 19.0);
        assert!(r.grab(30, true).is_ok());
    }

    #[test]
    fn stopping_lets_trailing_audio_through_but_no_video() {
        let mut rec = recording();
        for n in 0..60 {
            rec.accept(&packet(0, n * V, V, n == 0));
        }
        rec.stop_at = Some(rec.video_end);
        assert!(rec.accept(&packet(0, 60 * V, V, true)).is_none());
        assert!(rec.accept(&packet(1, 58 * V, A, true)).is_some());
        assert!(rec.accept(&packet(1, 61 * V, A, true)).is_none());
    }

    #[test]
    fn a_quiet_or_black_source_is_reopened_ever_more_rarely() {
        let s = TICKS_PER_SEC;
        let mut w = Watch::new(0);
        assert_eq!(w.decide(4 * s), None);
        assert_eq!(w.decide(5 * s).as_deref(), Some("no new picture for 5 s"));
        w.reopened(5 * s);
        w.arrived(5 * s + s / 10);
        assert_eq!(w.decide(19 * s), None);
        assert!(w.decide(21 * s).is_some_and(|r| r.contains("15 s")));
        w.reopened(21 * s);
        assert!(w.decide(66 * s).is_some_and(|r| r.contains("45 s")));
        w.arrived(70 * s);
        assert_eq!(w.quiet_step, 0);
        assert!(w.decide(75 * s).is_some_and(|r| r.contains("5 s")));

        let mut w = Watch::new(0);
        w.arrived(0);
        w.black_since = Some(0);
        for at in [1, 2, 3, 4] {
            w.arrived(at * s);
            assert_eq!(w.decide(at * s), None);
        }
        w.arrived(5 * s);
        assert!(w.decide(5 * s).is_some_and(|r| r.contains("black for 5 s")));
        w.arrived(10 * s);
        assert_eq!(w.decide(10 * s), None);
        w.arrived(20 * s);
        assert!(w.decide(20 * s).is_some_and(|r| r.contains("black for 15 s")));
    }
}
