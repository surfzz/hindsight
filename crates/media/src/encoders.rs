use crate::process::{args, run, Priority, Tools};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    H264,
    Hevc,
    Av1,
    Vp9,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Encoder {
    pub name: &'static str,
    pub label: &'static str,
    pub codec: Codec,
    pub hardware: bool,
}

const fn enc(name: &'static str, label: &'static str, codec: Codec, hardware: bool) -> Encoder {
    Encoder {
        name,
        label,
        codec,
        hardware,
    }
}

const ALL: &[Encoder] = &[
    enc("h264_nvenc", "NVIDIA NVENC", Codec::H264, true),
    enc("h264_amf", "AMD AMF", Codec::H264, true),
    enc("h264_qsv", "Intel Quick Sync", Codec::H264, true),
    enc("libx264", "Software (x264)", Codec::H264, false),
    enc("hevc_nvenc", "NVIDIA NVENC", Codec::Hevc, true),
    enc("hevc_amf", "AMD AMF", Codec::Hevc, true),
    enc("hevc_qsv", "Intel Quick Sync", Codec::Hevc, true),
    enc("libx265", "Software (x265)", Codec::Hevc, false),
    enc("av1_nvenc", "NVIDIA NVENC", Codec::Av1, true),
    enc("av1_amf", "AMD AMF", Codec::Av1, true),
    enc("av1_qsv", "Intel Quick Sync", Codec::Av1, true),
    enc("libvpx-vp9", "Software (VP9)", Codec::Vp9, false),
];

static CACHE: Mutex<Option<HashMap<&'static str, bool>>> = Mutex::new(None);

fn works(tools: &Tools, e: &Encoder) -> bool {
    if let Some(known) = CACHE.lock().as_ref().and_then(|c| c.get(e.name)) {
        return *known;
    }
    let ok = run(
        &tools.ffmpeg,
        &args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=640x360:r=30:d=0.2",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            e.name,
            "-f",
            "null",
            "-",
        ]),
        Priority::Interactive,
    )
    .is_ok();
    CACHE
        .lock()
        .get_or_insert_with(HashMap::new)
        .insert(e.name, ok);
    ok
}

pub fn best(tools: &Tools, codec: Codec) -> Encoder {
    let candidates: Vec<&Encoder> = ALL.iter().filter(|e| e.codec == codec).collect();
    for e in &candidates {
        if works(tools, e) {
            return **e;
        }
    }
    **candidates.last().unwrap_or(&&ALL[3])
}

pub fn hardware(tools: &Tools, codec: Codec) -> Option<Encoder> {
    ALL.iter()
        .filter(|e| e.codec == codec && e.hardware)
        .find(|e| works(tools, e))
        .copied()
}

pub fn software(codec: Codec) -> Encoder {
    ALL.iter()
        .rev()
        .find(|e| e.codec == codec && !e.hardware)
        .copied()
        .unwrap_or(ALL[3])
}

pub fn best_webm(tools: &Tools) -> Encoder {
    ALL.iter()
        .filter(|e| e.codec == Codec::Av1)
        .find(|e| works(tools, e))
        .copied()
        .unwrap_or_else(|| software(Codec::Vp9))
}

impl Encoder {
    /// Settings for a finished export: slower presets that keep more detail
    /// than the quick ones used for trims and previews.
    pub fn export_arguments(&self, kbps: u32) -> Vec<String> {
        let b = format!("{kbps}k");
        let max = format!("{}k", kbps + kbps / 2);
        let buf = format!("{}k", kbps * 2);
        let mut a = args(["-c:v", self.name, "-b:v", &b, "-maxrate", &max, "-bufsize", &buf]);
        match self.name {
            "h264_nvenc" | "hevc_nvenc" | "av1_nvenc" => a.extend(args([
                "-preset",
                "p6",
                "-tune",
                "hq",
                "-rc",
                "vbr",
                "-multipass",
                "qres",
                "-spatial-aq",
                "1",
                "-temporal-aq",
                "1",
                "-rc-lookahead",
                "20",
            ])),
            "h264_amf" | "hevc_amf" | "av1_amf" => {
                a.extend(args(["-quality", "quality", "-rc", "vbr_peak"]))
            }
            "h264_qsv" | "hevc_qsv" | "av1_qsv" => a.extend(args(["-preset", "slower"])),
            "libx264" => a.extend(args(["-preset", "medium"])),
            "libx265" => a.extend(args(["-preset", "medium", "-x265-params", "log-level=error"])),
            "libvpx-vp9" => a.extend(args([
                "-deadline",
                "good",
                "-cpu-used",
                "3",
                "-row-mt",
                "1",
                "-tile-columns",
                "3",
            ])),
            _ => {}
        }
        if self.codec == Codec::H264 {
            a.extend(args(["-profile:v", "high"]));
        }
        if self.codec == Codec::Hevc {
            a.extend(args(["-tag:v", "hvc1"]));
        }
        a
    }

    pub fn arguments(&self, kbps: u32) -> Vec<String> {
        let b = format!("{kbps}k");
        let max = format!("{}k", kbps + kbps / 2);
        let buf = format!("{}k", kbps * 2);
        let mut a = args(["-c:v", self.name, "-b:v", &b, "-maxrate", &max, "-bufsize", &buf]);
        match self.name {
            "h264_nvenc" | "hevc_nvenc" | "av1_nvenc" => a.extend(args([
                "-preset",
                "p4",
                "-tune",
                "hq",
                "-rc",
                "vbr",
                "-spatial-aq",
                "1",
            ])),
            "h264_amf" | "hevc_amf" | "av1_amf" => {
                a.extend(args(["-quality", "balanced", "-rc", "vbr_peak"]))
            }
            "h264_qsv" | "hevc_qsv" | "av1_qsv" => a.extend(args(["-preset", "medium"])),
            "libx264" => a.extend(args(["-preset", "veryfast"])),
            "libx265" => a.extend(args(["-preset", "fast", "-x265-params", "log-level=error"])),
            "libvpx-vp9" => a.extend(args([
                "-deadline",
                "realtime",
                "-cpu-used",
                "6",
                "-row-mt",
                "1",
                "-tile-columns",
                "3",
            ])),
            _ => {}
        }
        if self.codec == Codec::H264 {
            a.extend(args(["-profile:v", "high"]));
        }
        if self.codec == Codec::Hevc {
            a.extend(args(["-tag:v", "hvc1"]));
        }
        a
    }
}
