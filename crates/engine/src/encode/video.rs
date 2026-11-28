use super::nal::{self, NalCodec, ParameterSets};
use super::{Encoded, EncoderInfo, EncoderPreference, Vendor, VideoCodec};
use crate::d3d::{i64_to_luid, D3d};
use crate::error::{EngineError, Result, WinContext};
use bytes::BytesMut;
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use windows::core::{Interface, GUID, PWSTR};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;

const BLOCK: usize = 1 << 20;

#[derive(Debug, Clone)]
pub struct VideoSettings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: VideoCodec,
    pub preference: EncoderPreference,
    pub bitrate_kbps: u32,
    pub quality_vs_speed: u32,
    pub gop_seconds: u32,
    pub min_qp: u32,
}

pub fn economical_qp(quality_vs_speed: u32) -> u32 {
    22 - quality_vs_speed.min(100) * 5 / 100
}

struct Candidate {
    activate: IMFActivate,
    name: String,
    vendor: Vendor,
    hardware: bool,
}

pub struct VideoEncoder {
    transform: IMFTransform,
    events: Option<IMFMediaEventGenerator>,
    codec_api: Option<ICodecAPI>,
    _manager: Option<IMFDXGIDeviceManager>,
    d3d: D3d,
    nal: NalCodec,
    sets: ParameterSets,
    need_input: u32,
    provides_samples: bool,
    output_size: u32,
    in_flight: VecDeque<(i64, usize)>,
    released: Vec<usize>,
    ready: VecDeque<Encoded>,
    staging: Option<ID3D11Texture2D>,
    surfaces: Vec<Option<IMFMediaBuffer>>,
    block: BytesMut,
    settings: VideoSettings,
    info: EncoderInfo,
    frame_duration: i64,
}

unsafe impl Send for VideoEncoder {}

fn subtype(codec: VideoCodec) -> GUID {
    match codec {
        VideoCodec::H264 => MFVideoFormat_H264,
        VideoCodec::Hevc => MFVideoFormat_HEVC,
    }
}

fn vendor_from(name: &str, id: &str) -> Vendor {
    let id = id.to_ascii_uppercase();
    let n = name.to_ascii_lowercase();
    if id.contains("10DE") || n.contains("nvidia") {
        Vendor::Nvidia
    } else if id.contains("1002") || n.contains("amd") {
        Vendor::Amd
    } else if id.contains("8086") || n.contains("intel") || n.contains("quick sync") {
        Vendor::Intel
    } else {
        Vendor::Other
    }
}

fn string_attribute(a: &IMFActivate, key: &GUID) -> String {
    unsafe {
        let mut ptr = PWSTR::null();
        let mut len = 0u32;
        if a.GetAllocatedString(key, &mut ptr, &mut len).is_err() {
            return String::new();
        }
        let s = ptr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(ptr.0 as _));
        s
    }
}

fn enumerate(codec: VideoCodec, adapter: Option<i64>, hardware: bool) -> Vec<Candidate> {
    let output = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype(codec),
    };
    let flags = if hardware {
        MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER
    } else {
        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER
    };
    let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;
    unsafe {
        let result = match adapter.filter(|_| hardware) {
            Some(luid) => {
                let mut attributes: Option<IMFAttributes> = None;
                if MFCreateAttributes(&mut attributes, 1).is_err() {
                    return Vec::new();
                }
                let Some(attributes) = attributes else {
                    return Vec::new();
                };
                let luid = i64_to_luid(luid);
                let blob =
                    std::slice::from_raw_parts(&luid as *const _ as *const u8, size_of_val(&luid));
                let _ = attributes.SetBlob(&MFT_ENUM_ADAPTER_LUID, blob);
                MFTEnum2(
                    MFT_CATEGORY_VIDEO_ENCODER,
                    flags,
                    None,
                    Some(&output),
                    &attributes,
                    &mut list,
                    &mut count,
                )
            }
            None => MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                flags,
                None,
                Some(&output),
                &mut list,
                &mut count,
            ),
        };
        if result.is_err() || list.is_null() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..count as usize {
            if let Some(activate) = (*list.add(i)).take() {
                let name = string_attribute(&activate, &MFT_FRIENDLY_NAME_Attribute);
                let id = string_attribute(&activate, &MFT_ENUM_HARDWARE_VENDOR_ID_Attribute);
                let vendor = if hardware {
                    vendor_from(&name, &id)
                } else {
                    Vendor::Software
                };
                out.push(Candidate {
                    activate,
                    name,
                    vendor,
                    hardware,
                });
            }
        }
        CoTaskMemFree(Some(list as _));
        out
    }
}

pub fn list_encoders() -> Vec<EncoderInfo> {
    let _ = super::init_media_foundation();
    let mut out: Vec<EncoderInfo> = Vec::new();
    for codec in [VideoCodec::H264, VideoCodec::Hevc] {
        for c in enumerate(codec, None, true) {
            let label = format!("{} {}", c.vendor.label(), codec_label(codec));
            if out.iter().any(|e| e.label == label) {
                continue;
            }
            out.push(EncoderInfo {
                label,
                name: c.name,
                vendor: c.vendor,
                codec,
                hardware: true,
            });
        }
    }
    out.push(EncoderInfo {
        name: "Microsoft H.264 Encoder".into(),
        label: "Software H.264 (CPU)".into(),
        vendor: Vendor::Software,
        codec: VideoCodec::H264,
        hardware: false,
    });
    out
}

pub fn codec_label(codec: VideoCodec) -> &'static str {
    match codec {
        VideoCodec::H264 => "H.264",
        VideoCodec::Hevc => "HEVC",
    }
}

fn software_candidates() -> Vec<Candidate> {
    enumerate(VideoCodec::H264, None, false)
        .into_iter()
        .filter(|c| c.name.contains("H264") || c.name.contains("H.264"))
        .collect()
}

impl VideoEncoder {
    pub fn open(d3d: &D3d, settings: &VideoSettings) -> Result<Self> {
        super::init_media_foundation()?;
        let wanted = match settings.preference {
            EncoderPreference::Nvidia => Some(Vendor::Nvidia),
            EncoderPreference::Amd => Some(Vendor::Amd),
            EncoderPreference::Intel => Some(Vendor::Intel),
            _ => None,
        };
        let mut attempts: Vec<(Candidate, VideoSettings)> = Vec::new();
        if settings.preference != EncoderPreference::Software {
            let mut push = |codec: VideoCodec| {
                let mut found = enumerate(codec, Some(d3d.info.luid), true);
                if found.is_empty() {
                    found = enumerate(codec, None, true);
                }
                if let Some(v) = wanted {
                    found.sort_by_key(|c| c.vendor != v);
                }
                for c in found {
                    let s = VideoSettings {
                        codec,
                        ..settings.clone()
                    };
                    attempts.push((c, s));
                }
            };
            push(settings.codec);
            if settings.codec != VideoCodec::H264 {
                push(VideoCodec::H264);
            }
        }
        for c in software_candidates() {
            let s = VideoSettings {
                codec: VideoCodec::H264,
                ..settings.clone()
            };
            attempts.push((c, s));
        }
        let mut last: Option<EngineError> = None;
        for (candidate, s) in attempts {
            let name = candidate.name.clone();
            match Self::try_open(d3d, candidate, &s) {
                Ok(e) => {
                    log::info!(
                        "encoder: {} {}x{}@{} {} kbps",
                        name,
                        s.width,
                        s.height,
                        s.fps,
                        s.bitrate_kbps
                    );
                    return Ok(e);
                }
                Err(e) => {
                    log::warn!("encoder {name} rejected the settings: {e}");
                    last = Some(e);
                }
            }
        }
        if let Some(e) = last {
            log::error!("no usable encoder: {e}");
        }
        Err(EngineError::NoEncoder(format!(
            "{} at {}x{} {} FPS",
            codec_label(settings.codec),
            settings.width,
            settings.height,
            settings.fps
        )))
    }

    fn try_open(d3d: &D3d, candidate: Candidate, s: &VideoSettings) -> Result<Self> {
        unsafe {
            let transform: IMFTransform = candidate
                .activate
                .ActivateObject()
                .or_else(|e| {
                    if candidate.hardware {
                        Err(e)
                    } else {
                        CoCreateInstance(&CMSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)
                    }
                })
                .ctx("Start encoder")?;
            let mut manager = None;
            let mut events = None;
            if candidate.hardware {
                let attributes = transform.GetAttributes().ctx("Read encoder attributes")?;
                attributes
                    .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)
                    .ctx("Unlock encoder")?;
                let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
                let mut token = 0u32;
                let mut m: Option<IMFDXGIDeviceManager> = None;
                MFCreateDXGIDeviceManager(&mut token, &mut m).ctx("Create device manager")?;
                let m = m.ok_or_else(|| EngineError::other("No device manager"))?;
                m.ResetDevice(&d3d.device, token).ctx("Share device with encoder")?;
                transform
                    .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, m.as_raw() as usize)
                    .ctx("Attach device to encoder")?;
                manager = Some(m);
                events = Some(
                    transform
                        .cast::<IMFMediaEventGenerator>()
                        .ctx("Read encoder events")?,
                );
            }
            let codec_api = transform.cast::<ICodecAPI>().ok();
            let nal = match s.codec {
                VideoCodec::H264 => NalCodec::H264,
                VideoCodec::Hevc => NalCodec::Hevc,
            };

            if let Some(api) = &codec_api {
                configure(api, s);
            }
            let out_type = media_type(s, subtype(s.codec))?;
            out_type
                .SetUINT32(&MF_MT_AVG_BITRATE, s.bitrate_kbps.saturating_mul(1000))
                .ctx("Set bitrate")?;
            let profile = match s.codec {
                VideoCodec::H264 => eAVEncH264VProfile_High.0 as u32,
                VideoCodec::Hevc => eAVEncH265VProfile_Main_420_8.0 as u32,
            };
            let _ = out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, profile);
            transform
                .SetOutputType(0, &out_type, 0)
                .ctx("Set output format")?;
            let in_type = media_type(s, MFVideoFormat_NV12)?;
            transform
                .SetInputType(0, &in_type, 0)
                .ctx("Set input format")?;
            if let Some(api) = &codec_api {
                configure(api, s);
            }
            let info = transform.GetOutputStreamInfo(0).ctx("Read stream info")?;
            let provides = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .ctx("Start streaming")?;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .ctx("Start stream")?;
            let label = if candidate.hardware {
                format!("{} {}", candidate.vendor.label(), codec_label(s.codec))
            } else {
                "Software H.264 (CPU)".to_string()
            };
            Ok(Self {
                events,
                codec_api,
                _manager: manager,
                d3d: d3d.clone(),
                nal,
                sets: ParameterSets::default(),
                need_input: 0,
                provides_samples: provides,
                output_size: info.cbSize.max(s.width * s.height),
                in_flight: VecDeque::new(),
                released: Vec::new(),
                ready: VecDeque::new(),
                staging: None,
                surfaces: Vec::new(),
                block: BytesMut::new(),
                settings: s.clone(),
                info: EncoderInfo {
                    name: candidate.name,
                    label,
                    vendor: candidate.vendor,
                    codec: s.codec,
                    hardware: candidate.hardware,
                },
                frame_duration: crate::clock::TICKS_PER_SEC / s.fps as i64,
                transform,
            })
        }
    }

    pub fn info(&self) -> &EncoderInfo {
        &self.info
    }

    pub fn settings(&self) -> &VideoSettings {
        &self.settings
    }

    pub fn can_accept(&self) -> bool {
        self.events.is_none() || self.need_input > 0
    }

    pub fn parameter_sets(&mut self) -> Option<&ParameterSets> {
        if self.sets.sps.is_empty() {
            self.read_sequence_header();
        }
        let complete = !self.sets.sps.is_empty()
            && !self.sets.pps.is_empty()
            && (self.nal == NalCodec::H264 || !self.sets.vps.is_empty());
        complete.then_some(&self.sets)
    }

    fn read_sequence_header(&mut self) {
        unsafe {
            let Ok(t) = self.transform.GetOutputCurrentType(0) else {
                return;
            };
            let Ok(size) = t.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) else {
                return;
            };
            let mut blob = vec![0u8; size as usize];
            if t.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut blob, None).is_ok() {
                let mut scratch = BytesMut::new();
                nal::to_length_prefixed(self.nal, &blob, &mut scratch, &mut self.sets);
            }
        }
    }

    fn surface(&mut self, texture: &ID3D11Texture2D, slot: usize) -> Result<IMFMediaBuffer> {
        if let Some(Some(b)) = self.surfaces.get(slot) {
            return Ok(b.clone());
        }
        let b = unsafe { MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false) }
            .ctx("Wrap texture")?;
        if let Ok(b2) = b.cast::<IMF2DBuffer>() {
            unsafe {
                if let Ok(len) = b2.GetContiguousLength() {
                    let _ = b.SetCurrentLength(len);
                }
            }
        }
        if self.surfaces.len() <= slot {
            self.surfaces.resize(slot + 1, None);
        }
        self.surfaces[slot] = Some(b.clone());
        Ok(b)
    }

    pub fn submit(
        &mut self,
        texture: &ID3D11Texture2D,
        slot: usize,
        pts: i64,
        duration: i64,
        force_key: bool,
    ) -> Result<()> {
        if force_key {
            if let Some(api) = &self.codec_api {
                unsafe {
                    let _ = api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32));
                }
            }
        }
        unsafe {
            let buffer = if self.events.is_some() {
                self.surface(texture, slot)?
            } else {
                self.read_back(texture)?
            };
            let sample = MFCreateSample().ctx("Create sample")?;
            sample.AddBuffer(&buffer).ctx("Attach frame")?;
            sample.SetSampleTime(pts).ctx("Set frame time")?;
            sample.SetSampleDuration(duration).ctx("Set frame duration")?;
            self.transform
                .ProcessInput(0, &sample, 0)
                .ctx("Submit frame to encoder")?;
        }
        if self.events.is_some() {
            self.need_input = self.need_input.saturating_sub(1);
            self.in_flight.push_back((pts, slot));
        } else {
            self.released.push(slot);
            while self.pull_output()? {}
        }
        Ok(())
    }

    pub fn poll(&mut self) -> Result<()> {
        let Some(events) = self.events.clone() else {
            return Ok(());
        };
        loop {
            let event = match unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(e) => e,
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                Err(e) => return Err(e).ctx("Read encoder event"),
            };
            let kind = unsafe { event.GetType() }.ctx("Read encoder event")?;
            if kind == METransformNeedInput.0 as u32 {
                self.need_input += 1;
            } else if kind == METransformHaveOutput.0 as u32 {
                self.pull_output()?;
            } else if kind == MEError.0 as u32 {
                let status = unsafe { event.GetStatus() }.unwrap_or_default();
                return Err(windows::core::Error::from_hresult(status))
                    .ctx("Encoder reported an error");
            }
        }
    }

    pub fn next_output(&mut self) -> Option<Encoded> {
        self.ready.pop_front()
    }

    pub fn take_released(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.released)
    }

    fn pull_output(&mut self) -> Result<bool> {
        unsafe {
            let sample = if self.provides_samples {
                None
            } else {
                let s = MFCreateSample().ctx("Create output sample")?;
                let b = MFCreateMemoryBuffer(self.output_size).ctx("Create output buffer")?;
                s.AddBuffer(&b).ctx("Attach output buffer")?;
                Some(s)
            };
            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(sample),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0u32;
            let result = self.transform.ProcessOutput(0, &mut buffers, &mut status);
            let [buffer] = buffers;
            let sample = ManuallyDrop::into_inner(buffer.pSample);
            drop(ManuallyDrop::into_inner(buffer.pEvents));
            match result {
                Ok(()) => {}
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let t = self
                        .transform
                        .GetOutputAvailableType(0, 0)
                        .ctx("Read new output format")?;
                    self.transform
                        .SetOutputType(0, &t, 0)
                        .ctx("Apply new output format")?;
                    return Ok(false);
                }
                Err(e) => return Err(e).ctx("Read encoded frame"),
            }
            let Some(sample) = sample else {
                return Ok(false);
            };
            let pts = sample.GetSampleTime().unwrap_or(0);
            let duration = sample
                .GetSampleDuration()
                .ok()
                .filter(|d| *d > 0)
                .unwrap_or(self.frame_duration);
            let buffer = sample.ConvertToContiguousBuffer().ctx("Read bitstream")?;
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            buffer.Lock(&mut ptr, None, Some(&mut len)).ctx("Lock bitstream")?;
            let need = len as usize + 64;
            if self.block.capacity() < need {
                self.block = BytesMut::with_capacity(BLOCK.max(need));
            }
            let key = nal::to_length_prefixed(
                self.nal,
                std::slice::from_raw_parts(ptr, len as usize),
                &mut self.block,
                &mut self.sets,
            );
            let data = self.block.split().freeze();
            let _ = buffer.Unlock();
            while let Some((p, slot)) = self.in_flight.front().copied() {
                if p > pts {
                    break;
                }
                self.in_flight.pop_front();
                self.released.push(slot);
            }
            if !data.is_empty() {
                self.ready.push_back(Encoded {
                    pts,
                    duration,
                    keyframe: key,
                    data,
                });
            }
            Ok(true)
        }
    }

    fn read_back(&mut self, texture: &ID3D11Texture2D) -> Result<IMFMediaBuffer> {
        let (w, h) = (
            self.settings.width as usize,
            self.settings.height as usize,
        );
        unsafe {
            if self.staging.is_none() {
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                texture.GetDesc(&mut desc);
                desc.Usage = D3D11_USAGE_STAGING;
                desc.BindFlags = 0;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                desc.MiscFlags = 0;
                let mut t = None;
                self.d3d
                    .device
                    .CreateTexture2D(&desc, None, Some(&mut t))
                    .ctx("Create staging texture")?;
                self.staging = t;
            }
            let Some(staging) = self.staging.as_ref() else {
                return Err(EngineError::other("Direct3D returned no staging texture"));
            };
            self.d3d.context.CopyResource(staging, texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.d3d
                .context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .ctx("Read frame")?;
            let size = w * h * 3 / 2;
            let result = (|| -> Result<IMFMediaBuffer> {
                let buffer = MFCreateMemoryBuffer(size as u32).ctx("Create frame buffer")?;
                let mut dst = std::ptr::null_mut();
                buffer.Lock(&mut dst, None, None).ctx("Lock frame buffer")?;
                let pitch = map.RowPitch as usize;
                let src = map.pData as *const u8;
                for y in 0..h {
                    std::ptr::copy_nonoverlapping(src.add(y * pitch), dst.add(y * w), w);
                }
                let uv = src.add(h * pitch);
                for y in 0..h / 2 {
                    std::ptr::copy_nonoverlapping(
                        uv.add(y * pitch),
                        dst.add(w * h + y * w),
                        w,
                    );
                }
                let _ = buffer.Unlock();
                buffer.SetCurrentLength(size as u32).ctx("Size frame buffer")?;
                Ok(buffer)
            })();
            self.d3d.context.Unmap(staging, 0);
            result
        }
    }
}

impl Drop for VideoEncoder {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(shutdown) = self.transform.cast::<IMFShutdown>() {
                let _ = shutdown.Shutdown();
            }
        }
    }
}

fn media_type(s: &VideoSettings, subtype: GUID) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType().ctx("Create media type")?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .ctx("Set media type")?;
        t.SetGUID(&MF_MT_SUBTYPE, &subtype).ctx("Set media type")?;
        t.SetUINT64(
            &MF_MT_FRAME_SIZE,
            ((s.width as u64) << 32) | s.height as u64,
        )
        .ctx("Set media type")?;
        t.SetUINT64(&MF_MT_FRAME_RATE, ((s.fps as u64) << 32) | 1)
            .ctx("Set media type")?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)
            .ctx("Set media type")?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
            .ctx("Set media type")?;
        let _ = t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32);
        let _ = t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32);
        let _ = t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32);
        let _ = t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32);
        Ok(t)
    }
}

fn configure(api: &ICodecAPI, s: &VideoSettings) {
    let bps = s.bitrate_kbps.saturating_mul(1000);
    let set = |key: &GUID, value: VARIANT| unsafe { api.SetValue(key, &value).is_ok() };
    let vbr = set(
        &CODECAPI_AVEncCommonRateControlMode,
        VARIANT::from(eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32),
    );
    if !vbr {
        set(
            &CODECAPI_AVEncCommonRateControlMode,
            VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32),
        );
    }
    set(&CODECAPI_AVEncCommonMeanBitRate, VARIANT::from(bps));
    set(
        &CODECAPI_AVEncCommonMaxBitRate,
        VARIANT::from(bps.saturating_add(bps / 2)),
    );
    set(
        &CODECAPI_AVEncMPVGOPSize,
        VARIANT::from(s.fps * s.gop_seconds.max(1)),
    );
    set(&CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32));
    set(
        &CODECAPI_AVEncCommonQualityVsSpeed,
        VARIANT::from(s.quality_vs_speed.min(100)),
    );
    if s.min_qp > 0 {
        set(&CODECAPI_AVEncVideoMinQP, VARIANT::from(s.min_qp));
    }
    if s.codec == VideoCodec::H264 {
        set(&CODECAPI_AVEncH264CABACEnable, VARIANT::from(true));
    }
}
