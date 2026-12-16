use crate::display::DisplayEvent;
use crate::library::Library;
use crate::paths::{self, Paths};
use crate::{hotkeys, memory, overlay, sound, state, storage};
use crossbeam_channel::{unbounded, Receiver, RecvTimeoutError, Sender};
use hindsight_engine::audio::wasapi::Source;
use hindsight_engine::capture::{CaptureMethod, Fault};
use hindsight_engine::encode::{video, EncoderPreference, VideoCodec};
use hindsight_engine::session::{RecordingStatus, Replay, SessionInfo};
use hindsight_engine::stats::StatsSnapshot;
use hindsight_engine::targets::{self, ForegroundWatcher, WindowInfo};
use hindsight_engine::{
    AudioConfig, AudioTracks, BufferConfig, BufferStorage, CaptureTarget, EngineError, EngineEvent,
    Recorder, SessionConfig, VideoConfig,
};
use hindsight_store::settings::{CaptureMode, Preset};
use hindsight_store::Settings;
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureState {
    Off,
    Waiting,
    Starting,
    Buffering,
    Recording,
    Paused,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetInfo {
    pub kind: &'static str,
    pub name: String,
    pub game: Option<String>,
    /// Picked by Hindsight because it follows the game, not chosen by the user.
    pub automatic: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: CaptureState,
    pub background_capture: bool,
    pub replay_seconds: u32,
    pub target: Option<TargetInfo>,
    pub message: Option<String>,
    pub session: Option<SessionInfo>,
    pub recording: Option<RecordingStatus>,
    pub mic_enabled: bool,
    pub mic_muted: bool,
    pub buffered: f64,
    pub saving: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveStats {
    pub status: Status,
    pub stats: Option<StatsSnapshot>,
    pub buffer_bytes: u64,
    pub buffer_memory_bytes: u64,
    pub uptime: f64,
}

enum Command {
    Reconcile,
    Settings(Box<Settings>),
    Foreground,
    Engine(u64, EngineEvent),
    StartRecording(Sender<Result<(), String>>),
    StopRecording(Sender<Result<(), String>>),
    Display(DisplayEvent),
    Simulate(String, Sender<Result<(), String>>),
    Shutdown(Sender<()>),
}

#[derive(Debug, Clone, PartialEq)]
struct Desired {
    target: CaptureTarget,
    kind: &'static str,
    name: String,
    game: Option<String>,
    pid: u32,
    automatic: bool,
}

#[derive(Clone)]
struct Session {
    id: u64,
    recorder: Arc<Recorder>,
    desired: Desired,
    signature: String,
    screen: Option<(u32, u32, u32)>,
}

#[derive(Default)]
struct Shared {
    session: Option<Session>,
    replay: Option<(Arc<Replay>, Option<String>, Option<SessionInfo>, Instant)>,
    state: Option<CaptureState>,
    message: Option<String>,
    recording_row: Option<i64>,
}

#[derive(Default)]
struct PictureCache {
    source: Option<(std::path::PathBuf, Option<std::time::SystemTime>)>,
    image: Option<Arc<hindsight_engine::grade::OverlayImage>>,
    frames: Option<Arc<hindsight_engine::picture::Animation>>,
}

pub struct Controller {
    app: AppHandle,
    library: Arc<Library>,
    paths: Paths,
    settings: Mutex<Settings>,
    shared: Arc<Mutex<Shared>>,
    tx: Sender<Command>,
    rx: Mutex<Option<Receiver<Command>>>,
    mic_muted: AtomicBool,
    overlay: Mutex<Option<hindsight_engine::grade::Overlay>>,
    input: Mutex<Option<hindsight_engine::grade::Overlay>>,
    picture: Mutex<PictureCache>,
    saving: AtomicBool,
    closing: AtomicBool,
    session_counter: AtomicU64,
}

impl Controller {
    pub fn new(app: AppHandle, library: Arc<Library>, paths: Paths, settings: Settings) -> Self {
        let (tx, rx) = unbounded();
        Self {
            app,
            library,
            paths,
            settings: Mutex::new(settings),
            shared: Arc::new(Mutex::new(Shared::default())),
            tx,
            rx: Mutex::new(Some(rx)),
            mic_muted: AtomicBool::new(false),
            overlay: Mutex::new(None),
            input: Mutex::new(None),
            picture: Mutex::new(PictureCache::default()),
            saving: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            session_counter: AtomicU64::new(1),
        }
    }

    pub fn start(self: &Arc<Self>) {
        let Some(rx) = self.rx.lock().take() else {
            return;
        };
        let me = self.clone();
        let spawned = std::thread::Builder::new()
            .name("capture-control".into())
            .spawn(move || {
                let tx = me.tx.clone();
                let watcher = ForegroundWatcher::start(move || {
                    let _ = tx.send(Command::Foreground);
                });
                if let Err(e) = &watcher {
                    log::error!("game detection unavailable: {e}");
                }
                let tx = me.tx.clone();
                crate::display::watch(move |e| {
                    let _ = tx.send(Command::Display(e));
                });
                Worker {
                    me: me.clone(),
                    game: None,
                    last_exe: None,
                    scan_at: None,
                    manual_wanted: false,
                    retry_at: None,
                    failures: 0,
                    recheck: Vec::new(),
                    candidate: None,
                    trim_at: None,
                    forget_replay_at: None,
                    unsupported_until_change: None,
                    display_check_at: None,
                    refresh_at: None,
                }
                .run(rx);
            });
        if let Err(e) = spawned {
            log::error!("capture control thread: {e}");
        }
    }

    pub fn apply_settings(&self, settings: Settings) {
        *self.settings.lock() = settings.clone();
        if let Some(r) = self.recorder() {
            self.give_picture(&r, &settings);
        }
        let _ = self.tx.send(Command::Settings(Box::new(settings)));
    }

    /// Hands the user's overlay picture to `recorder`, moving or still, or takes it away.
    fn give_picture(&self, recorder: &Recorder, s: &Settings) {
        let (picture, frames) = self.picture_overlay(s);
        recorder.set_moving_picture(picture, frames);
    }

    /// The user's overlay picture as it should be drawn, and all its frames when it moves, or
    /// nothing when it is off or cannot be read. The file is read again only when its path or its
    /// last change time is new.
    fn picture_overlay(
        &self,
        s: &Settings,
    ) -> (Option<hindsight_engine::grade::Overlay>, Option<Arc<hindsight_engine::picture::Animation>>) {
        use hindsight_engine::picture;
        let p = &s.recording.picture;
        if !p.wanted() {
            return (None, None);
        }
        let path = std::path::PathBuf::from(p.path.trim());
        let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let mut cache = self.picture.lock();
        let source = (path.clone(), stamp);
        if cache.source.as_ref() != Some(&source) {
            let moving = match self.library.tools() {
                Ok(tools) => picture::load_animation(&path, &tools.ffmpeg, picture::MAX_SIDE),
                Err(_) => Ok(None),
            };
            (cache.image, cache.frames) = match moving {
                Ok(Some(a)) if !a.is_empty() => {
                    log::info!(
                        "overlay picture moves: {} frames, {} ms loop, {}x{}, {:.1} MB",
                        a.len(),
                        a.loop_ms(),
                        a.frames[0].width,
                        a.frames[0].height,
                        a.bytes() as f64 / 1048576.0
                    );
                    (Some(a.frames[0].clone()), Some(Arc::new(a)))
                }
                Ok(_) => match picture::load(&path, picture::MAX_SIDE) {
                    Ok(image) => {
                        log::info!("overlay picture {}x{}", image.width, image.height);
                        (Some(Arc::new(image)), None)
                    }
                    Err(e) => {
                        log::warn!("{e}; clips are saved without it");
                        (None, None)
                    }
                },
                Err(e) => {
                    log::warn!("{e}; clips are saved without it");
                    (None, None)
                }
            };
            cache.source = Some(source);
        }
        let Some(image) = cache.image.clone() else {
            return (None, None);
        };
        (
            Some(picture::overlay(image, &p.position, p.x, p.y, p.size, p.opacity, p.margin)),
            cache.frames.clone(),
        )
    }

    pub fn session_view(&self) -> Option<(u32, Option<String>)> {
        let (height, target) = {
            let shared = self.shared.lock();
            let s = shared.session.as_ref()?;
            (s.recorder.info().height, s.desired.target.clone())
        };
        let monitor = match target {
            CaptureTarget::Monitor { device } => targets::find_monitor(device.as_deref()).map(|m| m.device),
            CaptureTarget::Window { .. } => None,
        };
        Some((height, monitor))
    }

    pub fn set_overlay(&self, overlay: Option<hindsight_engine::grade::Overlay>) {
        *self.overlay.lock() = overlay.clone();
        if let Some(r) = self.recorder() {
            r.set_overlay(overlay);
        }
    }

    /// The input overlay (chosen keys and mouse), burned into the clips of this and later sessions.
    pub fn set_input_overlay(&self, overlay: Option<hindsight_engine::grade::Overlay>) {
        *self.input.lock() = overlay.clone();
        if let Some(r) = self.recorder() {
            r.set_input(overlay);
        }
    }

    /// Frame rate and height of the running capture, for the input overlay's size and pace.
    pub fn session_pace(&self) -> Option<(u32, u32)> {
        let shared = self.shared.lock();
        let info = shared.session.as_ref()?.recorder.info();
        Some((info.fps, info.height))
    }

    /// The captured game's process (0 if none), and whether the capture is a whole screen, so
    /// Proof mode only counts input while that game is in front.
    pub fn session_target(&self) -> Option<(u32, bool)> {
        let shared = self.shared.lock();
        let d = &shared.session.as_ref()?.desired;
        Some((d.pid, d.kind == "monitor"))
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(Command::Reconcile);
    }

    pub fn simulate_fault(&self, kind: &str) -> Result<(), String> {
        let (tx, rx) = unbounded();
        self.tx
            .send(Command::Simulate(kind.to_string(), tx))
            .map_err(|_| "Capture control is not running.".to_string())?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Capture control did not answer.".to_string())?
    }

    pub fn shutdown(&self) {
        self.closing.store(true, Relaxed);
        let (tx, rx) = unbounded();
        if self.tx.send(Command::Shutdown(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(20));
        }
    }

    pub fn status(&self) -> Status {
        let s = self.settings.lock().clone();
        let shared = self.shared.lock();
        let session = shared.session.as_ref();
        let recording = session.and_then(|s| s.recorder.recording());
        let mut st = shared.state.unwrap_or(CaptureState::Off);
        if let Some(r) = &recording {
            st = if r.paused {
                CaptureState::Paused
            } else {
                CaptureState::Recording
            };
        }
        let fresh = s.recording.fresh_clips;
        let buffered = match (session, &shared.replay) {
            (Some(x), _) => x.recorder.replay().map_or(0.0, |r| r.available(fresh)),
            (None, Some((r, ..))) => r.available(fresh),
            _ => 0.0,
        };
        Status {
            state: st,
            background_capture: s.recording.background_capture,
            replay_seconds: s.recording.replay_seconds,
            target: session.map(|s| TargetInfo {
                kind: s.desired.kind,
                name: s.desired.name.clone(),
                game: s.desired.game.clone(),
                automatic: s.desired.automatic,
            }),
            message: shared.message.clone(),
            session: session.map(|s| s.recorder.info().clone()),
            recording,
            mic_enabled: s.audio.microphone,
            mic_muted: self.mic_muted.load(Relaxed),
            buffered: buffered.min(s.recording.replay_seconds as f64),
            saving: self.saving.load(Relaxed),
        }
    }

    pub fn live(&self) -> LiveStats {
        let status = self.status();
        let shared = self.shared.lock();
        let session = shared.session.as_ref();
        let buffer = session
            .map(|s| s.recorder.buffer_info())
            .unwrap_or_default();
        LiveStats {
            status,
            stats: session.map(|s| s.recorder.stats()),
            buffer_bytes: buffer.bytes as u64,
            buffer_memory_bytes: buffer.memory_bytes as u64,
            uptime: session.map(|s| s.recorder.uptime_seconds()).unwrap_or(0.0),
        }
    }

    fn publish(&self) {
        if self.closing.load(Relaxed) {
            return;
        }
        let status = self.status();
        crate::tray::update(&self.app, &status);
        let _ = self.app.emit("status", status);
    }

    pub fn game_in_focus(&self) -> bool {
        let shared = self.shared.lock();
        shared.session.is_some() && targets::foreground().is_some_and(|w| w.is_game)
    }

    pub fn save_replay(self: &Arc<Self>, seconds: Option<u32>) {
        let s = self.settings.lock().clone();
        let seconds = seconds.unwrap_or(s.recording.replay_seconds);
        let source = {
            let shared = self.shared.lock();
            match (&shared.session, &shared.replay) {
                (Some(x), _) => x
                    .recorder
                    .replay()
                    .map(|r| (r, x.desired.game.clone(), Some(x.recorder.info().clone()))),
                (None, Some((r, g, i, _))) => Some((r.clone(), g.clone(), i.clone())),
                _ => None,
            }
        };
        let Some((replay, game, info)) = source else {
            let status = self.status();
            let why = match status.state {
                CaptureState::Off => "Background capture is off.".to_string(),
                CaptureState::Waiting => status
                    .message
                    .unwrap_or_else(|| "No game is being captured yet.".into()),
                _ => "Nothing has been captured yet.".to_string(),
            };
            self.feedback_error("Nothing to save", &why);
            return;
        };
        if self.saving.swap(true, Relaxed) {
            return;
        }
        let pending = match replay.grab(seconds, s.recording.fresh_clips) {
            Ok(p) => p,
            Err(e @ EngineError::AlreadySaved) => {
                self.saving.store(false, Relaxed);
                if s.general.overlay_on_clip && s.recording.preset != Preset::Performance {
                    overlay::show("Already saved", &e.to_string());
                }
                state::notify(&self.app, "info", "Already saved", Some(e.to_string()));
                return;
            }
            Err(e) => {
                self.saving.store(false, Relaxed);
                self.feedback_error("Nothing to save", &e.to_string());
                return;
            }
        };
        let me = self.clone();
        let spawned = std::thread::Builder::new()
            .name("save-replay".into())
            .spawn(move || {
                let label = game.clone().unwrap_or_else(|| "Desktop".into());
                let dir = me.paths.clips(&s).join(paths::safe_name(&label));
                let file = paths::unique(&dir, &format!("{label} {}", paths::timestamp()), "mp4");
                let result = pending.write(&file);
                me.saving.store(false, Relaxed);
                match result {
                    Ok(written) => {
                        if s.general.sound_on_clip {
                            sound::saved();
                        }
                        if s.general.overlay_on_clip && s.recording.preset != Preset::Performance {
                            let secs = (written.duration_ms as f64 / 1000.0).round();
                            overlay::show("Clip saved", &format!("Last {secs:.0} s · {label}"));
                        }
                        if let Err(e) = me.library.add_capture(
                            &file,
                            hindsight_store::ClipKind::Clip,
                            game,
                            &written,
                            info.as_ref(),
                        ) {
                            me.feedback_error("The clip was saved but not added", &e.to_string());
                        }
                    }
                    Err(e) => me.feedback_error("Could not save the clip", &e.to_string()),
                }
                me.publish();
            });
        if spawned.is_err() {
            self.saving.store(false, Relaxed);
        }
        self.publish();
    }

    fn feedback_error(&self, title: &str, detail: &str) {
        let g = self.settings.lock().general.clone();
        if g.sound_on_clip {
            sound::failed();
        }
        if g.overlay_on_clip {
            overlay::show(title, detail);
        }
        state::notify(&self.app, "error", title, Some(detail.to_string()));
    }

    pub fn start_recording(&self) -> Result<(), String> {
        let (tx, rx) = unbounded();
        self.tx
            .send(Command::StartRecording(tx))
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(15))
            .map_err(|_| "Starting the recording took too long.".to_string())?
    }

    pub fn stop_recording(&self) -> Result<(), String> {
        let (tx, rx) = unbounded();
        self.tx
            .send(Command::StopRecording(tx))
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(70))
            .map_err(|_| "Stopping the recording took too long.".to_string())?
    }

    pub fn toggle_recording(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            let active = me.status().recording.is_some();
            let result = if active {
                me.stop_recording()
            } else {
                me.start_recording()
            };
            if let Err(e) = result {
                let title = if active {
                    "Could not stop recording"
                } else {
                    "Could not start recording"
                };
                me.feedback_error(title, &e);
            }
        });
    }

    pub fn toggle_pause(&self) -> Result<bool, String> {
        let recorder = self.recorder().ok_or("No recording is in progress.")?;
        let status = recorder.recording().ok_or("No recording is in progress.")?;
        recorder
            .pause_recording(!status.paused)
            .map_err(|e| e.to_string())?;
        let g = self.settings.lock().general.clone();
        if g.overlay_on_clip {
            overlay::show(
                if status.paused {
                    "Recording resumed"
                } else {
                    "Recording paused"
                },
                "",
            );
        }
        self.publish();
        Ok(!status.paused)
    }

    pub fn toggle_mic(&self) -> bool {
        let s = self.settings.lock().clone();
        if !s.audio.microphone {
            if s.general.overlay_on_clip {
                overlay::show("Microphone is off", "Turn it on in Settings");
            }
            return true;
        }
        let muted = !self.mic_muted.load(Relaxed);
        self.set_mic_muted(muted);
        if s.general.overlay_on_clip {
            overlay::show(if muted { "Microphone muted" } else { "Microphone on" }, "");
        }
        muted
    }

    pub fn set_mic_muted(&self, muted: bool) {
        self.mic_muted.store(muted, Relaxed);
        if let Some(r) = self.recorder() {
            r.set_mic_muted(muted);
        }
        self.publish();
    }

    fn recorder(&self) -> Option<Arc<Recorder>> {
        self.shared
            .lock()
            .session
            .as_ref()
            .map(|s| s.recorder.clone())
    }
}

fn grade_for(luts: &std::path::Path, s: &Settings, game: Option<&str>) -> hindsight_engine::grade::Grade {
    game.and_then(|g| s.recording.color_for(g))
        .map(|c| hindsight_engine::grade::Grade {
            brightness: c.brightness,
            contrast: c.contrast,
            saturation: c.saturation,
            lut: crate::luts::for_capture(luts, &c.lut, c.lut_strength),
        })
        .unwrap_or_default()
}

fn microphone(s: &Settings) -> Source {
    #[cfg(feature = "e2e")]
    if std::env::var_os("HINDSIGHT_FAKE_MIC").is_some() {
        return Source::Loopback(None);
    }
    Source::Microphone(s.audio.mic_device.clone())
}

fn screen_of(target: &CaptureTarget) -> Option<(u32, u32, u32)> {
    let CaptureTarget::Monitor { device } = target else {
        return None;
    };
    targets::find_monitor(device.as_deref())
        .filter(|m| device.as_deref().is_none_or(|d| m.device == d))
        .map(|m| (m.width, m.height, m.refresh))
}

const SETTLE: Duration = Duration::from_secs(4);
const SETTLE_AFTER_GAME: Duration = Duration::from_secs(20);
/// How long another sure game has to stay in front before Hindsight lets go of the current one.
const SWITCH: Duration = Duration::from_secs(3);
/// How often to look for a game that runs behind other windows while none is followed.
const SCAN_EVERY: Duration = Duration::from_secs(5);
const TRIM_AFTER_START: Duration = Duration::from_secs(8);
const KEEP_REPLAY: Duration = Duration::from_secs(180);

/// Since when the window in front has been waiting to count, and when it will count. A sure game
/// counts at once when nothing is followed, and after a short wait when it would replace a game.
/// A guess (an unknown program filling the screen) waits longer.
fn settle(
    candidate: Option<(isize, Instant)>,
    hwnd: isize,
    certain: bool,
    playing: bool,
    now: Instant,
) -> (Instant, Instant) {
    let since = candidate.filter(|c| c.0 == hwnd).map_or(now, |c| c.1);
    let wait = match (certain, playing) {
        (true, false) => Duration::ZERO,
        (true, true) => SWITCH,
        (false, false) => SETTLE,
        (false, true) => SETTLE_AFTER_GAME,
    };
    (since, since + wait)
}

/// Whether the source follows the game by itself: "Active game", or "Window" with nothing pinned.
fn follows_game(s: &Settings) -> bool {
    match s.recording.mode {
        CaptureMode::Auto => true,
        CaptureMode::Window => s.recording.window.is_none(),
        CaptureMode::Monitor => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Follow {
    /// Stay with the game followed now (or with nothing).
    Keep,
    /// Follow the window in front from now on.
    Adopt,
    /// Follow the window in front if it is still there at the given time.
    Wait { since: Instant, at: Instant },
}

/// What to do when `front` is the window in front while `current` is followed. Chat, browsers and
/// other programs that are not games never take over, so a quick look at Discord keeps the game.
fn follow(
    current: Option<&WindowInfo>,
    front: &WindowInfo,
    candidate: Option<(isize, Instant)>,
    now: Instant,
) -> Follow {
    if !targets::usable(front) {
        return Follow::Keep;
    }
    if let Some(g) = current {
        if g.hwnd == front.hwnd && g.app == front.app {
            return Follow::Keep;
        }
        if g.pid == front.pid {
            return Follow::Adopt;
        }
    }
    let (since, at) = settle(candidate, front.hwnd, front.certain, current.is_some(), now);
    if now < at {
        Follow::Wait { since, at }
    } else {
        Follow::Adopt
    }
}

struct Worker {
    me: Arc<Controller>,
    game: Option<WindowInfo>,
    /// The program of the game followed last, so it wins again when it comes back.
    last_exe: Option<String>,
    scan_at: Option<Instant>,
    manual_wanted: bool,
    retry_at: Option<Instant>,
    failures: u32,
    recheck: Vec<Instant>,
    candidate: Option<(isize, Instant)>,
    trim_at: Option<Instant>,
    forget_replay_at: Option<Instant>,
    unsupported_until_change: Option<Desired>,
    display_check_at: Option<Instant>,
    refresh_at: Option<(Instant, &'static str)>,
}

impl Worker {
    fn run(mut self, rx: Receiver<Command>) {
        self.follow_foreground();
        self.reconcile();
        loop {
            let now = Instant::now();
            let wake = self
                .recheck
                .iter()
                .copied()
                .chain(self.retry_at)
                .chain(self.trim_at)
                .chain(self.forget_replay_at)
                .chain(self.display_check_at)
                .chain(self.refresh_at.map(|r| r.0))
                .chain(self.scan_at)
                .min()
                .map(|t| t.saturating_duration_since(now));
            let command = match wake {
                Some(d) => match rx.recv_timeout(d) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
                None => match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                },
            };
            match command {
                Some(Command::Shutdown(reply)) => {
                    self.manual_wanted = false;
                    self.end_session();
                    let _ = reply.send(());
                    return;
                }
                Some(c) => self.handle(c),
                None => {
                    let now = Instant::now();
                    let scan = self.scan_at.is_some_and(|t| t <= now);
                    if scan {
                        self.scan_at = None;
                    }
                    let due = self.recheck.iter().any(|t| *t <= now) || scan;
                    self.recheck.retain(|t| *t > now);
                    if due {
                        self.follow_foreground();
                    }
                    if self.forget_replay_at.is_some_and(|t| t <= now) {
                        self.forget_replay_at = None;
                        self.me.shared.lock().replay = None;
                        self.me.publish();
                        memory::trim();
                    }
                    if self.trim_at.is_some_and(|t| t <= now) {
                        self.trim_at = None;
                        memory::trim();
                    }
                    if self.display_check_at.is_some_and(|t| t <= now) {
                        self.display_check_at = None;
                        self.display_changed();
                    }
                    if let Some((t, why)) = self.refresh_at {
                        if t <= now {
                            self.refresh_at = None;
                            self.refresh_capture(why);
                        }
                    }
                    let retry = self.retry_at.is_some_and(|t| t <= now);
                    if retry {
                        self.retry_at = None;
                    }
                    if due || retry {
                        self.reconcile();
                    }
                }
            }
        }
    }

    fn handle(&mut self, c: Command) {
        match c {
            Command::Reconcile => {
                self.failures = 0;
                self.retry_at = None;
                self.unsupported_until_change = None;
                self.follow_foreground();
                self.reconcile();
            }
            Command::Settings(s) => {
                self.failures = 0;
                self.retry_at = None;
                self.unsupported_until_change = None;
                if let Some(r) = self.me.recorder() {
                    r.set_gains(s.audio.desktop_gain, s.audio.mic_gain);
                    r.set_app_gains(crate::appaudio::recording_gains(&s));
                    let game = self.me.shared.lock().session.as_ref().and_then(|x| x.desired.game.clone());
                    r.set_grade(grade_for(&self.me.paths.luts(), &s, game.as_deref()));
                }
                self.follow_foreground();
                self.reconcile();
                self.me.publish();
            }
            Command::Foreground => {
                self.update_focus();
                if self.follows_game() {
                    let now = Instant::now();
                    self.recheck =
                        vec![now + Duration::from_millis(1500), now + Duration::from_secs(5)];
                    self.follow_foreground();
                    self.reconcile();
                } else if self.mode() == CaptureMode::Monitor {
                    let now = Instant::now();
                    self.recheck =
                        vec![now + Duration::from_millis(1500), now + Duration::from_secs(5)];
                    self.reconcile();
                } else if self.mode() == CaptureMode::Window && self.session_id().is_none() {
                    self.reconcile();
                }
            }
            Command::Engine(id, event) => self.engine_event(id, event),
            Command::Display(e) => self.display_event(e),
            Command::Simulate(kind, reply) => {
                let _ = reply.send(self.simulate(&kind));
            }
            Command::StartRecording(reply) => {
                let result = self.start_recording();
                let _ = reply.send(result);
                self.me.publish();
            }
            Command::StopRecording(reply) => {
                let result = self.stop_recording();
                let _ = reply.send(result);
                self.reconcile();
                self.me.publish();
            }
            Command::Shutdown(_) => {}
        }
    }

    fn mode(&self) -> CaptureMode {
        self.me.settings.lock().recording.mode
    }

    fn follows_game(&self) -> bool {
        follows_game(&self.me.settings.lock())
    }

    fn session_id(&self) -> Option<u64> {
        self.me.shared.lock().session.as_ref().map(|s| s.id)
    }

    fn is_recording(&self) -> bool {
        self.me.recorder().is_some_and(|r| r.recording().is_some())
    }

    fn follow_foreground(&mut self) {
        if let Some(g) = &self.game {
            if !targets::window_alive(g.hwnd) {
                let pid = g.pid;
                self.game = None;
                if let Some(w) = Self::same_game(pid) {
                    log::info!("{} opened a new window", w.app);
                    self.game = Some(w);
                }
            }
        }
        if !self.follows_game() {
            self.scan_at = None;
            return;
        }
        let candidate = self.candidate.take();
        let now = Instant::now();
        let front = targets::foreground();
        let verdict = front
            .as_ref()
            .map_or(Follow::Keep, |w| follow(self.game.as_ref(), w, candidate, now));
        match (verdict, front) {
            (Follow::Adopt, Some(w)) => self.adopt(w),
            (Follow::Wait { since, at }, Some(w)) => {
                self.candidate = Some((w.hwnd, since));
                self.recheck.push(at + Duration::from_millis(50));
            }
            _ if self.game.is_none() => {
                let all = targets::windows();
                if let Some(w) = targets::running_game(&all, self.last_exe.as_deref()) {
                    self.adopt(w.clone());
                }
            }
            _ => {}
        }
        self.scan_at = self.game.is_none().then(|| now + SCAN_EVERY);
    }

    fn adopt(&mut self, w: WindowInfo) {
        if self.game.as_ref().is_none_or(|g| g.pid != w.pid) {
            log::info!("game detected: {} ({})", w.app, w.exe);
        }
        self.last_exe = Some(w.exe.clone());
        self.game = Some(w);
    }

    /// Another window of the same game process, for games that close their window and open a new
    /// one, for example when they switch between fullscreen and a window.
    fn same_game(pid: u32) -> Option<WindowInfo> {
        targets::windows()
            .into_iter()
            .find(|w| w.pid == pid && targets::usable(w))
    }

    fn desired(&self) -> Result<Option<Desired>, String> {
        let s = self.me.settings.lock().clone();
        if !s.recording.background_capture && !self.manual_wanted {
            return Ok(None);
        }
        let monitor = |device: Option<&str>| -> Option<Desired> {
            let m = targets::find_monitor(device)?;
            let fg = targets::foreground().filter(|w| w.is_game);
            Some(Desired {
                target: CaptureTarget::Monitor {
                    device: Some(m.device.clone()),
                },
                kind: "monitor",
                name: m.name,
                game: fg.as_ref().map(|w| w.app.clone()),
                pid: fg.map(|w| w.pid).unwrap_or(0),
                automatic: false,
            })
        };
        let automatic = follows_game(&s);
        let window = |w: &WindowInfo| Desired {
            target: CaptureTarget::Window { hwnd: w.hwnd },
            kind: if w.is_game { "game" } else { "window" },
            name: w.app.clone(),
            game: Some(w.app.clone()),
            pid: w.pid,
            automatic,
        };
        match (s.recording.mode, &s.recording.window) {
            (CaptureMode::Monitor, _) => monitor(s.recording.monitor.as_deref())
                .map(Some)
                .ok_or_else(|| "No monitor is connected.".into()),
            (CaptureMode::Window, Some(choice)) => {
                let all = targets::windows();
                let found = all
                    .iter()
                    .find(|w| w.exe == choice.exe && w.title == choice.title)
                    .or_else(|| all.iter().find(|w| w.exe == choice.exe));
                match found {
                    Some(w) => Ok(Some(window(w))),
                    None => Err(format!("Waiting for {} to open.", choice.title)),
                }
            }
            (CaptureMode::Auto, _) | (CaptureMode::Window, None) => match &self.game {
                Some(g) => Ok(Some(window(g))),
                None if self.manual_wanted => Ok(monitor(s.recording.monitor.as_deref())),
                None => Ok(None),
            },
        }
    }

    fn signature(s: &Settings) -> String {
        let r = &s.recording;
        let a = &s.audio;
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}|{:?}|{}|{:?}|{}|{}|{}|{}",
            r.resolution,
            r.fps,
            r.codec,
            r.encoder,
            r.auto_bitrate,
            r.bitrate_kbps,
            r.quality_vs_speed,
            r.method,
            r.preset,
            r.cursor,
            a.desktop,
            a.desktop_source,
            a.output_device,
            a.microphone,
            a.mic_device,
            a.tracks,
            a.bitrate_kbps,
            s.storage.buffer_storage,
            r.background_capture,
        )
    }

    fn reconcile(&mut self) {
        let s = self.me.settings.lock().clone();
        let desired = match self.desired() {
            Ok(d) => d,
            Err(message) => {
                if !self.is_recording() {
                    self.end_session();
                    self.set_state(CaptureState::Waiting, Some(message));
                    let mode = self.mode();
                    if (mode == CaptureMode::Window || mode == CaptureMode::Monitor)
                        && self.recheck.is_empty()
                    {
                        self.recheck.push(Instant::now() + Duration::from_secs(3));
                    }
                }
                return;
            }
        };
        let current = self.me.shared.lock().session.clone();
        match (desired, current) {
            (None, None) => {
                if self.retry_at.is_none() {
                    if s.recording.background_capture {
                        self.set_state(CaptureState::Waiting, None);
                    } else {
                        self.set_state(CaptureState::Off, None);
                    }
                }
            }
            (None, Some(_)) => {
                if !self.is_recording() {
                    self.end_session();
                    self.reconcile();
                }
            }
            (Some(d), current) => {
                if let Some(c) = &current {
                    let alive = c.recorder.is_running();
                    let same = c.desired.target == d.target && c.signature == Self::signature(&s);
                    if alive && same {
                        c.recorder.set_buffer_limits(
                            s.recording.replay_seconds,
                            s.storage.buffer_max_mb as usize * 1024 * 1024,
                        );
                        if c.desired.game != d.game && d.game.is_some() {
                            if let Some(x) = self.me.shared.lock().session.as_mut() {
                                x.desired.game = d.game.clone();
                                x.desired.pid = d.pid;
                            }
                            log::info!("now playing {} on {}", d.game.as_deref().unwrap_or(""), d.name);
                            self.me.publish();
                        }
                        if c.desired.automatic != d.automatic {
                            if let Some(x) = self.me.shared.lock().session.as_mut() {
                                x.desired.automatic = d.automatic;
                            }
                            self.me.publish();
                        }
                        c.recorder.set_grade(grade_for(&self.me.paths.luts(), &s, d.game.as_deref()));
                        return;
                    }
                    if alive && c.recorder.recording().is_some() {
                        return;
                    }
                    self.end_session();
                }
                if self.retry_at.is_some() {
                    return;
                }
                if self.unsupported_until_change.as_ref() == Some(&d) {
                    return;
                }
                self.begin_session(d, &s);
            }
        }
    }

    fn update_focus(&self) {
        let window = self.me.shared.lock().session.as_ref().and_then(|s| match s.desired.target {
            CaptureTarget::Window { hwnd } => Some(hwnd),
            CaptureTarget::Monitor { .. } => None,
        });
        hotkeys::set_in_game(window.is_some_and(targets::is_foreground));
    }

    fn begin_session(&mut self, d: Desired, s: &Settings) {
        self.set_state(CaptureState::Starting, None);
        let id = self.me.session_counter.fetch_add(1, Relaxed);
        let config = self.build_config(&d, s);
        sound::set_recorded(match &config.audio.desktop {
            Some(Source::Loopback(id)) => Some(id.clone().unwrap_or_default()),
            _ => None,
        });
        let tx = self.me.tx.clone();
        let sink = Arc::new(move |e: EngineEvent| {
            let _ = tx.send(Command::Engine(id, e));
        });
        match Recorder::start(config, sink) {
            Ok(recorder) => {
                recorder.set_mic_muted(self.me.mic_muted.load(Relaxed));
                recorder.set_app_gains(crate::appaudio::recording_gains(s));
                recorder.set_overlay(self.me.overlay.lock().clone());
                recorder.set_input(self.me.input.lock().clone());
                self.me.give_picture(&recorder, s);
                log::info!(
                    "capturing {} with {} at {}x{}@{}",
                    d.name,
                    recorder.info().encoder,
                    recorder.info().width,
                    recorder.info().height,
                    recorder.info().fps
                );
                {
                    let mut shared = self.me.shared.lock();
                    shared.replay = None;
                    shared.session = Some(Session {
                        id,
                        recorder: Arc::new(recorder),
                        screen: screen_of(&d.target),
                        desired: d,
                        signature: Self::signature(s),
                    });
                }
                self.retry_at = None;
                self.forget_replay_at = None;
                self.trim_at = Some(Instant::now() + TRIM_AFTER_START);
                self.set_state(CaptureState::Buffering, None);
                self.update_focus();
            }
            Err(e) => {
                log::error!("could not start capture: {e}");
                self.fail(d, e.to_string(), true);
            }
        }
    }

    fn fail(&mut self, d: Desired, message: String, retry: bool) {
        self.failures += 1;
        if retry && self.failures <= 6 {
            let secs = [1, 2, 4, 8, 15, 30][(self.failures as usize - 1).min(5)];
            self.retry_at = Some(Instant::now() + Duration::from_secs(secs));
        } else {
            self.unsupported_until_change = Some(d);
        }
        self.set_state(CaptureState::Error, Some(message.clone()));
        if self.failures == 1 {
            state::notify(&self.me.app, "error", "Capture failed", Some(message));
        }
    }

    fn build_config(&self, d: &Desired, s: &Settings) -> SessionConfig {
        let r = &s.recording;
        let max_height = (r.resolution > 0).then_some(r.resolution);
        let (sw, sh) = match &d.target {
            CaptureTarget::Window { hwnd } => targets::window_info(*hwnd)
                .map(|w| {
                    hindsight_engine::convert::window_base_size(
                        (w.width, w.height),
                        targets::window_monitor_size(*hwnd),
                    )
                })
                .unwrap_or((1920, 1080)),
            CaptureTarget::Monitor { device } => targets::find_monitor(device.as_deref())
                .map(|m| (m.width, m.height))
                .unwrap_or((1920, 1080)),
        };
        let (w, h) = hindsight_engine::convert::output_size(sw, sh, max_height);
        let desktop = s.audio.desktop.then(|| {
            if s.audio.desktop_source == "game" && d.pid != 0 {
                Source::Process(d.pid)
            } else {
                Source::Loopback(s.audio.output_device.clone())
            }
        });
        SessionConfig {
            video: VideoConfig {
                target: d.target.clone(),
                method: match r.method.as_str() {
                    "wgc" => CaptureMethod::GraphicsCapture,
                    "dda" => CaptureMethod::DesktopDuplication,
                    _ => CaptureMethod::Auto,
                },
                max_height,
                fps: r.fps.clamp(15, 240),
                codec: if r.codec == "hevc" {
                    VideoCodec::Hevc
                } else {
                    VideoCodec::H264
                },
                encoder: match r.encoder.as_str() {
                    "nvidia" => EncoderPreference::Nvidia,
                    "amd" => EncoderPreference::Amd,
                    "intel" => EncoderPreference::Intel,
                    "software" => EncoderPreference::Software,
                    _ => EncoderPreference::Auto,
                },
                bitrate_kbps: r.bitrate_for(w, h),
                quality_vs_speed: r.quality_vs_speed,
                gop_seconds: 1,
                min_qp: if r.auto_bitrate { video::economical_qp(r.quality_vs_speed) } else { 0 },
                cursor: r.cursor,
                gpu_priority: 7,
                grade: grade_for(&self.me.paths.luts(), s, d.game.as_deref()),
            },
            audio: AudioConfig {
                desktop,
                microphone: s.audio.microphone.then(|| microphone(s)),
                mic_muted: self.me.mic_muted.load(Relaxed),
                desktop_gain: s.audio.desktop_gain,
                mic_gain: s.audio.mic_gain,
                tracks: match s.audio.tracks.as_str() {
                    "mix" => AudioTracks::Mixed,
                    "two" => AudioTracks::Separate,
                    _ => AudioTracks::MixedAndSeparate,
                },
                bitrate_kbps: s.audio.bitrate_kbps,
            },
            buffer: r.background_capture.then(|| BufferConfig {
                seconds: r.replay_seconds,
                max_bytes: s.storage.buffer_max_mb as usize * 1024 * 1024,
                storage: self.buffer_storage(s),
            }),
        }
    }

    fn buffer_storage(&self, s: &Settings) -> BufferStorage {
        let dir = self.me.paths.buffer();
        let to_disk = match s.storage.buffer_storage.as_str() {
            "disk" => true,
            "memory" => false,
            _ => memory::is_scarce(),
        };
        if to_disk && storage::disk_space(&dir).0 > 4 << 30 {
            BufferStorage::Disk(dir)
        } else {
            BufferStorage::Memory
        }
    }

    fn end_session(&mut self) {
        let session = self.me.shared.lock().session.take();
        let Some(s) = session else { return };
        if s.recorder.recording().is_some() {
            self.finish_recording(&s);
        }
        s.recorder.stop();
        if let Some(r) = s.recorder.replay() {
            self.me.shared.lock().replay = Some((
                r,
                s.desired.game.clone(),
                Some(s.recorder.info().clone()),
                Instant::now(),
            ));
        }
        sound::set_recorded(None);
        hotkeys::set_in_game(false);
        self.trim_at = None;
        self.forget_replay_at = Some(Instant::now() + KEEP_REPLAY);
        log::info!("capture of {} ended", s.desired.name);
        self.me.publish();
    }

    fn start_recording(&mut self) -> Result<(), String> {
        if self.is_recording() {
            return Err("A recording is already in progress.".into());
        }
        self.manual_wanted = true;
        self.failures = 0;
        self.retry_at = None;
        self.unsupported_until_change = None;
        self.follow_foreground();
        self.reconcile();
        let session = self.me.shared.lock().session.clone();
        let Some(s) = session else {
            self.manual_wanted = false;
            let message = self.me.shared.lock().message.clone();
            self.reconcile();
            return Err(message.unwrap_or_else(|| "There is nothing to capture.".into()));
        };
        let settings = self.me.settings.lock().clone();
        let label = s.desired.game.clone().unwrap_or_else(|| "Desktop".into());
        let dir = self
            .me
            .paths
            .recordings(&settings)
            .join(paths::safe_name(&label));
        let file = paths::unique(&dir, &format!("{label} {}", paths::timestamp()), "mp4");
        if let Err(e) = s.recorder.start_recording(&file) {
            self.manual_wanted = false;
            self.reconcile();
            return Err(e.to_string());
        }
        match self.me.library.begin_recording(
            &file,
            s.desired.game.clone(),
            s.recorder.info(),
        ) {
            Ok(id) => self.me.shared.lock().recording_row = Some(id),
            Err(e) => log::error!("recording not listed: {e}"),
        }
        if settings.general.sound_on_clip {
            sound::started();
        }
        if settings.general.overlay_on_clip && settings.recording.preset != Preset::Performance {
            overlay::show("Recording started", &label);
        }
        Ok(())
    }

    fn stop_recording(&mut self) -> Result<(), String> {
        let session = self.me.shared.lock().session.clone();
        let s = session.ok_or("No recording is in progress.")?;
        if s.recorder.recording().is_none() {
            return Err("No recording is in progress.".into());
        }
        self.manual_wanted = false;
        self.finish_recording(&s);
        Ok(())
    }

    fn finish_recording(&mut self, s: &Session) {
        self.manual_wanted = false;
        let path = s.recorder.recording().map(|r| r.path);
        let row = self.me.shared.lock().recording_row.take();
        let settings = self.me.settings.lock().clone();
        match s.recorder.stop_recording() {
            Ok(written) => {
                if let Some(p) = path {
                    if let Err(e) =
                        self.me
                            .library
                            .finish_recording(row, &p, &written, s.recorder.info())
                    {
                        self.me
                            .feedback_error("The recording was saved but not listed", &e.to_string());
                    }
                }
                if settings.general.sound_on_clip {
                    sound::stopped();
                }
                if settings.general.overlay_on_clip {
                    let secs = written.duration_ms / 1000;
                    overlay::show(
                        "Recording saved",
                        &format!("{}:{:02}", secs / 60, secs % 60),
                    );
                }
            }
            Err(e) => {
                if let Some(id) = row {
                    self.me.library.discard_recording(id);
                }
                self.me
                    .feedback_error("The recording could not be saved", &e.to_string());
            }
        }
    }

    fn engine_event(&mut self, id: u64, event: EngineEvent) {
        let current = self.me.shared.lock().session.clone();
        let Some(s) = current.filter(|s| s.id == id) else {
            return;
        };
        match event {
            EngineEvent::TargetLost => {
                log::info!("{} closed", s.desired.name);
                let pid = self.game.take().map(|g| g.pid);
                self.game = pid.and_then(Self::same_game);
                self.end_session();
                self.follow_foreground();
                self.reconcile();
            }
            EngineEvent::Failed {
                message,
                recoverable,
            } => {
                if s.recorder.uptime_seconds() > 60.0 {
                    self.failures = 0;
                }
                self.end_session();
                self.fail(s.desired.clone(), message, recoverable);
                self.me.publish();
            }
            EngineEvent::RecordingFailed { message } => {
                self.finish_recording(&s);
                self.me.feedback_error("Recording stopped", &message);
                self.reconcile();
                self.me.publish();
            }
        }
    }

    fn display_event(&mut self, e: DisplayEvent) {
        log::info!("display: {e:?}");
        let now = Instant::now();
        match e {
            DisplayEvent::Changed => {
                self.display_check_at = Some(now + Duration::from_millis(1500));
            }
            DisplayEvent::DisplayOn => {
                self.refresh_at = Some((now + Duration::from_secs(1), "the display turned on"));
            }
            DisplayEvent::Unlocked => {
                self.refresh_at = Some((now + Duration::from_secs(1), "the PC was unlocked"));
            }
            DisplayEvent::Woke => {
                self.refresh_at = Some((now + Duration::from_secs(2), "the PC woke up"));
            }
            DisplayEvent::DisplayOff | DisplayEvent::Locked | DisplayEvent::Sleeping => {}
        }
    }

    fn display_changed(&mut self) {
        let Some(s) = self.me.shared.lock().session.clone() else {
            self.reconcile();
            return;
        };
        let screen = screen_of(&s.desired.target);
        let monitor = matches!(s.desired.target, CaptureTarget::Monitor { .. });
        if monitor && screen != s.screen && s.recorder.recording().is_none() {
            log::info!(
                "capture: {} changed from {:?} to {:?}, starting over",
                s.desired.name,
                s.screen,
                screen
            );
            self.end_session();
            self.reconcile();
            return;
        }
        s.recorder.refresh_capture("the display configuration changed");
    }

    fn refresh_capture(&mut self, reason: &str) {
        match self.me.recorder() {
            Some(r) => r.refresh_capture(reason),
            None => self.reconcile(),
        }
    }

    fn simulate(&mut self, kind: &str) -> Result<(), String> {
        let fault = match kind {
            "freeze" => Fault::Freeze,
            "black" => Fault::Black,
            "lost" => Fault::Lost,
            "device" => Fault::DeviceLost,
            "display" => {
                log::info!("display: change simulated");
                self.display_event(DisplayEvent::Changed);
                return Ok(());
            }
            _ => return Err(format!("Unknown fault: {kind}")),
        };
        let r = self
            .me
            .recorder()
            .ok_or("Nothing is being captured right now. Start a game or a recording first.")?;
        r.simulate(fault);
        Ok(())
    }

    fn set_state(&self, st: CaptureState, message: Option<String>) {
        let changed = {
            let mut shared = self.me.shared.lock();
            let changed = shared.state != Some(st) || shared.message != message;
            shared.state = Some(st);
            shared.message = message;
            changed
        };
        if changed {
            self.me.publish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_programs_have_to_stay_before_they_count() {
        let t = Instant::now();
        let s = Duration::from_secs;
        assert_eq!(settle(None, 1, false, false, t), (t, t + SETTLE));
        assert_eq!(settle(Some((1, t)), 1, false, false, t + s(3)), (t, t + SETTLE));
        assert_eq!(settle(Some((1, t)), 2, false, false, t + s(3)).0, t + s(3));
        let (_, adopt_at) = settle(Some((1, t)), 1, false, true, t + s(10));
        assert!(adopt_at > t + s(15));
    }

    fn win(hwnd: isize, pid: u32, exe: &str, certain: bool) -> WindowInfo {
        let game = !exe.eq_ignore_ascii_case("discord.exe");
        WindowInfo {
            hwnd,
            title: exe.into(),
            app: exe.trim_end_matches(".exe").into(),
            exe: exe.into(),
            pid,
            width: 2560,
            height: 1440,
            fullscreen: game,
            minimized: false,
            is_game: game,
            certain,
        }
    }

    #[test]
    fn a_known_game_is_followed_as_soon_as_it_is_in_front() {
        let t = Instant::now();
        let roblox = win(10, 100, "RobloxPlayerBeta.exe", true);
        assert_eq!(follow(None, &roblox, None, t), Follow::Adopt);
    }

    #[test]
    fn a_quick_look_at_discord_keeps_the_game() {
        let t = Instant::now();
        let roblox = win(10, 100, "RobloxPlayerBeta.exe", true);
        let discord = win(20, 200, "Discord.exe", false);
        assert_eq!(follow(Some(&roblox), &discord, None, t), Follow::Keep);
        assert_eq!(follow(Some(&roblox), &roblox, None, t), Follow::Keep);
    }

    #[test]
    fn another_game_takes_over_only_when_it_stays_in_front() {
        let t = Instant::now();
        let s = Duration::from_secs;
        let roblox = win(10, 100, "RobloxPlayerBeta.exe", true);
        let fortnite = win(30, 300, "FortniteClient-Win64-Shipping.exe", true);
        let Follow::Wait { since, at } = follow(Some(&roblox), &fortnite, None, t) else {
            panic!("switched at once");
        };
        assert_eq!((since, at), (t, t + SWITCH));
        assert_eq!(follow(Some(&roblox), &fortnite, Some((30, since)), t + s(1)), Follow::Wait { since, at });
        assert_eq!(follow(Some(&roblox), &fortnite, Some((30, since)), at), Follow::Adopt);
        // Back in the first game before the wait is over: nothing changes.
        assert_eq!(follow(Some(&roblox), &roblox, Some((30, since)), t + s(2)), Follow::Keep);
    }

    #[test]
    fn a_new_window_of_the_same_game_is_followed_at_once() {
        let t = Instant::now();
        let old = win(10, 100, "RobloxPlayerBeta.exe", true);
        let new = win(11, 100, "RobloxPlayerBeta.exe", true);
        assert_eq!(follow(Some(&old), &new, None, t), Follow::Adopt);
    }

    #[test]
    fn window_mode_with_nothing_pinned_follows_the_game() {
        let mut s = Settings::default();
        assert!(follows_game(&s));
        s.recording.mode = CaptureMode::Window;
        assert!(follows_game(&s));
        s.recording.window = Some(hindsight_store::settings::WindowChoice {
            exe: "RobloxPlayerBeta.exe".into(),
            title: "Roblox".into(),
        });
        assert!(!follows_game(&s));
        s.recording.mode = CaptureMode::Monitor;
        assert!(!follows_game(&s));
    }
}
