pub mod aac;
pub mod nal;
pub mod video;

use crate::error::{Result, WinContext};
use serde::{Deserialize, Serialize};
use windows::Win32::Media::MediaFoundation::{MFStartup, MFSTARTUP_LITE, MF_VERSION};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoCodec {
    #[default]
    H264,
    Hevc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Software,
    Other,
}

impl Vendor {
    pub fn label(self) -> &'static str {
        match self {
            Vendor::Nvidia => "NVIDIA NVENC",
            Vendor::Amd => "AMD AMF",
            Vendor::Intel => "Intel Quick Sync",
            Vendor::Software => "Software",
            Vendor::Other => "Hardware",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EncoderPreference {
    #[default]
    Auto,
    Nvidia,
    Amd,
    Intel,
    Software,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncoderInfo {
    pub name: String,
    pub label: String,
    pub vendor: Vendor,
    pub codec: VideoCodec,
    pub hardware: bool,
}

pub fn init_media_foundation() -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE).ctx("Start Media Foundation")
    }
}

pub struct Encoded {
    pub pts: i64,
    pub duration: i64,
    pub keyframe: bool,
    pub data: bytes::Bytes,
}
