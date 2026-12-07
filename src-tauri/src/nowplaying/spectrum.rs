use hindsight_engine::audio::sessions::{self, Outputs};
use hindsight_engine::audio::timeline::RATE;
use hindsight_engine::audio::wasapi::{CaptureStream, Source};
use std::time::{Duration, Instant};

const SIZE: usize = 2048;
const RANGE: f32 = 20.0;

pub fn player_pid(source: &str, list: &[(u32, String, bool)]) -> Option<u32> {
    let want = source.to_lowercase();
    if want.is_empty() {
        return None;
    }
    let helpers: &[(&str, &str)] = &[("applemusic", "amplibraryagent.exe"), ("itunes", "amplibraryagent.exe")];
    let own = want.strip_suffix(".exe");
    let fits = |exe: &str| {
        let stem = exe.trim_end_matches(".exe");
        want == exe
            || (stem.len() >= 4 && want.contains(stem))
            || own.is_some_and(|o| o.len() >= 4 && stem.starts_with(o))
            || helpers.iter().any(|(app, helper)| want.contains(app) && exe == *helper)
    };
    let mut found = None;
    for (pid, exe, active) in list {
        if fits(exe) {
            if *active {
                return Some(*pid);
            }
            found = found.or(Some(*pid));
        }
    }
    found
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let a = start + k;
                let b = a + len / 2;
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let next = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = next;
            }
        }
        len <<= 1;
    }
}

pub fn bands(samples: &[f32], count: usize) -> [f32; 5] {
    let n = samples.len();
    let mut re: Vec<f32> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| s * (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (n - 1) as f32).cos()))
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let hz = RATE as f32 / n as f32;
    let (low, high) = (45.0f32, 11_000.0f32);
    let mut out = [f32::MIN; 5];
    let count = count.clamp(1, 5);
    for (b, slot) in out.iter_mut().enumerate().take(count) {
        let from = low * (high / low).powf(b as f32 / count as f32);
        let to = low * (high / low).powf((b + 1) as f32 / count as f32);
        let first = ((from / hz).floor() as usize).max(1);
        let last = ((to / hz).ceil() as usize).max(first + 1).min(n / 2);
        let mut sum = 0.0f32;
        for k in first..last {
            sum += re[k] * re[k] + im[k] * im[k];
        }
        let power = sum / (last - first) as f32;
        let centre = (from * to).sqrt();
        *slot = 10.0 * (power.max(1e-12)).log10() + 3.0 * (centre / 100.0).log2();
    }
    out
}

pub struct Spectrum {
    source: Option<String>,
    pid: Option<u32>,
    stream: Option<CaptureStream>,
    looked: Option<Instant>,
    window: Vec<f32>,
    fresh: Vec<[f32; 2]>,
    levels: [f32; 5],
    peak: f32,
    peaks: [f32; 5],
    heard: Option<Instant>,
}

impl Spectrum {
    pub fn new() -> Self {
        Self {
            source: None,
            pid: None,
            stream: None,
            looked: None,
            window: vec![0.0; SIZE],
            fresh: Vec::new(),
            levels: [0.0; 5],
            peak: -60.0,
            peaks: [-60.0; 5],
            heard: None,
        }
    }

    pub fn follow(&mut self, source: &str) {
        let same = self.source.as_deref() == Some(source);
        if same && (self.stream.is_some() || self.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(3))) {
            return;
        }
        self.source = Some(source.to_string());
        self.looked = Some(Instant::now());
        let list: Vec<(u32, String, bool)> =
            sessions::list(&Outputs::All).into_iter().map(|s| (s.pid, s.exe, s.active)).collect();
        let pid = player_pid(source, &list);
        if pid != self.pid || self.stream.is_none() {
            self.stream = None;
            self.heard = None;
            self.pid = pid;
            self.stream = pid.and_then(|p| match CaptureStream::open(&Source::Process(p)) {
                Ok(s) => Some(s),
                Err(e) => {
                    log::info!("the equalizer follows a pattern, the player's sound could not be read: {e}");
                    None
                }
            });
        }
    }

    pub fn stop(&mut self) {
        self.stream = None;
        self.pid = None;
        self.source = None;
        self.heard = None;
        self.levels = [0.0; 5];
        self.peaks = [-60.0; 5];
    }

    pub fn levels(&mut self, count: usize, dt: f32) -> Option<[f32; 5]> {
        let stream = self.stream.as_mut()?;
        self.fresh.clear();
        if stream.samples(&mut self.fresh).is_err() {
            self.stream = None;
            return None;
        }
        let take = self.fresh.len().min(SIZE);
        if take > 0 {
            self.window.drain(..take);
            self.window.extend(self.fresh[self.fresh.len() - take..].iter().map(|[l, r]| (l + r) * 0.5));
            if self.fresh.iter().any(|[l, r]| l.abs() > 1e-4 || r.abs() > 1e-4) {
                self.heard = Some(Instant::now());
            }
        }
        if self.heard.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            return None;
        }
        let db = bands(&self.window, count);
        let loudest = db.iter().take(count).copied().fold(f32::MIN, f32::max);
        self.peak = if loudest > self.peak { loudest } else { self.peak - 6.0 * dt };
        let attack = 1.0 - (-dt / 0.03).exp();
        let release = 1.0 - (-dt / 0.14).exp();
        for i in 0..count {
            let d = db[i];
            self.peaks[i] = if d > self.peaks[i] { d } else { self.peaks[i] - 8.0 * dt };
            let top = self.peaks[i].max(self.peak - 15.0);
            let target = ((d - (top - RANGE)) / RANGE).clamp(0.0, 1.0).powf(1.8);
            let level = &mut self.levels[i];
            *level += (target - *level) * if target > *level { attack } else { release };
        }
        Some(self.levels.map(|l| 0.14 + 0.86 * l))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32) -> Vec<f32> {
        (0..SIZE).map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / RATE as f32).sin() * 0.5).collect()
    }

    fn loudest(db: [f32; 5], count: usize) -> usize {
        (0..count).max_by(|a, b| db[*a].total_cmp(&db[*b])).unwrap()
    }

    #[test]
    fn low_notes_lift_the_first_bar_and_high_notes_the_last() {
        assert_eq!(loudest(bands(&tone(70.0), 5), 5), 0);
        assert_eq!(loudest(bands(&tone(8000.0), 5), 5), 4);
        assert_eq!(loudest(bands(&tone(70.0), 4), 4), 0);
        assert_eq!(loudest(bands(&tone(8000.0), 4), 4), 3);
    }

    #[test]
    fn the_player_is_found_by_its_program() {
        let list = vec![
            (10, "discord.exe".to_string(), true),
            (20, "spotify.exe".to_string(), false),
            (21, "spotify.exe".to_string(), true),
            (30, "applemusic.exe".to_string(), false),
            (31, "amplibraryagent.exe".to_string(), true),
            (40, "msedge.exe".to_string(), true),
            (50, "tidalplayer.exe".to_string(), true),
        ];
        assert_eq!(player_pid("Spotify.exe", &list), Some(21));
        assert_eq!(player_pid("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", &list), Some(21));
        assert_eq!(player_pid("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", &list), Some(31));
        assert_eq!(player_pid("TIDAL.exe", &list), Some(50));
        assert_eq!(player_pid("MSEdge", &list), Some(40));
        assert_eq!(player_pid("308046B0AF4A39CB", &list), None);
        assert_eq!(player_pid("", &list), None);
    }
}
