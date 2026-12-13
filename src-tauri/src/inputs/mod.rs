//! The input overlay: the keys and mouse the user chose, burned into clips and recordings.
//!
//! - Only the chosen keys are read, with `GetAsyncKeyState`, a few hundred times a second, and
//!   only while a capture runs with the overlay on or the Settings preview is open.
//! - Mouse movement and the wheel come from Raw Input on a hidden window of our own (see `raw`).
//! - Nothing is hooked or injected, and nothing pressed is logged or stored.
//! - The picture is drawn here and handed to the capture, which lays it over every frame on the
//!   GPU before encoding, so it shows for window and display capture alike and never on screen.

mod keys;
mod paint;
mod raw;

use crate::state::AppState;
use hindsight_engine::grade::{Overlay, OverlayImage};
use hindsight_store::settings::InputOverlay;
use hindsight_store::Settings;
use paint::{Layout, Lit, Renderer, Theme};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

static CONFIG: Mutex<Option<InputOverlay>> = Mutex::new(None);
static THEME: Mutex<Option<Theme>> = Mutex::new(None);
static WATCH_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// Bumped whenever the settings or the theme change, so the overlay is drawn again.
static CHANGES: AtomicU64 = AtomicU64::new(1);
static VERSION: AtomicU64 = AtomicU64::new(1);

/// How often the chosen keys are read while the overlay is live.
const POLL: Duration = Duration::from_millis(4);
/// How often the thread looks again when nothing needs it.
const IDLE: Duration = Duration::from_millis(150);
/// How long a key or button takes to fill when pressed, and to fade out after it is let go.
const PRESS: f32 = 0.04;
const FADE: f32 = 0.11;
const WHEEL_FADE: f32 = 0.2;
/// How long a point of the mouse trail lasts, and the most points kept.
const TRAIL_LIFE: f32 = 0.4;
const TRAIL_POINTS: usize = 64;
/// How quickly the trail's head drifts back to the middle of the pad.
const RECENTER: f32 = 0.6;
/// Mouse counts that move the trail's head half the pad's height, per DPI.
const REACH: f32 = 0.45;
/// The preview stays live this long after the Settings tab last asked for it.
const WATCH_FOR: Duration = Duration::from_secs(10);
const PREVIEW_FPS: f32 = 30.0;
const VK_LBUTTON: u16 = 0x01;
const VK_RBUTTON: u16 = 0x02;
const VK_MBUTTON: u16 = 0x04;
const MAX_KEYS: usize = 32;
/// Clicks per second count the presses in this many seconds before now.
const CPS_WINDOW: f64 = 1.0;

/// Keeps the user's choices within sensible bounds and drops keys the overlay cannot read.
pub fn sanitized(mut o: InputOverlay) -> InputOverlay {
    o.keys.retain(|k| keys::virtual_key(&k.code).is_some());
    o.keys.truncate(MAX_KEYS);
    for k in &mut o.keys {
        k.x = if k.x.is_finite() { k.x.clamp(0.0, 24.0) } else { 0.0 };
        k.y = if k.y.is_finite() { k.y.clamp(0.0, 12.0) } else { 0.0 };
        k.w = if k.w.is_finite() { k.w.clamp(0.5, 8.0) } else { 1.0 };
    }
    o.size = o.size.clamp(50, 200);
    o.dpi = o.dpi.clamp(100, 32000);
    o.opacity = o.opacity.clamp(20, 100);
    o.x = if o.x.is_finite() { o.x.clamp(0.0, 1.0) } else { 0.03 };
    o.y = if o.y.is_finite() { o.y.clamp(0.0, 1.0) } else { 0.9 };
    o.key_color = colour(&o.key_color);
    o.trail_color = colour(&o.trail_color);
    o
}

/// A colour as "#rrggbb" in lower case, or empty for the theme's own.
fn colour(s: &str) -> String {
    hex(s).map(|_| s.trim().to_ascii_lowercase()).unwrap_or_default()
}

/// The theme with the user's own colours for lit keys and the trail, if they chose any. Text on a
/// lit key turns dark or light to read on the chosen colour.
fn styled(mut t: Theme, o: &InputOverlay) -> Theme {
    if let Some(c) = hex(&o.key_color) {
        t.accent = c;
        t.accent_ink = paint::ink_on(c);
    }
    if let Some(c) = hex(&o.trail_color) {
        t.trail = c;
    }
    t
}

pub fn apply(settings: &Settings) {
    let next = sanitized(settings.input_overlay.clone());
    let mut cfg = CONFIG.lock();
    if cfg.as_ref() != Some(&next) {
        *cfg = Some(next);
        CHANGES.fetch_add(1, Relaxed);
    }
}

/// The theme colours sent by the app window, as `#rrggbb`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeColors {
    pub surface: String,
    pub ink: String,
    pub accent: String,
    pub accent_ink: String,
    pub light: bool,
}

fn hex(s: &str) -> Option<[f32; 3]> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(rgb(v))
}

fn rgb(v: u32) -> [f32; 3] {
    [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0]
}

pub fn set_theme(colors: &ThemeColors) {
    let fallback = theme();
    let accent = hex(&colors.accent).unwrap_or(fallback.accent);
    let ink = hex(&colors.ink).unwrap_or(fallback.ink);
    let next = Theme {
        surface: hex(&colors.surface).unwrap_or(fallback.surface),
        ink,
        trail: ink,
        accent,
        accent_ink: hex(&colors.accent_ink).unwrap_or_else(|| paint::ink_on(accent)),
        idle_alpha: if colors.light { 0.88 } else { 0.8 },
    };
    let mut t = THEME.lock();
    if t.as_ref() != Some(&next) {
        *t = Some(next);
        CHANGES.fetch_add(1, Relaxed);
    }
}

fn theme() -> Theme {
    THEME.lock().unwrap_or_else(|| Theme::dark(rgb(crate::overlay::accent_rgb())))
}

/// Keeps the Settings preview live for a while, or stops it.
pub fn watch(on: bool) {
    *WATCH_UNTIL.lock() = on.then(|| Instant::now() + WATCH_FOR);
    CHANGES.fetch_add(1, Relaxed);
}

fn watching(now: Instant) -> bool {
    WATCH_UNTIL.lock().is_some_and(|t| t > now)
}

/// What the Settings preview lights up, sent a few dozen times a second while it is open and
/// something changes. Levels go from 0 (at rest) to 1 (held).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveState {
    pub keys: Vec<f32>,
    pub left: f32,
    pub right: f32,
    pub wheel: f32,
    /// Oldest to newest: x, y and how fresh, as in `paint::Lit::trail`.
    pub trail: Vec<[f32; 3]>,
    pub distance: Option<String>,
    /// Clicks in the last second, left and right.
    pub cps: Option<[u32; 2]>,
}

impl LiveState {
    fn of(lit: &Lit) -> Self {
        let r = |v: f32| (v * 100.0).round() / 100.0;
        let fine = |v: f32| (v * 1000.0).round() / 1000.0;
        Self {
            keys: lit.keys.iter().map(|v| r(*v)).collect(),
            left: r(lit.left),
            right: r(lit.right),
            wheel: r(lit.wheel),
            trail: lit.trail.iter().map(|p| [fine(p.0), fine(p.1), r(p.2)]).collect(),
            distance: lit.distance.clone(),
            cps: lit.cps,
        }
    }
}

/// The distance readout, from metres: "6.21 m", then "1.24 km".
pub fn distance_text(metres: f64) -> String {
    if metres < 1000.0 {
        format!("{metres:.2} m")
    } else {
        format!("{:.2} km", metres / 1000.0)
    }
}

/// Premultiplied BGRA to straight RGBA, for a PNG.
#[cfg(test)]
fn straight(bgra: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(bgra.len());
    for px in bgra.chunks_exact(4) {
        let a = px[3] as u32;
        let un = |v: u8| ((v as u32 * 255 + a / 2).checked_div(a).unwrap_or(0)).min(255) as u8;
        rgba.extend_from_slice(&[un(px[2]), un(px[1]), un(px[0]), px[3]]);
    }
    rgba
}

fn factor(o: &InputOverlay) -> f32 {
    o.size as f32 / 100.0
}

/// Where the overlay goes in a clip: a corner, kept clear of the edge, or the user's own spot.
pub fn placement(o: &InputOverlay, image: Arc<OverlayImage>, capture_height: u32) -> Overlay {
    let height = image.height as f32 / capture_height.max(1) as f32;
    let alpha = o.opacity as f32 / 100.0;
    let (x, ax, y, ay) = match o.position.as_str() {
        "custom" => (o.x, o.x, o.y, o.y),
        "top-left" => (0.018, 0.0, 0.03, 0.0),
        "top-right" => (0.982, 1.0, 0.03, 0.0),
        "bottom-right" => (0.982, 1.0, 0.97, 1.0),
        _ => (0.018, 0.0, 0.97, 1.0),
    };
    Overlay { image, x, y, anchor: (ax, ay), height, alpha, by_width: false, margin: 0.0 }
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("input-overlay".into()).spawn(move || run(app));
    if let Err(e) = spawned {
        log::error!("input overlay thread: {e}");
    }
}

fn down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

/// What the overlay shows right now, eased so a quick tap still shows for a frame or two.
#[derive(Default)]
struct Live {
    lit: Lit,
    /// Held at any point since the last picture, so a tap between two frames is not lost.
    caught: Vec<bool>,
    caught_buttons: [bool; 3],
    /// The trail's head, and its points with their age in seconds.
    head: (f32, f32),
    points: Vec<(f32, f32, f32)>,
    /// The pad's width over its height, so the trail keeps the mouse's shape.
    aspect: f32,
    /// Mouse counts moved this session, for the distance.
    counts: f64,
    /// Seconds since this started, for the clicks per second.
    clock: f64,
    /// Whether the left and right button were down at the last look, so only a new press counts.
    held: [bool; 2],
    /// Presses seen since the last step, and when the recent ones happened.
    pressed: [u32; 2],
    clicks: [std::collections::VecDeque<f64>; 2],
}

impl Live {
    /// Starts over for new settings, but keeps the distance of this session.
    fn reset(&mut self, keys: usize, aspect: f32) {
        let (counts, held) = (self.counts, self.held);
        *self = Live {
            lit: Lit { keys: vec![0.0; keys], ..Default::default() },
            caught: vec![false; keys],
            aspect,
            counts,
            held,
            ..Default::default()
        };
    }

    /// The state of a mouse button at this look. A press is counted once, when it goes down.
    fn button(&mut self, i: usize, down: bool) {
        if down {
            self.caught_buttons[i] = true;
        }
        if let Some(held) = self.held.get_mut(i) {
            if down && !*held {
                self.pressed[i] += 1;
            }
            *held = down;
        }
    }

    fn poll(&mut self, vks: &[u16], o: &InputOverlay) {
        for (i, vk) in vks.iter().enumerate() {
            if down(*vk) {
                self.caught[i] = true;
            }
        }
        if o.mouse {
            for (i, vk) in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().enumerate() {
                self.button(i, down(vk));
            }
        }
    }

    /// Moves the picture on by `dt` seconds. Returns whether anything visible changed.
    fn step(&mut self, dt: f32, o: &InputOverlay, moved: (i32, i32, i32)) -> bool {
        let before = self.lit.clone();
        // A press fills quickly but smoothly, and even the shortest tap shows half lit.
        let ease = |level: &mut f32, held: bool, fade: f32| {
            *level = if held { (*level + dt / PRESS).clamp(0.5, 1.0) } else { (*level - dt / fade).max(0.0) };
        };
        for (level, held) in self.lit.keys.iter_mut().zip(self.caught.iter()) {
            ease(level, *held, FADE);
        }
        let [l, r, m] = self.caught_buttons;
        ease(&mut self.lit.left, l, FADE);
        ease(&mut self.lit.right, r, FADE);
        ease(&mut self.lit.wheel, m || moved.2 != 0, WHEEL_FADE);
        let (dx, dy) = (moved.0 as f32, moved.1 as f32);
        if o.movement {
            self.counts += (dx as f64).hypot(dy as f64);
        }
        if o.movement && o.trail {
            for p in &mut self.points {
                p.2 += dt;
            }
            self.points.retain(|p| p.2 < TRAIL_LIFE);
            let aspect = if self.aspect > 0.0 { self.aspect } else { 1.0 };
            if dx != 0.0 || dy != 0.0 {
                if self.points.is_empty() {
                    self.points.push((self.head.0, self.head.1, 0.0));
                }
                let reach = o.dpi.max(100) as f32 * REACH;
                self.head = ((self.head.0 + dx / reach).clamp(-aspect, aspect), (self.head.1 + dy / reach).clamp(-1.0, 1.0));
                self.points.push((self.head.0, self.head.1, 0.0));
                if self.points.len() > TRAIL_POINTS {
                    self.points.drain(..self.points.len() - TRAIL_POINTS);
                }
            }
            let pull = (-dt / RECENTER).exp();
            self.head = (self.head.0 * pull, self.head.1 * pull);
            self.lit.trail = self.points.iter().map(|p| (p.0, p.1, 1.0 - p.2 / TRAIL_LIFE)).collect();
        } else {
            self.points.clear();
            self.lit.trail.clear();
        }
        self.lit.distance =
            (o.movement && o.distance).then(|| distance_text(self.counts / o.dpi.max(100) as f64 * 0.0254));
        // Clicks per second: the presses in the last second. Only a new number draws again.
        self.clock += dt as f64;
        for (clicks, pressed) in self.clicks.iter_mut().zip(self.pressed.iter_mut()) {
            clicks.extend(std::iter::repeat_n(self.clock, *pressed as usize));
            *pressed = 0;
            while clicks.front().is_some_and(|t| *t <= self.clock - CPS_WINDOW) {
                clicks.pop_front();
            }
        }
        self.lit.cps = (o.mouse && o.cps).then(|| [self.clicks[0].len() as u32, self.clicks[1].len() as u32]);
        self.caught.iter_mut().for_each(|c| *c = false);
        self.caught_buttons = [false; 3];
        self.lit != before
    }
}

fn run(app: AppHandle) {
    let mut renderer: Option<Renderer> = None;
    let mut live = Live::default();
    let mut seen = 0u64;
    let mut clip_set = false;
    let mut pace: Option<(u32, u32)> = None;
    let mut pace_at = Instant::now() - Duration::from_secs(1);
    let mut raw_at = Instant::now() - Duration::from_secs(1);
    let mut last_step = Instant::now();
    let mut last_clip = Instant::now() - Duration::from_secs(1);
    let mut last_preview = Instant::now() - Duration::from_secs(1);
    let mut dirty_clip = true;
    let mut dirty_preview = true;
    let mut was_watching = false;
    let mut in_session = false;
    loop {
        let now = Instant::now();
        let Some(o) = CONFIG.lock().clone() else {
            std::thread::sleep(IDLE);
            continue;
        };
        let changes = CHANGES.load(Relaxed);
        if changes != seen {
            seen = changes;
            live.reset(o.keys.len(), Layout::new(&o.keys, o.mouse, o.movement).aspect());
            dirty_clip = true;
            dirty_preview = true;
        }
        if now >= pace_at {
            pace = if o.enabled { app.try_state::<AppState>().and_then(|s| s.controller.session_pace()) } else { None };
            pace_at = now + Duration::from_millis(250);
            // The distance counts from the start of each capture session.
            let session = pace.is_some();
            if session && !in_session {
                live.counts = 0.0;
                dirty_clip = true;
                dirty_preview = true;
            }
            in_session = session;
        }
        let empty = o.keys.is_empty() && !o.mouse && !o.movement;
        let clip = o.enabled && pace.is_some() && !empty;
        let watch = watching(now);
        if !clip && clip_set {
            set_clip(&app, None);
            clip_set = false;
        }
        if watch && !was_watching {
            dirty_preview = true;
        }
        was_watching = watch;
        if !clip && !watch {
            raw::want(false);
            renderer = None;
            std::thread::sleep(IDLE);
            last_step = Instant::now();
            continue;
        }
        if now >= raw_at {
            raw::want(o.mouse || o.movement);
            raw_at = now + Duration::from_secs(1);
        }
        let vks: Vec<u16> = o.keys.iter().filter_map(|k| keys::virtual_key(&k.code)).collect();
        live.poll(&vks, &o);
        let (fps, height) = pace.unwrap_or((60, 1080));
        let clip_every = Duration::from_secs_f32(1.0 / fps.clamp(24, 240) as f32);
        let preview_every = Duration::from_secs_f32(1.0 / PREVIEW_FPS);
        let step_every = if clip { clip_every.min(preview_every) } else { preview_every };
        if now - last_step >= step_every {
            let dt = (now - last_step).as_secs_f32().min(0.1);
            last_step = now;
            let moved = if o.mouse || o.movement { raw::take() } else { (0, 0, 0) };
            if live.step(dt, &o, moved) {
                dirty_clip = true;
                dirty_preview = true;
            }
        }
        if clip && renderer.is_none() {
            renderer = Renderer::new();
        }
        if let (true, true, Some(r)) = (clip, dirty_clip && now - last_clip >= clip_every, renderer.as_mut()) {
            last_clip = now;
            dirty_clip = false;
            let layout = Layout::new(&o.keys, o.mouse, o.movement);
            let labels: Vec<String> = o.keys.iter().map(|k| keys::label(&k.code)).collect();
            let scale = height as f32 / 1080.0 * factor(&o);
            if let Some(p) = r.render(&layout, &labels, &live.lit, &styled(theme(), &o), scale) {
                let image = Arc::new(OverlayImage {
                    pixels: p.data,
                    width: p.width,
                    height: p.height,
                    version: VERSION.fetch_add(1, Relaxed),
                    mips: false,
                });
                set_clip(&app, Some(placement(&o, image, height)));
                clip_set = true;
            }
        }
        if watch && dirty_preview && now - last_preview >= preview_every {
            last_preview = now;
            dirty_preview = false;
            let _ = app.emit("input-overlay-live", LiveState::of(&live.lit));
        }
        std::thread::sleep(POLL);
    }
}

fn set_clip(app: &AppHandle, overlay: Option<Overlay>) {
    if let Some(state) = app.try_state::<AppState>() {
        state.controller.set_input_overlay(overlay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hindsight_store::settings::InputKey;

    fn image(w: u32, h: u32) -> Arc<OverlayImage> {
        Arc::new(OverlayImage { pixels: vec![0; (w * h * 4) as usize], width: w, height: h, version: 1, mips: false })
    }

    #[test]
    fn corners_keep_clear_of_the_edges() {
        let mut o = InputOverlay::default();
        let p = placement(&o, image(200, 90), 1080);
        assert_eq!((p.x, p.y, p.anchor), (0.018, 0.97, (0.0, 1.0)));
        assert!((p.height - 90.0 / 1080.0).abs() < 1e-6);
        assert!((p.alpha - 0.9).abs() < 1e-6);
        o.position = "top-right".into();
        let p = placement(&o, image(200, 90), 1440);
        assert_eq!((p.x, p.y, p.anchor), (0.982, 0.03, (1.0, 0.0)));
        o.position = "custom".into();
        (o.x, o.y) = (0.4, 0.25);
        let p = placement(&o, image(200, 90), 1080);
        assert_eq!((p.x, p.y, p.anchor), (0.4, 0.25, (0.4, 0.25)));
    }

    #[test]
    fn only_keys_the_overlay_knows_are_kept() {
        let mut o = InputOverlay { keys: obby()[..4].to_vec(), ..Default::default() };
        o.keys.push(InputKey::new("MetaLeft", 0.0, 2.0, 1.0));
        o.keys.push(InputKey::new("Unidentified", 1.0, 2.0, 1.0));
        o.keys.push(InputKey::new("Space", f32::NAN, 2.0, 99.0));
        o.size = 900;
        o.opacity = 0;
        let s = sanitized(o);
        let codes: Vec<&str> = s.keys.iter().map(|k| k.code.as_str()).collect();
        assert_eq!(codes, ["KeyW", "KeyA", "KeyS", "KeyD", "Space"]);
        assert_eq!((s.keys[4].x, s.keys[4].w), (0.0, 8.0));
        assert_eq!((s.size, s.opacity), (200, 20));
        assert_eq!(sanitized(InputOverlay { dpi: 5, ..Default::default() }).dpi, 100);
        let many = InputOverlay { keys: (0..60).map(|i| InputKey::new("KeyQ", i as f32 % 10.0, 0.0, 1.0)).collect(), ..Default::default() };
        assert_eq!(sanitized(many).keys.len(), MAX_KEYS);
    }

    #[test]
    fn a_press_fills_quickly_and_a_tap_still_shows_then_fades() {
        let o = InputOverlay { movement: false, ..Default::default() };
        let mut live = Live::default();
        live.reset(o.keys.len(), 1.0);
        live.caught[0] = true;
        assert!(live.step(0.004, &o, (0, 0, 0)));
        assert_eq!(live.lit.keys[0], 0.5);
        live.caught[0] = true;
        live.step(0.016, &o, (0, 0, 0));
        live.caught[0] = true;
        live.step(0.016, &o, (0, 0, 0));
        assert_eq!(live.lit.keys[0], 1.0);
        assert!(live.step(0.05, &o, (0, 0, 0)));
        assert!(live.lit.keys[0] > 0.0 && live.lit.keys[0] < 1.0);
        live.step(0.1, &o, (0, 0, 0));
        assert_eq!(live.lit.keys[0], 0.0);
        assert!(!live.step(0.016, &o, (0, 0, 0)));
    }

    #[test]
    fn the_wheel_lights_and_the_trail_follows_the_mouse_then_fades() {
        let o = InputOverlay::default();
        let mut live = Live::default();
        live.reset(o.keys.len(), 2.0);
        live.step(0.016, &o, (0, 0, 1));
        assert!(live.lit.wheel >= 0.5);
        assert!(live.lit.trail.is_empty());
        for _ in 0..10 {
            live.step(0.016, &o, (40, -10, 0));
        }
        let trail = &live.lit.trail;
        assert!(trail.len() >= 10, "{trail:?}");
        let (first, last) = (trail[0], trail[trail.len() - 1]);
        assert!(last.0 > first.0 && last.1 < first.1, "{trail:?}");
        assert!(last.2 > first.2 && last.2 <= 1.0);
        // It keeps drawing while it fades, and stops once it is gone.
        let mut frames = 0;
        while live.step(0.016, &o, (0, 0, 0)) {
            frames += 1;
            assert!(frames < 60);
        }
        assert!(live.lit.trail.is_empty());
        assert!(frames >= (TRAIL_LIFE / 0.016) as i32 - 2, "{frames}");
    }

    #[test]
    fn the_distance_follows_the_dpi_and_survives_new_settings() {
        let mut o = InputOverlay { dpi: 800, trail: false, ..Default::default() };
        let mut live = Live::default();
        live.reset(o.keys.len(), 2.0);
        // 800 counts at 800 DPI is one inch.
        live.step(0.016, &o, (480, 640, 0));
        assert_eq!(live.lit.distance.as_deref(), Some("0.03 m"));
        assert!(live.lit.trail.is_empty());
        for _ in 0..99 {
            live.step(0.016, &o, (800, 0, 0));
        }
        assert_eq!(live.lit.distance.as_deref(), Some("2.54 m"));
        live.reset(o.keys.len(), 2.0);
        o.dpi = 1600;
        live.step(0.016, &o, (0, 0, 0));
        assert_eq!(live.lit.distance.as_deref(), Some("1.27 m"));
        o.distance = false;
        live.step(0.016, &o, (0, 0, 0));
        assert_eq!(live.lit.distance, None);
        assert_eq!(distance_text(1234.5), "1.23 km");
    }

    #[test]
    fn theme_colours_are_read_from_hex() {
        assert_eq!(hex("#ff0000"), Some([1.0, 0.0, 0.0]));
        assert_eq!(hex("  #000000 "), Some([0.0, 0.0, 0.0]));
        assert_eq!(hex("red"), None);
        assert_eq!(hex("#fff"), None);
        assert_eq!(hex("#+12345"), None);
    }

    #[test]
    fn clicks_per_second_count_new_presses_in_the_last_second() {
        let o = InputOverlay { movement: false, ..Default::default() };
        let mut live = Live::default();
        live.reset(o.keys.len(), 1.0);
        live.step(0.016, &o, (0, 0, 0));
        assert_eq!(live.lit.cps, Some([0, 0]));
        // Eight quick left clicks and one right click in about half a second.
        for _ in 0..8 {
            live.button(0, true);
            live.button(0, true);
            live.step(0.03, &o, (0, 0, 0));
            live.button(0, false);
            live.step(0.03, &o, (0, 0, 0));
        }
        live.button(1, true);
        live.step(0.016, &o, (0, 0, 0));
        assert_eq!(live.lit.cps, Some([8, 1]));
        // Holding a button is one click, not one a look.
        for _ in 0..10 {
            live.button(1, true);
        }
        live.step(0.016, &o, (0, 0, 0));
        assert_eq!(live.lit.cps, Some([8, 1]));
        // Settings changing does not count a held button again.
        live.reset(o.keys.len(), 1.0);
        live.button(1, true);
        live.step(0.016, &o, (0, 0, 0));
        assert_eq!(live.lit.cps, Some([0, 0]));
        // A second later they have all dropped out, and nothing changes after that.
        live.button(1, false);
        let mut steps = 0;
        while live.lit.cps != Some([0, 0]) || steps == 0 {
            live.step(0.1, &o, (0, 0, 0));
            steps += 1;
        }
        assert!(!live.step(0.1, &o, (0, 0, 0)));
        live.step(0.016, &InputOverlay { cps: false, ..o.clone() }, (0, 0, 0));
        assert_eq!(live.lit.cps, None);
        live.step(0.016, &InputOverlay { mouse: false, ..o }, (0, 0, 0));
        assert_eq!(live.lit.cps, None);
    }

    #[test]
    fn chosen_colours_light_the_keys_and_the_trail() {
        let o = sanitized(InputOverlay { key_color: " #FFD23F ".into(), trail_color: "teal".into(), ..Default::default() });
        assert_eq!((o.key_color.as_str(), o.trail_color.as_str()), ("#ffd23f", ""));
        let base = Theme::dark([0.3, 0.45, 1.0]);
        let t = styled(base, &o);
        assert_eq!(t.accent, hex("#ffd23f").unwrap());
        // Yellow is bright, so the label on a lit key turns dark.
        assert_eq!(t.accent_ink, [0.07, 0.07, 0.09]);
        assert_eq!(t.trail, base.ink);
        let t = styled(base, &InputOverlay { key_color: "#7a1fd6".into(), trail_color: "#2ec5ff".into(), ..Default::default() });
        assert_eq!(t.accent_ink, [1.0, 1.0, 1.0]);
        assert_eq!(t.trail, hex("#2ec5ff").unwrap());
        // With nothing chosen, the theme stays as it is.
        assert_eq!(styled(base, &InputOverlay::default()), base);
    }

    /// Writes the overlay as clips draw it, as PNG files, when HS_INPUT_DUMP names a folder.
    #[test]
    fn dump_pictures_when_asked() {
        let Ok(dir) = std::env::var("HS_INPUT_DUMP") else { return };
        let dir = std::path::PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        let themes = [
            ("dark", ThemeColors { surface: "#232428".into(), ink: "#ededf0".into(), accent: "#4c7dff".into(), accent_ink: "#ffffff".into(), light: false }),
            ("light", ThemeColors { surface: "#ffffff".into(), ink: "#18181b".into(), accent: "#4c7dff".into(), accent_ink: "#ffffff".into(), light: true }),
        ];
        for (name, colors) in themes {
            set_theme(&colors);
            for (preset, keys) in [("full", InputKey::full()), ("obby", obby())] {
                let o = InputOverlay { keys, ..Default::default() };
                let mut r = Renderer::new().unwrap();
                let layout = Layout::new(&o.keys, o.mouse, o.movement);
                let mut lit = Lit { keys: vec![0.0; o.keys.len()], left: 1.0, distance: Some("6.21 m".into()), cps: Some([9, 2]), ..Default::default() };
                for code in ["KeyW", "KeyD", "ShiftLeft", "Space"] {
                    if let Some(i) = o.keys.iter().position(|k| k.code == code) {
                        lit.keys[i] = 1.0;
                    }
                }
                lit.trail = sample_trail(layout.aspect());
                let labels: Vec<String> = o.keys.iter().map(|k| keys::label(&k.code)).collect();
                for scale in [1.0f32, 2.0] {
                    let p = r.render(&layout, &labels, &lit, &theme(), scale).unwrap();
                    let png = crate::imaging::png(&straight(&p.data), p.width, p.height);
                    std::fs::write(dir.join(format!("overlay-{preset}-{name}@{scale}x.png")), png).unwrap();
                }
            }
        }
    }

    /// Writes a few seconds of the overlay as clips get it, one PNG per 60 fps frame, when
    /// HS_INPUT_SEQ names a folder. The presses and mouse movement are scripted, and go through
    /// the same easing, trail and distance as real input.
    #[test]
    fn dump_a_sequence_when_asked() {
        let Ok(dir) = std::env::var("HS_INPUT_SEQ") else { return };
        let dir = std::path::PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        set_theme(&ThemeColors { surface: "#232428".into(), ink: "#ededf0".into(), accent: "#4c7dff".into(), accent_ink: "#ffffff".into(), light: false });
        let o = sanitized(InputOverlay {
            key_color: std::env::var("HS_INPUT_KEY_COLOR").unwrap_or_default(),
            trail_color: std::env::var("HS_INPUT_TRAIL_COLOR").unwrap_or_default(),
            ..Default::default()
        });
        let layout = Layout::new(&o.keys, o.mouse, o.movement);
        let labels: Vec<String> = o.keys.iter().map(|k| keys::label(&k.code)).collect();
        let at = |code: &str| o.keys.iter().position(|k| k.code == code).unwrap();
        // (key, from, to) in seconds.
        let presses = [
            ("KeyW", 0.25, 1.7),
            ("ShiftLeft", 0.5, 1.2),
            ("Space", 0.85, 0.95),
            ("KeyD", 1.2, 2.0),
            ("Space", 2.2, 2.3),
            ("KeyA", 2.4, 3.0),
            ("KeyW", 2.5, 3.4),
            ("Digit1", 3.2, 3.28),
            ("KeyE", 3.55, 3.65),
        ];
        let mut clicks = vec![(0, 1.0, 1.08), (1, 3.0, 3.35), (1, 3.5, 3.6), (2, 1.6, 1.65)];
        // A burst of quick left clicks, about nine a second, then a few right ones.
        clicks.extend((0..10).map(|i| (0, 1.8 + i as f32 * 0.11, 1.84 + i as f32 * 0.11)));
        clicks.extend((0..4).map(|i| (1, 2.2 + i as f32 * 0.16, 2.26 + i as f32 * 0.16)));
        let fps = 60.0;
        let mut live = Live::default();
        live.reset(o.keys.len(), layout.aspect());
        live.counts = 6.0 / 0.0254 * o.dpi as f64;
        let mut r = Renderer::new().unwrap();
        for frame in 0..(4.0 * fps) as usize {
            let t = frame as f32 / fps;
            for (code, from, to) in presses {
                if (from..to).contains(&t) {
                    live.caught[at(code)] = true;
                }
            }
            for button in 0..3 {
                let down = clicks.iter().any(|(b, from, to)| *b == button && (*from..*to).contains(&t));
                live.button(button, down);
            }
            // Two sweeps of the mouse: a wide arc, then a quick zig-zag.
            let moved = if (0.4..1.5).contains(&t) {
                let a = (t - 0.4) / 1.1 * std::f32::consts::PI;
                ((a.cos() * 34.0) as i32, (-a.sin() * 20.0 + 6.0) as i32, 0)
            } else if (2.0..3.3).contains(&t) {
                let a = (t - 2.0) * 9.0;
                ((a.sin() * 42.0) as i32, (a.cos() * 14.0) as i32, if (2.9..2.95).contains(&t) { 1 } else { 0 })
            } else {
                (0, 0, 0)
            };
            live.step(1.0 / fps, &o, moved);
            let p = r.render(&layout, &labels, &live.lit, &styled(theme(), &o), 1.0).unwrap();
            let png = crate::imaging::png(&straight(&p.data), p.width, p.height);
            std::fs::write(dir.join(format!("f{frame:04}.png")), png).unwrap();
        }
    }

    /// A short curve, as a quick flick of the mouse leaves it.
    fn sample_trail(aspect: f32) -> Vec<(f32, f32, f32)> {
        (0..20)
            .map(|i| {
                let t = i as f32 / 19.0;
                (aspect * (-0.55 + 1.05 * t), 0.35 - 0.75 * t * t, t)
            })
            .collect()
    }

    fn obby() -> Vec<InputKey> {
        vec![
            InputKey::new("KeyW", 1.0, 0.0, 1.0),
            InputKey::new("KeyA", 0.0, 1.0, 1.0),
            InputKey::new("KeyS", 1.0, 1.0, 1.0),
            InputKey::new("KeyD", 2.0, 1.0, 1.0),
            InputKey::new("ShiftLeft", 0.0, 2.0, 1.25),
            InputKey::new("Space", 1.25, 2.0, 1.75),
        ]
    }
}
