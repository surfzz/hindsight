use hindsight_engine::audio::player::{self, Wav};
use hindsight_engine::audio::devices;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FLAGS, SND_MEMORY, SND_NODEFAULT};

const RATE: u32 = 44_100;

type Note = (f32, f32, f32);

fn wav(notes: &[Note]) -> Vec<u8> {
    let length = notes.iter().map(|n| n.1 + n.2).fold(0.0, f32::max) + 0.05;
    let count = (length * RATE as f32) as usize;
    let mut data = Vec::with_capacity(44 + count * 2);
    let bytes = (count * 2) as u32;
    data.extend_from_slice(b"RIFF");
    data.extend_from_slice(&(36 + bytes).to_le_bytes());
    data.extend_from_slice(b"WAVEfmt ");
    data.extend_from_slice(&16u32.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&RATE.to_le_bytes());
    data.extend_from_slice(&(RATE * 2).to_le_bytes());
    data.extend_from_slice(&2u16.to_le_bytes());
    data.extend_from_slice(&16u16.to_le_bytes());
    data.extend_from_slice(b"data");
    data.extend_from_slice(&bytes.to_le_bytes());
    for i in 0..count {
        let t = i as f32 / RATE as f32;
        let mut v = 0.0;
        for (f, start, len) in notes {
            let x = t - start;
            if x < 0.0 || x > *len {
                continue;
            }
            let attack = (x / 0.006).min(1.0);
            let decay = (1.0 - x / len).powi(2);
            let w = std::f32::consts::TAU * f * x;
            v += (w.sin() + 0.25 * (2.0 * w).sin()) * attack * decay;
        }
        data.extend_from_slice(&((v * 0.16).clamp(-1.0, 1.0) * 32767.0).to_i16().to_le_bytes());
    }
    data
}

trait ToI16 {
    fn to_i16(self) -> i16;
}

impl ToI16 for f32 {
    fn to_i16(self) -> i16 {
        self as i16
    }
}

static RECORDED: Mutex<Option<String>> = Mutex::new(None);

pub fn set_recorded(device: Option<String>) {
    *RECORDED.lock() = device;
}

static VOLUME: AtomicU32 = AtomicU32::new(50);
static PLAYING: Mutex<Vec<u8>> = Mutex::new(Vec::new());

pub fn set_volume(percent: u32) {
    VOLUME.store(percent.min(100), Relaxed);
}

fn scaled(wav: &[u8], percent: u32) -> Vec<u8> {
    let mut out = wav.to_vec();
    let Some(w) = Wav::parse(wav) else {
        return out;
    };
    let gain = (percent.min(100) as f32 / 100.0).powi(2);
    let start = w.data.as_ptr() as usize - wav.as_ptr() as usize;
    for s in out[start..start + w.data.len()].chunks_exact_mut(2) {
        let v = i16::from_le_bytes([s[0], s[1]]) as f32 * gain;
        s.copy_from_slice(&(v.round() as i16).to_le_bytes());
    }
    out
}

fn play(wav: &[u8]) {
    let percent = VOLUME.load(Relaxed);
    if percent == 0 {
        return;
    }
    let wav = scaled(wav, percent);
    let Some(recorded) = RECORDED.lock().clone() else {
        play_default(wav);
        return;
    };
    let _ = std::thread::Builder::new()
        .name("sound".into())
        .spawn(move || {
            let id = (!recorded.is_empty()).then_some(recorded.as_str());
            let played = devices::beside(id).is_some_and(|other| {
                Wav::parse(&wav).is_some_and(|w| player::play(&w, &other).is_ok())
            });
            if !played {
                play_default(wav);
            }
        });
}

fn play_default(wav: Vec<u8>) {
    let mut playing = PLAYING.lock();
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
        *playing = wav;
        let _ = PlaySoundW(
            PCWSTR(playing.as_ptr() as *const u16),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

fn play_notes(cell: &'static OnceLock<Vec<u8>>, notes: &[Note]) {
    play(cell.get_or_init(|| wav(notes)));
}

pub fn saved() {
    play(include_bytes!("../sounds/clip-saved.wav"));
}

pub fn started() {
    static S: OnceLock<Vec<u8>> = OnceLock::new();
    play_notes(&S, &[(587.3, 0.0, 0.2)]);
}

pub fn stopped() {
    static S: OnceLock<Vec<u8>> = OnceLock::new();
    play_notes(&S, &[(587.3, 0.0, 0.14), (392.0, 0.09, 0.22)]);
}

pub fn failed() {
    static S: OnceLock<Vec<u8>> = OnceLock::new();
    play_notes(&S, &[(220.0, 0.0, 0.14), (196.0, 0.16, 0.2)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(wav: &[u8]) -> i32 {
        Wav::parse(wav)
            .unwrap()
            .data
            .chunks_exact(2)
            .map(|s| (i16::from_le_bytes([s[0], s[1]]) as i32).abs())
            .max()
            .unwrap()
    }

    #[test]
    fn volume_changes_the_samples_and_nothing_else() {
        let file = include_bytes!("../sounds/clip-saved.wav");
        let full = peak(file);
        assert_eq!(scaled(file, 100), file);
        let half = scaled(file, 50);
        assert_eq!(half.len(), file.len());
        assert!((peak(&half) - full / 4).abs() <= 1);
        assert_eq!(peak(&scaled(file, 0)), 0);
        assert_eq!(half[..40], file[..40]);
        let tone = wav(&[(440.0, 0.0, 0.1)]);
        assert!(peak(&scaled(&tone, 50)) * 3 < peak(&tone));
    }
}
