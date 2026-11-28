use serde::Serialize;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

#[derive(Default)]
pub struct Stats {
    pub captured: AtomicU64,
    pub encoded: AtomicU64,
    pub repeated: AtomicU64,
    pub dropped_encoder: AtomicU64,
    pub dropped_late: AtomicU64,
    pub reopened: AtomicU64,
    pub video_bytes: AtomicU64,
    pub audio_bytes: AtomicU64,
    pub frame_cpu_us: AtomicU32,
    pub desktop_level: AtomicU32,
    pub mic_level: AtomicU32,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsSnapshot {
    pub captured: u64,
    pub encoded: u64,
    pub repeated: u64,
    pub dropped_encoder: u64,
    pub dropped_late: u64,
    pub reopened: u64,
    pub video_bytes: u64,
    pub audio_bytes: u64,
    pub frame_cpu_us: u32,
    pub desktop_level: f32,
    pub mic_level: f32,
}

impl Stats {
    pub fn snapshot(&self) -> StatsSnapshot {
        StatsSnapshot {
            captured: self.captured.load(Relaxed),
            encoded: self.encoded.load(Relaxed),
            repeated: self.repeated.load(Relaxed),
            dropped_encoder: self.dropped_encoder.load(Relaxed),
            dropped_late: self.dropped_late.load(Relaxed),
            reopened: self.reopened.load(Relaxed),
            video_bytes: self.video_bytes.load(Relaxed),
            audio_bytes: self.audio_bytes.load(Relaxed),
            frame_cpu_us: self.frame_cpu_us.load(Relaxed),
            desktop_level: f32::from_bits(self.desktop_level.load(Relaxed)),
            mic_level: f32::from_bits(self.mic_level.load(Relaxed)),
        }
    }
}
