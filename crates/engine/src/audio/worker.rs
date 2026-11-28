use super::sessions::{self, Outputs};
use super::timeline::{AudioTimeline, RATE};
use super::wasapi::{device_lost, CaptureStream, Source};
use crate::clock::{self, HighResTimer, TICKS_PER_SEC};
use crate::encode::aac::{AacEncoder, FRAME};
use crate::error::Result;
use crate::packet::{Packet, Payload, TrackCodec, TrackInfo};
use crate::stats::Stats;
use bytes::Bytes;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Arc;

const TICK: i64 = TICKS_PER_SEC / 25;
const LATENCY: i64 = RATE * 90 / 1000;
const AAC_PRIMING: i64 = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioTracks {
    Mixed,
    MixedAndSeparate,
    Separate,
}

#[derive(Debug, Clone)]
pub struct AudioPlan {
    pub desktop: Option<Source>,
    pub microphone: Option<Source>,
    pub tracks: AudioTracks,
    pub bitrate_kbps: u32,
}

pub struct Controls {
    pub stop: AtomicBool,
    pub mic_muted: AtomicBool,
    pub desktop_muted: AtomicBool,
    pub mic_gain: AtomicU32,
    pub desktop_gain: AtomicU32,
    pub apps: Mutex<Arc<HashMap<String, f32>>>,
}

impl Controls {
    pub fn new(mic_gain: f32, desktop_gain: f32, mic_muted: bool) -> Self {
        Self {
            stop: AtomicBool::new(false),
            mic_muted: AtomicBool::new(mic_muted),
            desktop_muted: AtomicBool::new(false),
            mic_gain: AtomicU32::new(mic_gain.to_bits()),
            desktop_gain: AtomicU32::new(desktop_gain.to_bits()),
            apps: Mutex::new(Arc::default()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Feed {
    Mix,
    Desktop,
    Mic,
}

struct Output {
    feed: Feed,
    encoder: AacEncoder,
    track: usize,
    next_index: i64,
}

struct Input {
    source: Source,
    stream: Option<CaptureStream>,
    timeline: AudioTimeline,
    retry_at: i64,
    checked_at: i64,
    warned: bool,
}

impl Input {
    fn new(source: Source) -> Self {
        Self {
            source,
            stream: None,
            timeline: AudioTimeline::default(),
            retry_at: 0,
            checked_at: 0,
            warned: false,
        }
    }

    fn service(&mut self, origin: i64, now: i64) {
        if self.stream.is_none() && now >= self.retry_at {
            match CaptureStream::open(&self.source) {
                Ok(s) => {
                    self.timeline.set_exact(s.exact());
                    self.stream = Some(s);
                    self.warned = false;
                }
                Err(e) => {
                    if !self.warned {
                        log::warn!("audio source {:?} unavailable: {e}", self.source);
                        self.warned = true;
                    }
                    self.retry_at = now + 2 * TICKS_PER_SEC;
                }
            }
        }
        if let Some(s) = &mut self.stream {
            if let Err(e) = s.drain(origin, &mut self.timeline) {
                if !device_lost(&e) {
                    log::warn!("audio read failed: {e}");
                }
                self.stream = None;
                self.retry_at = now + TICKS_PER_SEC / 2;
            }
        }
        if now - self.checked_at > 3 * TICKS_PER_SEC {
            self.checked_at = now;
            if self.stream.as_ref().is_some_and(|s| s.default_changed()) {
                log::info!("default audio device changed, reconnecting");
                self.stream = None;
                self.retry_at = now;
            }
        }
    }
}

const KEEP_QUIET_APP: i64 = 30 * TICKS_PER_SEC;

struct App {
    pid: u32,
    exe: String,
    input: Input,
    heard_at: i64,
}

struct AppMix {
    device: Option<String>,
    apps: Vec<App>,
    listed_at: i64,
    seen: Vec<u32>,
    roots: Vec<u32>,
}

impl AppMix {
    fn new(device: Option<String>) -> Self {
        Self {
            device,
            apps: Vec::new(),
            listed_at: 0,
            seen: Vec::new(),
            roots: Vec::new(),
        }
    }

    fn service(&mut self, origin: i64, now: i64) {
        if now - self.listed_at >= TICKS_PER_SEC / 2 {
            self.listed_at = now;
            let own = std::process::id();
            let mut all = sessions::list(&Outputs::One(self.device.clone()));
            all.retain(|s| s.pid != own && !s.exe.is_empty());
            let mut pids: Vec<u32> = all.iter().map(|s| s.pid).collect();
            pids.sort_unstable();
            if pids != self.seen {
                self.roots = sessions::roots(&pids);
                self.seen = pids;
            }
            for s in all.iter().filter(|s| s.active && self.roots.contains(&s.pid)) {
                match self.apps.iter_mut().find(|a| a.pid == s.pid) {
                    Some(a) => a.heard_at = now,
                    None => {
                        log::info!("audio: recording {} on its own", s.exe);
                        self.apps.push(App {
                            pid: s.pid,
                            exe: s.exe.clone(),
                            input: Input::new(Source::Process(s.pid)),
                            heard_at: now,
                        });
                    }
                }
            }
            let roots = &self.roots;
            self.apps
                .retain(|a| roots.contains(&a.pid) && now - a.heard_at < KEEP_QUIET_APP);
        }
        for a in &mut self.apps {
            a.input.service(origin, now);
        }
    }

    fn mix_into(&mut self, at: i64, gain: impl Fn(&str) -> f32, out: &mut [[f32; 2]]) -> f32 {
        let mut peak = 0f32;
        for a in &mut self.apps {
            peak = peak.max(a.input.timeline.mix_into(at, gain(&a.exe), out));
        }
        peak
    }
}

fn plan_tracks(plan: &AudioPlan) -> Vec<Feed> {
    match (&plan.desktop, &plan.microphone, plan.tracks) {
        (None, None, _) => vec![],
        (Some(_), None, _) => vec![Feed::Desktop],
        (None, Some(_), _) => vec![Feed::Mic],
        (Some(_), Some(_), AudioTracks::Mixed) => vec![Feed::Mix],
        (Some(_), Some(_), AudioTracks::MixedAndSeparate) => {
            vec![Feed::Mix, Feed::Desktop, Feed::Mic]
        }
        (Some(_), Some(_), AudioTracks::Separate) => vec![Feed::Desktop, Feed::Mic],
    }
}

fn track_name(plan: &AudioPlan, feed: Feed) -> String {
    let desktop = match plan.desktop {
        Some(Source::Process(_)) => "Game",
        _ => "Desktop",
    };
    match feed {
        Feed::Mix => format!("{desktop} + Microphone"),
        Feed::Desktop => format!("{desktop} audio"),
        Feed::Mic => "Microphone".into(),
    }
}

pub fn prepare(plan: &AudioPlan) -> Result<(Vec<TrackInfo>, AudioWorker)> {
    let mut infos = Vec::new();
    let mut outputs = Vec::new();
    for (i, feed) in plan_tracks(plan).into_iter().enumerate() {
        let track = i + 1;
        let encoder = AacEncoder::new(plan.bitrate_kbps)?;
        infos.push(TrackInfo {
            name: track_name(plan, feed),
            codec: TrackCodec::Aac {
                sample_rate: RATE as u32,
                channels: 2,
                bitrate: encoder.bitrate,
                asc: encoder.asc.clone(),
            },
        });
        outputs.push(Output {
            feed,
            encoder,
            track,
            next_index: 0,
        });
    }
    Ok((
        infos,
        AudioWorker {
            game_exe: match &plan.desktop {
                Some(Source::Process(pid)) => Some(sessions::exe_of(*pid).0),
                _ => None,
            },
            desktop: plan.desktop.clone().map(Input::new),
            apps: None,
            mic: plan.microphone.clone().map(Input::new),
            outputs,
        },
    ))
}

pub struct AudioWorker {
    desktop: Option<Input>,
    apps: Option<AppMix>,
    game_exe: Option<String>,
    mic: Option<Input>,
    outputs: Vec<Output>,
}

impl AudioWorker {
    pub fn run(
        mut self,
        origin: i64,
        controls: Arc<Controls>,
        stats: Arc<Stats>,
        deliver: impl Fn(Packet),
    ) -> Result<()> {
        let timer = HighResTimer::new()
            .map_err(|e| crate::EngineError::other(format!("Audio timer: {e}")))?;
        let mut next_wake = clock::now();
        let mut cursor: i64 = 0;
        let mut desktop_buf = vec![[0f32; 2]; FRAME];
        let mut mic_buf = vec![[0f32; 2]; FRAME];
        let mut mix_buf = vec![[0f32; 2]; FRAME];
        let mut encoded = Vec::new();
        while !controls.stop.load(Relaxed) {
            next_wake += TICK;
            let now = clock::now();
            if next_wake < now {
                next_wake = now + TICK;
            }
            timer.sleep_until(next_wake);
            let now = clock::now();
            let rules = controls.apps.lock().clone();
            let per_app = !rules.is_empty()
                && self
                    .desktop
                    .as_ref()
                    .is_some_and(|d| matches!(d.source, Source::Loopback(_) | Source::AllButUs));
            if per_app && self.apps.is_none() {
                log::info!("audio: recording programs one at a time, {} with their own volume", rules.len());
                let device = match self.desktop.as_ref().map(|d| &d.source) {
                    Some(Source::Loopback(id)) => id.clone(),
                    _ => None,
                };
                self.apps = Some(AppMix::new(device));
                if let Some(d) = &mut self.desktop {
                    d.stream = None;
                }
            } else if !per_app && self.apps.take().is_some() {
                log::info!("audio: recording the whole device again");
            }
            match (&mut self.apps, &mut self.desktop) {
                (Some(apps), _) => apps.service(origin, now),
                (None, Some(i)) => i.service(origin, now),
                (None, None) => {}
            }
            if let Some(i) = &mut self.mic {
                i.service(origin, now);
            }
            let safe_end = (now - origin) * RATE / TICKS_PER_SEC - LATENCY;
            if safe_end - cursor > RATE * 5 {
                let jump = safe_end - RATE - cursor;
                cursor += jump;
                for out in &mut self.outputs {
                    out.next_index += jump;
                }
            }
            let desktop_gain = if controls.desktop_muted.load(Relaxed) {
                0.0
            } else {
                f32::from_bits(controls.desktop_gain.load(Relaxed))
            };
            let mic_gain = if controls.mic_muted.load(Relaxed) {
                0.0
            } else {
                f32::from_bits(controls.mic_gain.load(Relaxed))
            };
            let (mut desktop_peak, mut mic_peak) = (0f32, 0f32);
            while cursor + FRAME as i64 <= safe_end {
                desktop_buf.fill([0.0; 2]);
                mic_buf.fill([0.0; 2]);
                if let Some(apps) = &mut self.apps {
                    let gain = |exe: &str| desktop_gain * rules.get(exe).copied().unwrap_or(1.0);
                    let p = apps.mix_into(cursor, gain, &mut desktop_buf);
                    desktop_peak = desktop_peak.max(p);
                } else if let Some(i) = &mut self.desktop {
                    let own = self.game_exe.as_ref().and_then(|e| rules.get(e)).copied();
                    let p = i.timeline.mix_into(cursor, desktop_gain * own.unwrap_or(1.0), &mut desktop_buf);
                    desktop_peak = desktop_peak.max(p);
                }
                if let Some(i) = &mut self.mic {
                    let p = i.timeline.mix_into(cursor, mic_gain, &mut mic_buf);
                    mic_peak = mic_peak.max(p);
                }
                for out in &mut self.outputs {
                    let source: &[[f32; 2]] = match out.feed {
                        Feed::Desktop => &desktop_buf,
                        Feed::Mic => &mic_buf,
                        Feed::Mix => {
                            for ((m, d), c) in
                                mix_buf.iter_mut().zip(&desktop_buf).zip(&mic_buf)
                            {
                                *m = [d[0] + c[0], d[1] + c[1]];
                            }
                            &mix_buf
                        }
                    };
                    encoded.clear();
                    out.encoder.encode(source, &mut encoded)?;
                    if out.next_index == 0 {
                        out.next_index = cursor;
                    }
                    for data in encoded.drain(..) {
                        stats.audio_bytes.fetch_add(data.len() as u64, Relaxed);
                        let start = out.next_index - AAC_PRIMING;
                        let pts = start * TICKS_PER_SEC / RATE;
                        let end = (start + FRAME as i64) * TICKS_PER_SEC / RATE;
                        out.next_index += FRAME as i64;
                        if end <= 0 {
                            continue;
                        }
                        deliver(Packet {
                            track: out.track,
                            pts,
                            duration: end - pts,
                            keyframe: true,
                            data: Payload::Memory(Bytes::from(data)),
                        });
                    }
                }
                cursor += FRAME as i64;
            }
            stats.desktop_level.store(desktop_peak.to_bits(), Relaxed);
            stats.mic_level.store(mic_peak.to_bits(), Relaxed);
        }
        for i in self.desktop.iter().chain(&self.mic) {
            if i.stream.as_ref().is_some_and(|s| s.exact()) && i.timeline.repaired > 0 {
                log::warn!(
                    "{:?}: {} ms of sound did not arrive",
                    i.source,
                    i.timeline.repaired as i64 * 1000 / RATE
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(desktop: bool, mic: bool, tracks: AudioTracks) -> Vec<String> {
        let plan = AudioPlan {
            desktop: desktop.then_some(Source::Loopback(None)),
            microphone: mic.then_some(Source::Microphone(None)),
            tracks,
            bitrate_kbps: 160,
        };
        plan_tracks(&plan)
            .into_iter()
            .map(|f| track_name(&plan, f))
            .collect()
    }

    #[test]
    fn desktop_and_microphone_can_be_stored_three_ways() {
        use AudioTracks::*;
        assert_eq!(names(true, true, Mixed), ["Desktop + Microphone"]);
        assert_eq!(names(true, true, Separate), ["Desktop audio", "Microphone"]);
        assert_eq!(
            names(true, true, MixedAndSeparate),
            ["Desktop + Microphone", "Desktop audio", "Microphone"]
        );
        for t in [Mixed, MixedAndSeparate, Separate] {
            assert_eq!(names(true, false, t), ["Desktop audio"]);
            assert_eq!(names(false, true, t), ["Microphone"]);
            assert!(names(false, false, t).is_empty());
        }
    }
}
