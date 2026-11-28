use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering::Relaxed};

pub const DONE: u8 = 1;
pub const FAILED: u8 = 2;

#[derive(Default)]
pub struct Shared {
    progress: AtomicU32,
    phase: AtomicU8,
    error: Mutex<Option<String>>,
}

impl Shared {
    pub fn set(&self, fraction: f64) {
        self.progress.store((fraction.clamp(0.0, 1.0) * 10_000.0) as u32, Relaxed);
    }

    pub fn progress(&self) -> f64 {
        self.progress.load(Relaxed) as f64 / 10_000.0
    }

    pub fn finish(&self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.set(1.0);
                self.phase.store(DONE, Relaxed);
            }
            Err(e) => {
                *self.error.lock().unwrap_or_else(|p| p.into_inner()) = Some(e);
                self.phase.store(FAILED, Relaxed);
            }
        }
    }

    pub fn phase(&self) -> u8 {
        self.phase.load(Relaxed)
    }

    pub fn error(&self) -> String {
        self.error.lock().unwrap_or_else(|p| p.into_inner()).clone().unwrap_or_default()
    }
}
