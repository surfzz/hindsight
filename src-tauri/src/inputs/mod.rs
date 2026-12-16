//! The input overlay: the keys and mouse the user chose, burned into clips and recordings.
//!
//! - Only the chosen keys are read, with `GetAsyncKeyState`, a few hundred times a second, and
//!   only while a capture runs with the overlay on or the Settings preview is open.
//! - Mouse movement and the wheel come from Raw Input on a hidden window of our own (see `raw`).
//! - Nothing is hooked or injected, and nothing pressed is logged or stored.
//! - The picture is drawn here and handed to the capture, which lays it over every frame on the
//!   GPU before encoding, so it shows for window and display capture alike and never on screen.

mod chips;
mod keys;
mod paint;
mod proof;
mod raw;

use crate::state::AppState;
use hindsight_engine::grade::{Overlay, OverlayImage};
use hindsight_store::settings::InputOverlay;
use hindsight_store::Settings;
use paint::{Layout, Lit, Part, Renderer, Stamp, Theme};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

/// The overlay to draw, whether it is Proof mode's, and whether the click-opened-chat guard is on.
#[derive(Clone, PartialEq)]
struct Config {
    overlay: InputOverlay,
    proving: bool,
    click_chat_guard: bool,
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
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
/// How often chips look again at the keyboard layout in use, for the names of letters.
const RELABEL: Duration = Duration::from_millis(500);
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
    let on = settings.proof.enabled;
    let next = Config {
        overlay: sanitized(if on { proof::config(&settings.input_overlay) } else { settings.input_overlay.clone() }),
        proving: on,
        click_chat_guard: settings.proof.click_chat_guard,
    };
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
    /// Proof mode's date and time, why keys are hidden if they are, and whether they are.
    pub clock: Option<String>,
    pub note: Option<String>,
    pub muted: bool,
    /// Proof mode's chips for keys outside the block, oldest first.
    pub chips: Vec<LiveChip>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveChip {
    pub name: &'static str,
    pub level: f32,
    pub show: f32,
    pub slot: f32,
    pub flash: f32,
    pub leaving: bool,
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
            clock: lit.stamp.as_ref().map(|s| s.clock.clone()),
            note: lit.stamp.as_ref().and_then(|s| s.note.clone()),
            muted: lit.muted,
            chips: lit.chips.iter().map(|c| LiveChip { name: c.name, level: r(c.level), show: r(c.show), slot: r(c.slot), flash: r(c.flash), leaving: c.leaving }).collect(),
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

    /// Reads the keys and buttons, as far as Proof mode's gate lets them show.
    fn poll(&mut self, vks: &[u16], o: &InputOverlay, gate: proof::Gate) {
        if gate.keys() {
            for (i, vk) in vks.iter().enumerate() {
                if down(*vk) {
                    self.caught[i] = true;
                }
            }
        }
        if o.mouse {
            for (i, vk) in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().enumerate() {
                self.button(i, gate.mouse() && down(vk));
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

/// Where everything sits, with Proof mode's date and time bar on top and its chips beside it
/// when it is on.
fn layout_of(o: &InputOverlay, proving: bool) -> Layout {
    let l = Layout::with_stamp(&o.keys, o.mouse, o.movement, proving);
    if !proving {
        return l;
    }
    let (left, from_top) = side_of(o);
    l.with_side(left, from_top)
}

/// Which way the chips go: toward the middle of the screen from the overlay's corner, so left
/// of it in a right corner, and stacking down from the top in a top corner.
fn side_of(o: &InputOverlay) -> (bool, bool) {
    match o.position.as_str() {
        "custom" => (o.x >= 0.5, o.y < 0.5),
        "top-left" => (false, true),
        "top-right" => (true, true),
        "bottom-right" => (true, false),
        _ => (false, false),
    }
}

/// Proof mode's stamp and muted keys for what the gate lets show right now, or none without it.
/// Returns whether anything visible changed.
fn mark(lit: &mut Lit, gate: Option<proof::Gate>) -> bool {
    let stamp = gate.map(|g| Stamp { clock: proof::clock(), note: g.note() });
    let muted = gate.is_some_and(|g| !g.keys());
    let changed = lit.stamp != stamp || lit.muted != muted;
    lit.stamp = stamp;
    lit.muted = muted;
    changed
}

/// The last whole picture, so a tick of Proof mode's clock only draws the bar again, and chips
/// moving only draw their column again.
struct Drawn {
    body: Lit,
    stamp: Option<Stamp>,
    chips: Vec<paint::Chip>,
    layout: Layout,
    theme: Theme,
    scale: f32,
    pixels: paint::Pixels,
}

/// Draws the overlay. When only Proof mode's clock or chips changed since the last picture,
/// only those parts are drawn and laid into that picture.
fn draw(r: &mut Renderer, last: &mut Option<Drawn>, layout: &Layout, labels: &[String], lit: &Lit, theme: &Theme, scale: f32) -> Option<paint::Pixels> {
    let body = Lit { stamp: None, chips: Vec::new(), ..lit.clone() };
    if let Some(d) = last.as_mut() {
        if d.body == body && d.layout == *layout && d.theme == *theme && d.scale == scale {
            let parts = [(Part::Stamp, d.stamp != lit.stamp), (Part::Side, d.chips != lit.chips)];
            let laid = parts.into_iter().filter(|p| p.1).all(|(part, _)| {
                r.render_part(layout, lit, theme, scale, part).is_some_and(|(p, at)| paste(&mut d.pixels, &p, at))
            });
            if laid {
                d.stamp = lit.stamp.clone();
                d.chips = lit.chips.clone();
                return Some(paint::Pixels { data: d.pixels.data.clone(), width: d.pixels.width, height: d.pixels.height });
            }
        }
    }
    let p = r.render(layout, labels, lit, theme, scale)?;
    let copy = paint::Pixels { data: p.data.clone(), width: p.width, height: p.height };
    *last = Some(Drawn { body, stamp: lit.stamp.clone(), chips: lit.chips.clone(), layout: layout.clone(), theme: *theme, scale, pixels: copy });
    Some(p)
}

/// Lays a part drawn on its own into the whole picture. Returns whether it fit.
fn paste(into: &mut paint::Pixels, part: &paint::Pixels, at: paint::Region) -> bool {
    let fits = at.x1 <= into.width && at.y1 <= into.height && at.x1 - at.x0 == part.width && at.y1 - at.y0 == part.height;
    if !fits {
        return false;
    }
    let row = (part.width * 4) as usize;
    for y in 0..part.height as usize {
        let to = ((at.y0 as usize + y) * into.width as usize + at.x0 as usize) * 4;
        into.data[to..to + row].copy_from_slice(&part.data[y * row..(y + 1) * row]);
    }
    true
}

fn run(app: AppHandle) {
    let mut renderer: Option<Renderer> = None;
    let mut drawn: Option<Drawn> = None;
    let mut live = Live::default();
    let mut guard = proof::Guard::default();
    let mut front = proof::Front::default();
    let mut chips = chips::Chips::default();
    let mut label_at = Instant::now();
    let mut target: Option<(u32, bool)> = None;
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
        let Some(Config { overlay: o, proving, click_chat_guard }) = CONFIG.lock().clone() else {
            std::thread::sleep(IDLE);
            continue;
        };
        let changes = CHANGES.load(Relaxed);
        if changes != seen {
            seen = changes;
            drawn = None;
            live.reset(o.keys.len(), layout_of(&o, proving).aspect());
            chips = chips::Chips::default();
            dirty_clip = true;
            dirty_preview = true;
        }
        if now >= pace_at {
            let state = app.try_state::<AppState>();
            pace = if o.enabled { state.as_ref().and_then(|s| s.controller.session_pace()) } else { None };
            target = if proving { state.as_ref().and_then(|s| s.controller.session_target()) } else { None };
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
        // Proof mode: keys only count while the game is in front and nobody is typing.
        let gate = proving.then(|| guard.poll(front.check(target, now), click_chat_guard, now, down));
        live.poll(&vks, &o, gate.unwrap_or(proof::Gate::Open));
        let open = gate.is_some_and(|g| g.keys());
        if open {
            chips.spell(guard.spelling());
            chips.poll(down);
            if now >= label_at {
                label_at = now + RELABEL;
                let layout = proof::front_layout();
                chips.relabel(|vk| proof::typed(layout, vk));
            }
        }
        let (fps, height) = pace.unwrap_or((60, 1080));
        let clip_every = Duration::from_secs_f32(1.0 / fps.clamp(24, 240) as f32);
        let preview_every = Duration::from_secs_f32(1.0 / PREVIEW_FPS);
        let step_every = if clip { clip_every.min(preview_every) } else { preview_every };
        if now - last_step >= step_every {
            let dt = (now - last_step).as_secs_f32().min(0.1);
            last_step = now;
            let mut moved = if o.mouse || o.movement { raw::take() } else { (0, 0, 0) };
            if gate.is_some_and(|g| !g.mouse()) {
                moved = (0, 0, 0);
            }
            let stepped = live.step(dt, &o, moved);
            let shown = chips.step(dt, open);
            let chipped = shown != live.lit.chips;
            live.lit.chips = shown;
            if mark(&mut live.lit, gate) || stepped || chipped {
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
            let layout = layout_of(&o, proving);
            let labels: Vec<String> = o.keys.iter().map(|k| keys::label(&k.code)).collect();
            let scale = height as f32 / 1080.0 * factor(&o);
            if let Some(p) = draw(r, &mut drawn, &layout, &labels, &live.lit, &styled(theme(), &o), scale) {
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

    #[test]
    fn proof_mode_adds_the_stamp_and_hides_keys_when_it_must() {
        let mut lit = Lit::default();
        assert!(!mark(&mut lit, None));
        assert!(mark(&mut lit, Some(proof::Gate::Open)));
        let stamp = lit.stamp.clone().unwrap();
        assert!(stamp.note.is_none() && !lit.muted && stamp.clock.contains(" UTC"));
        assert!(mark(&mut lit, Some(proof::Gate::Typing)));
        assert!(lit.muted && lit.stamp.as_ref().unwrap().note.as_deref() == Some("Keys hidden while typing"));
        mark(&mut lit, Some(proof::Gate::Away));
        assert!(lit.muted && lit.stamp.as_ref().unwrap().note.as_deref() == Some("Input paused: game not in front"));
        assert!(mark(&mut lit, None));
        assert!(lit.stamp.is_none() && !lit.muted);
        // Keys do not light while typing or away, and the mouse only while away.
        let o = sanitized(proof::config(&InputOverlay::default()));
        let mut live = Live::default();
        live.reset(o.keys.len(), 1.0);
        live.poll(&[0xFFFF], &o, proof::Gate::Away);
        assert!(live.caught.iter().all(|c| !c));
        let s = LiveState::of(&Lit { stamp: Some(Stamp { clock: "x".into(), note: Some("y".into()) }), muted: true, ..Default::default() });
        assert_eq!((s.clock.as_deref(), s.note.as_deref(), s.muted), (Some("x"), Some("y"), true));
        let chip = paint::Chip { name: "M4", level: 0.123456, show: 1.0, slot: 0.5, flash: 0.0, leaving: false };
        let s = LiveState::of(&Lit { chips: vec![chip], ..Default::default() });
        assert_eq!((s.chips[0].name, s.chips[0].level, s.chips[0].slot), ("M4", 0.12, 0.5));
    }

    #[test]
    fn proof_chips_sit_on_the_side_facing_into_the_screen() {
        let o = sanitized(proof::config(&InputOverlay::default()));
        for (position, left, from_top) in [("bottom-left", false, false), ("top-left", false, true), ("top-right", true, true), ("bottom-right", true, false)] {
            let o = InputOverlay { position: position.into(), ..o.clone() };
            assert_eq!(side_of(&o), (left, from_top), "{position}");
            let layout = layout_of(&o, true);
            let side = layout.side.as_ref().unwrap();
            assert_eq!((side.left, side.from_top), (left, from_top));
            // Every chip column fits at once.
            assert!(paint::stack_height(chips::PER_COL) <= side.column.h(), "{position}");
            assert!(side.column.w() >= 2.0 * paint::CHIP_W, "{position}");
            assert!(layout_of(&o, false).side.is_none());
        }
        // A custom spot faces whichever way the middle of the screen is.
        let custom = |x: f32, y: f32| side_of(&InputOverlay { position: "custom".into(), x, y, ..o.clone() });
        assert_eq!((custom(0.1, 0.9), custom(0.9, 0.1)), ((false, false), (true, true)));
    }

    /// How long a Proof mode picture takes to draw, at 1080p, 1440p and 4K sizes. Printed with
    /// `--nocapture`; the bound only catches something going badly wrong.
    #[test]
    fn proof_pictures_are_cheap_to_draw() {
        let Some(mut r) = Renderer::new() else { return };
        let o = sanitized(proof::config(&InputOverlay::default()));
        let layout = layout_of(&o, true);
        let labels: Vec<String> = o.keys.iter().map(|k| keys::label(&k.code)).collect();
        let mut lit = Lit { keys: vec![0.0; o.keys.len()], cps: Some([0, 0]), distance: Some("0.00 m".into()), ..Default::default() };
        let theme = Theme::dark([0.3, 0.45, 1.0]);
        for height in [1080u32, 1440, 2160] {
            let scale = height as f32 / 1080.0;
            let frames = 200usize;
            let mut size = (0, 0);
            let mut total = Duration::ZERO;
            // The first few warm up, and are not counted.
            for i in 0..frames + 10 {
                lit.stamp = Some(Stamp { clock: format!("2026-12-14 21:07:{:02}.{} UTC+1", (i / 10) % 60, i % 10), note: None });
                lit.keys.iter_mut().enumerate().for_each(|(k, v)| *v = if k == i % 30 { 1.0 } else { 0.0 });
                lit.trail = sample_trail(layout.aspect()).into_iter().map(|p| (p.0, p.1, (p.2 - i as f32 * 0.01).max(0.0))).collect();
                let t = Instant::now();
                let p = r.render(&layout, &labels, &lit, &theme, scale).unwrap();
                if i >= 10 {
                    total += t.elapsed();
                    size = (p.width, p.height);
                }
            }
            let per = total / frames as u32;
            println!("proof picture at {height}p: {}x{}, {:.3} ms each", size.0, size.1, per.as_secs_f64() * 1000.0);
            assert!(per < Duration::from_millis(40), "{per:?}");
            // A clock tick with nothing else changing only draws the bar again, and chips
            // moving only their column. Measured with chips popping in, sliding and fading out
            // the whole time, at 30 looks a second as the preview steps.
            for animated in [false, true] {
                let mut last = None;
                let mut total = Duration::ZERO;
                let mut whole = None;
                let mut chips = chips::Chips::default();
                let names = [0x70u16, 0x05, 0x25, 0xA1, 0x71, 0x06];
                for i in 0..frames + 10 {
                    lit.stamp = Some(Stamp { clock: format!("2026-12-14 21:08:{:02}.{} UTC+1", (i / 10) % 60, i % 10), note: None });
                    if animated {
                        // A new key about every half second, held for a quarter of one.
                        let held = names[(i / 15) % names.len()];
                        chips.poll(|vk| vk == held && i % 15 < 8);
                        let spelled: Vec<bool> = proof::SPELL.iter().map(|vk| *vk == b'H' as u16 && i % 40 < 5).collect();
                        chips.spell(&spelled);
                        lit.chips = chips.step(1.0 / 30.0, true);
                    }
                    let t = Instant::now();
                    let p = draw(&mut r, &mut last, &layout, &labels, &lit, &theme, scale).unwrap();
                    if i >= 10 {
                        total += t.elapsed();
                    }
                    whole = Some(p);
                }
                let tick = total / frames as u32;
                let what = if animated { "clock tick with chips moving" } else { "clock tick" };
                println!("proof {what} at {height}p: {:.3} ms each", tick.as_secs_f64() * 1000.0);
                assert!(tick < Duration::from_millis(40), "{tick:?}");
                // And it is the very picture a whole draw gives.
                let full = r.render(&layout, &labels, &lit, &theme, scale).unwrap();
                assert!(whole.unwrap().data == full.data, "at {height}p, chips {animated}");
            }
        }
        // The other per-look work: the clock, the guard keys and the window in front.
        let t = Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(proof::clock());
        }
        println!("clock text: {:.2} us each", t.elapsed().as_secs_f64() * 1000.0);
        let mut guard = proof::Guard::default();
        let mut front = proof::Front::default();
        let t = Instant::now();
        for _ in 0..1000 {
            let now = Instant::now();
            std::hint::black_box(guard.poll(front.check(None, now), false, now, down));
        }
        println!("guard and window check: {:.2} us each", t.elapsed().as_secs_f64() * 1000.0);
        // Looking at the 64 named keys, which happens about every 12 ms while playing.
        let mut chips = chips::Chips::default();
        let t = Instant::now();
        for _ in 0..1000 {
            chips.poll(down);
            chips.spell(guard.spelling());
            std::hint::black_box(chips.step(0.004, true));
        }
        println!("chip keys look and step: {:.2} us each", t.elapsed().as_secs_f64() * 1000.0);
        // Naming letters after the layout in use, twice a second.
        let t = Instant::now();
        for _ in 0..100 {
            let layout = proof::front_layout();
            chips.relabel(|vk| proof::typed(layout, vk));
        }
        println!("letter names from the layout: {:.2} us each", t.elapsed().as_secs_f64() * 10000.0);
    }

    /// Writes Proof mode's chip popup as 60 fps frames in every corner, and how long drawing it
    /// takes, when HS_CHIP_DUMP names a folder.
    #[test]
    fn dump_chip_popup_when_asked() {
        let Ok(dir) = std::env::var("HS_CHIP_DUMP") else { return };
        let dir = std::path::PathBuf::from(dir);
        set_theme(&ThemeColors { surface: "#232428".into(), ink: "#ededf0".into(), accent: "#4c7dff".into(), accent_ink: "#ffffff".into(), light: false });
        let base = sanitized(proof::config(&InputOverlay::default()));
        let labels: Vec<String> = base.keys.iter().map(|k| keys::label(&k.code)).collect();
        let mut r = Renderer::new().unwrap();
        let clock = "2026-12-14 21:07:33.4 UTC+1".to_string();
        let spell = |keys: &[u16]| proof::SPELL.iter().map(|vk| keys.contains(vk)).collect::<Vec<bool>>();
        // What is held at each 60 fps frame: M4 tapped, then F2, H and P rolled in, M4 pressed
        // again while still showing, then everything let go until the chips are gone.
        let held = |f: usize| -> Vec<u16> {
            let t = f as f32 / 60.0;
            let mut k = Vec::new();
            if t < 0.25 || (0.95..1.15).contains(&t) { k.push(0x05) }
            if (0.4..1.3).contains(&t) { k.push(0x71) }
            if (0.5..1.2).contains(&t) { k.push(b'H' as u16) }
            if (0.6..1.25).contains(&t) { k.push(b'P' as u16) }
            k
        };
        let mut report = String::new();
        for corner in ["bottom-left", "top-left", "top-right", "bottom-right"] {
            let o = InputOverlay { position: corner.into(), ..base.clone() };
            let layout = layout_of(&o, true);
            let out = dir.join(corner);
            let _ = std::fs::create_dir_all(&out);
            let mut c = chips::Chips::default();
            let mut lit = Lit { keys: vec![0.0; o.keys.len()], stamp: Some(Stamp { clock: clock.clone(), note: None }), ..Default::default() };
            lit.trail = sample_trail(layout.aspect());
            for f in 0..150 {
                let h = held(f);
                c.poll(|v| h.contains(&v));
                c.spell(&spell(&h));
                lit.chips = c.step(1.0 / 60.0, true);
                if corner == "bottom-left" || f % 6 == 0 {
                    let p = r.render(&layout, &labels, &lit, &theme(), 1.0).unwrap();
                    std::fs::write(out.join(format!("f{f:03}.png")), crate::imaging::png(&straight(&p.data), p.width, p.height)).unwrap();
                }
            }
        }
        // Cost: 14 chips popping in and bursting together, drawn the way the overlay draws them
        // (only the chips' part again while the rest is unchanged), at 1080p and 1440p scale.
        for scale in [1.0f32, 1.333] {
            let o = base.clone();
            let layout = layout_of(&o, true);
            let lit0 = Lit { keys: vec![0.0; o.keys.len()], stamp: Some(Stamp { clock: clock.clone(), note: None }), ..Default::default() };
            let many: Vec<u16> = vec![0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0xA1, 0x05, 0x06, 0x25, 0x26, 0x27];
            // `plain` draws the same moving chips without the new scale and burst, close to how
            // 1.2.44 drew them, to compare against.
            let mut measure = |animate: bool, plain: bool| -> (f64, f64) {
                let mut c = chips::Chips::default();
                let mut last = None;
                let mut times = Vec::new();
                for f in 0..240 {
                    // Animating: every key is pressed again every 0.4 s, so the chips keep popping and bursting.
                    let down = if animate { f % 24 < 12 } else { true };
                    c.poll(|v| down && many.contains(&v));
                    c.spell(&spell(&[]));
                    let mut chips = c.step(1.0 / 60.0, true);
                    if !animate {
                        for x in &mut chips { x.flash = 0.0; x.show = 1.0; }
                    }
                    if plain {
                        for x in &mut chips { x.flash = 0.0; x.leaving = true; x.show = if x.show < 1.0 { 0.999 } else { 1.0 }; x.level = x.level.max(0.001) * (1.0 + f as f32 * 1e-6); }
                    }
                    let lit = Lit { chips, ..lit0.clone() };
                    let t = std::time::Instant::now();
                    let _ = draw(&mut r, &mut last, &layout, &labels, &lit, &theme(), scale);
                    if f >= 30 { times.push(t.elapsed().as_secs_f64() * 1000.0) }
                }
                times.sort_by(|a, b| a.partial_cmp(b).unwrap());
                (times.iter().sum::<f64>() / times.len() as f64, times[times.len() * 95 / 100])
            };
            let (still, still95) = measure(false, false);
            let (moving, moving95) = measure(true, false);
            let (plain, plain95) = measure(true, true);
            let mut c = chips::Chips::default();
            for _ in 0..30 { c.poll(|v| many.contains(&v)); c.spell(&spell(&[])); c.step(1.0 / 60.0, true); }
            let full_lit = Lit { chips: c.step(1.0 / 60.0, true), ..lit0.clone() };
            let t = std::time::Instant::now();
            for _ in 0..50 { let _ = r.render(&layout, &labels, &full_lit, &theme(), scale); }
            let full = t.elapsed().as_secs_f64() * 1000.0 / 50.0;
            report += &format!("scale {scale}: chips' part, 14 chips held still (only what changes is drawn): mean {still:.3} ms, p95 {still95:.3} ms; 14 chips popping and bursting: mean {moving:.3} ms, p95 {moving95:.3} ms; same chips redrawn every frame without scale or burst: mean {plain:.3} ms, p95 {plain95:.3} ms; whole picture: {full:.3} ms\n");
        }
        std::fs::write(dir.join("timing.txt"), &report).unwrap();
        println!("{report}");
    }

    /// Writes Proof mode pictures, and a sample 1080p frame with one laid over a plain backdrop
    /// the way clips get it, when HS_PROOF_DUMP names a folder.
    #[test]
    fn dump_proof_pictures_when_asked() {
        let Ok(dir) = std::env::var("HS_PROOF_DUMP") else { return };
        let dir = std::path::PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        set_theme(&ThemeColors { surface: "#232428".into(), ink: "#ededf0".into(), accent: "#4c7dff".into(), accent_ink: "#ffffff".into(), light: false });
        let o = sanitized(proof::config(&InputOverlay::default()));
        let layout = layout_of(&o, true);
        let labels: Vec<String> = o.keys.iter().map(|k| keys::label(&k.code)).collect();
        let mut r = Renderer::new().unwrap();
        let mut lit = Lit { keys: vec![0.0; o.keys.len()], left: 1.0, distance: Some("3.48 m".into()), cps: Some([7, 1]), ..Default::default() };
        for code in ["KeyW", "KeyD", "ShiftLeft", "Space"] {
            lit.keys[o.keys.iter().position(|k| k.code == code).unwrap()] = 1.0;
        }
        lit.trail = sample_trail(layout.aspect());
        let clock = "2026-12-14 21:07:33.4 UTC+1".to_string();
        // Chips as a few presses leave them: F2 let go, M4 held, then H and P held with it.
        let sample_chips = || {
            let mut c = chips::Chips::default();
            let h = |k: u16| proof::SPELL.iter().map(|vk| *vk == k).collect::<Vec<bool>>();
            for (vk, spelled, s) in [(0x71u16, 0, 0.2f32), (0, 0, 0.3), (0x05, 0, 0.1), (0x05, b'H' as u16, 0.1), (0x05, 0, 0.1), (0x05, b'P' as u16, 0.05)] {
                for _ in 0..(s / 0.016) as usize {
                    c.poll(|v| v == vk);
                    c.spell(&h(spelled));
                    c.step(0.016, true);
                }
            }
            c.poll(|v| v == 0x05);
            c.spell(&h(b'P' as u16));
            c.step(0.016, true)
        };
        lit.chips = sample_chips();
        assert_eq!(lit.chips.iter().map(|c| c.name).collect::<Vec<_>>(), ["F2", "M4", "H", "P"]);
        // The same in the top-right corner, where they go left and down.
        let o2 = InputOverlay { position: "top-right".into(), ..o.clone() };
        let l2 = layout_of(&o2, true);
        let lit2 = Lit { stamp: Some(Stamp { clock: clock.clone(), note: None }), trail: sample_trail(l2.aspect()), ..lit.clone() };
        let p = r.render(&l2, &labels, &lit2, &theme(), 1.0).unwrap();
        std::fs::write(dir.join("proof-chips-top-right.png"), crate::imaging::png(&straight(&p.data), p.width, p.height)).unwrap();
        // A chip popping in and fading out, as the clip gets it at 30 fps.
        let mut c = chips::Chips::default();
        for frame in 0..48 {
            c.poll(|v| v == 0x05 && frame < 8);
            let lit = Lit { stamp: Some(Stamp { clock: clock.clone(), note: None }), chips: c.step(1.0 / 30.0, true), ..lit.clone() };
            if frame % 3 == 0 {
                let p = r.render(&layout, &labels, &lit, &theme(), 1.0).unwrap();
                std::fs::write(dir.join(format!("chip-anim-{frame:02}.png")), crate::imaging::png(&straight(&p.data), p.width, p.height)).unwrap();
            }
        }
        // Many keys held at once: block keys + 11 outside keys (2 columns of chips).
        let mut many_c = chips::Chips::default();
        let many_named = [0x70u16, 0x71, 0x72, 0xA1, 0x05]; // F1, F2, F3, R Shift, M4
        let many_spell = [b'H' as u16, b'J' as u16, b'K' as u16, b'L' as u16, b'N' as u16, b'M' as u16];
        let many_spelled: Vec<bool> = proof::SPELL.iter().map(|vk| many_spell.contains(vk)).collect();
        for _ in 0..15 {
            many_c.poll(|v| many_named.contains(&v));
            many_c.spell(&many_spelled);
            many_c.step(0.016, true);
        }
        let many_chips = many_c.step(0.016, true);
        assert_eq!(many_chips.len(), many_named.len() + many_spell.len());
        let many_lit = Lit {
            stamp: Some(Stamp { clock: clock.clone(), note: None }),
            chips: many_chips,
            ..lit.clone()
        };
        let p_many = r.render(&layout, &labels, &many_lit, &theme(), 1.0).unwrap();
        std::fs::write(dir.join("proof-many-keys.png"), crate::imaging::png(&straight(&p_many.data), p_many.width, p_many.height)).unwrap();

        let shots = [
            ("playing", Stamp { clock: clock.clone(), note: None }, false),
            ("typing", Stamp { clock: clock.clone(), note: proof::Gate::Typing.note() }, true),
            ("away", Stamp { clock, note: proof::Gate::Away.note() }, true),
        ];
        for (name, stamp, muted) in shots {
            // Chips go at once while typing or away.
            let chips = if muted { Vec::new() } else { lit.chips.clone() };
            let lit = Lit { stamp: Some(stamp), muted, chips, ..lit.clone() };
            let p = r.render(&layout, &labels, &lit, &theme(), 1.0).unwrap();
            std::fs::write(dir.join(format!("proof-{name}.png")), crate::imaging::png(&straight(&p.data), p.width, p.height)).unwrap();
            if name != "playing" {
                continue;
            }
            // The overlay laid over a 1080p frame at its default corner and opacity.
            let (w, h) = (1920u32, 1080u32);
            let mut frame: Vec<u8> = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
                    let sky = [0.36 + 0.2 * fy, 0.55 + 0.15 * fy, 0.82 - 0.1 * fy];
                    let ground = [0.28 + 0.05 * fx, 0.52, 0.3];
                    let c = if fy > 0.62 + 0.04 * (fx * 9.0).sin() { ground } else { sky };
                    frame.extend(c.iter().map(|v| (v * 255.0) as u8));
                    frame.push(255);
                }
            }
            let place = placement(&o, image(p.width, p.height), h);
            let (ox, oy) = ((place.x * w as f32 - place.anchor.0 * p.width as f32) as u32, (place.y * h as f32 - place.anchor.1 * p.height as f32) as u32);
            for y in 0..p.height {
                for x in 0..p.width {
                    let s = ((y * p.width + x) * 4) as usize;
                    let a = p.data[s + 3] as f32 / 255.0 * place.alpha;
                    let d = (((oy + y) * w + ox + x) * 4) as usize;
                    // Premultiplied BGRA over straight RGBA.
                    for (c, from) in [(0usize, 2usize), (1, 1), (2, 0)] {
                        let v = p.data[s + from] as f32 * place.alpha + frame[d + c] as f32 * (1.0 - a);
                        frame[d + c] = v.round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            std::fs::write(dir.join("sample-frame-1080p.png"), crate::imaging::png(&frame, w, h)).unwrap();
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
