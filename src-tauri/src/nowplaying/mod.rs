// Card: Kyrie
mod backdrop;
mod card;
mod glass;
mod island;
mod layout;
mod marquee;
mod media;
mod notch;
mod poll;
mod screen;
mod spectrum;

use crate::state::AppState;
use card::{Opts, Pixels, Renderer, Style, LINES};
use layout::Layout;
use hindsight_engine::grade::{Overlay, OverlayImage};
use hindsight_store::Settings;
use media::{Art, Song};
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmGetCompositionTimingInfo, DWM_TIMING_INFO};

type Config = hindsight_store::settings::NowPlaying;

pub fn preview_for(cfg: Config) -> Option<Preview> {
    preview(&cfg)
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
static NOW: Mutex<Option<(Song, Option<Art>)>> = Mutex::new(None);
static VERSION: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongView {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub song: Option<SongView>,
    pub image: String,
    pub width: u32,
    pub height: u32,
}

pub fn apply(s: &Settings) {
    *CONFIG.lock() = Some(s.now_playing.clone());
}

fn factor(size: &str) -> f32 {
    match size {
        "small" => 0.8,
        "large" => 1.3,
        _ => 1.0,
    }
}

fn hex(s: &str) -> Option<[f32; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some([((n >> 16) & 255) as f32 / 255.0, ((n >> 8) & 255) as f32 / 255.0, (n & 255) as f32 / 255.0])
}

fn opts(cfg: &Config, art: Option<&Art>) -> Opts {
    let accent = crate::overlay::accent_rgb();
    let accent = [((accent >> 16) & 255) as f32 / 255.0, ((accent >> 8) & 255) as f32 / 255.0, (accent & 255) as f32 / 255.0];
    let tint = match cfg.color.as_str() {
        "accent" => accent,
        "custom" => hex(&cfg.custom_color).unwrap_or(accent),
        _ => art.map(|a| a.color).unwrap_or(accent),
    };
    Opts { glass: cfg.glass.min(100) as f32 / 100.0, ..Opts::new(Style::parse(&cfg.style), cfg.art, cfg.progress, tint) }
}

/// Which way an on-screen overlay that opens grows from its closed spot: sideways share and upward
/// or not. The notch always hangs from the top, so it only ever grows down.
fn island_side(cfg: &Config, style: Style) -> (f32, bool) {
    if let Some((fx, fy, _)) = custom(cfg, style) {
        return (fx, fy > 0.5);
    }
    let (vertical, horizontal) = position(cfg, style);
    let align = match horizontal {
        "left" => 0.0,
        "right" => 1.0,
        _ => 0.5,
    };
    (align, vertical == "bottom")
}

fn position(cfg: &Config, style: Style) -> (&'static str, &'static str) {
    let vertical = if cfg.position.starts_with("bottom") && style != Style::Notch { "bottom" } else { "top" };
    let horizontal = if cfg.position.ends_with("left") {
        "left"
    } else if cfg.position.ends_with("right") {
        "right"
    } else {
        "center"
    };
    (vertical, horizontal)
}

fn custom(cfg: &Config, style: Style) -> Option<(f32, f32, f32)> {
    if cfg.position != "custom" {
        return None;
    }
    let fx = if cfg.x.is_finite() { cfg.x.clamp(0.0, 1.0) } else { 0.5 };
    let fy = if style == Style::Notch || !cfg.y.is_finite() { 0.0 } else { cfg.y.clamp(0.0, 1.0) };
    let toward = if fy > 0.5 { 1.0 } else { -1.0 };
    Some((fx, fy, toward))
}

fn slide_share(style: Style) -> f32 {
    if style == Style::Notch {
        1.0
    } else {
        0.6
    }
}

pub fn clip_overlay(cfg: &Config, style: Style, image: Arc<OverlayImage>, ease: f32) -> Overlay {
    let height = style.size().1 / 1080.0 * factor(&cfg.size);
    if let Some((fx, fy, toward)) = custom(cfg, style) {
        let slide = (1.0 - ease) * height * slide_share(style);
        return Overlay {
            image,
            x: fx,
            y: fy + toward * slide,
            anchor: (fx, fy),
            height,
            alpha: ease,
            by_width: false,
            margin: 0.0,
        };
    }
    let (vertical, horizontal) = position(cfg, style);
    let (x, ax) = match horizontal {
        "left" => (0.018, 0.0),
        "right" => (0.982, 1.0),
        _ => (0.5, 0.5),
    };
    let notch = style == Style::Notch;
    let slide = (1.0 - ease) * height * if notch { 1.0 } else { 0.6 };
    let (y, ay) = if vertical == "bottom" {
        (0.97 + slide, 1.0)
    } else if notch {
        (-slide, 0.0)
    } else {
        (0.03 - slide, 0.0)
    };
    Overlay { image, x, y, anchor: (ax, ay), height, alpha: ease, by_width: false, margin: 0.0 }
}

fn screen_point(cfg: &Config, style: Style, m: &screen::Monitor, p: &Pixels, ease: f32) -> POINT {
    let r = m.rect;
    let (w, h) = (p.width as i32, p.height as i32);
    if let Some((fx, fy, toward)) = custom(cfg, style) {
        let slide = (1.0 - ease) * h as f32 * slide_share(style) * toward;
        return POINT {
            x: r.left + ((r.right - r.left - w).max(0) as f32 * fx).round() as i32,
            y: r.top + ((r.bottom - r.top - h).max(0) as f32 * fy + slide).round() as i32,
        };
    }
    let (vertical, horizontal) = position(cfg, style);
    let margin = (20.0 * m.scale) as i32;
    let x = match horizontal {
        "left" => r.left + margin,
        "right" => r.right - w - margin,
        _ => r.left + (r.right - r.left - w) / 2,
    };
    let notch = style == Style::Notch;
    let slide = ((1.0 - ease) * h as f32 * if notch { 1.0 } else { 0.6 }).round() as i32;
    let y = if vertical == "bottom" {
        r.bottom - h - margin + slide
    } else if notch {
        r.top - slide
    } else {
        r.top + margin - slide
    };
    POINT { x, y }
}

/// How an on-screen overlay that opens on hover is laid out: which way it grows from its spot.
fn hover_frame(cfg: &Config, style: Style) -> island::Frame {
    let (align, up) = island_side(cfg, style);
    island::Frame { screen: true, progress: cfg.progress, align, up }
}

/// Where the window of an overlay that opens on hover goes: placed so its closed spot lands where
/// the closed overlay belongs. The window keeps the open size and never moves while it opens.
fn window_at(cfg: &Config, layout: Layout, m: &screen::Monitor, scale: f32, ease: f32) -> POINT {
    let spot = layout.spot();
    let closed = Pixels { data: Vec::new(), width: ((spot.r - spot.l) * scale).ceil() as u32, height: ((spot.b - spot.t) * scale).ceil() as u32 };
    let c = screen_point(cfg, layout.style, m, &closed, ease);
    POINT { x: c.x - (spot.l * scale).round() as i32, y: c.y - (spot.t * scale).round() as i32 }
}

pub fn current() -> Option<SongView> {
    NOW.lock().as_ref().map(|(s, _)| SongView {
        app: s.app.clone(),
        title: s.title.clone(),
        artist: s.artist.clone(),
        playing: s.playing,
    })
}

fn straight_png(p: &Pixels) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(p.data.len());
    for px in p.data.as_chunks::<4>().0 {
        let a = px[3] as u32;
        let un = |v: u8| ((v as u32 * 255 + a / 2).checked_div(a).unwrap_or(0)).min(255) as u8;
        rgba.extend_from_slice(&[un(px[2]), un(px[1]), un(px[0]), px[3]]);
    }
    crate::imaging::png(&rgba, p.width, p.height)
}

pub fn preview(cfg: &Config) -> Option<Preview> {
    let now = NOW.lock().clone();
    let (song, art) = match now {
        Some((s, a)) => (s, a),
        None => (card::sample(), None),
    };
    let o = opts(cfg, art.as_ref());
    let p = card::render(&song, art.as_ref(), &o, 2.0 * factor(&cfg.size), 0.9)?;
    Some(Preview {
        song: current(),
        image: crate::imaging::base64(&straight_png(&p)),
        width: p.width,
        height: p.height,
    })
}

/// A drag along the island's progress bar, and the jump it asked for until the player confirms it.
struct Scrub {
    song: (String, String, String),
    /// Where the bar is held, from 0 to 1.
    at: f32,
    /// When it was let go and sent to the player; until then it is still being dragged.
    sent: Option<Instant>,
}

impl Scrub {
    fn dragging(&self) -> bool {
        self.sent.is_none()
    }

    /// Where the song should be now: where it was let go, moving on from there while it plays.
    fn position(&self, song: &Song) -> f64 {
        let since = match self.sent {
            Some(t) if song.playing => t.elapsed().as_secs_f64(),
            _ => 0.0,
        };
        (self.at as f64 * song.duration + since).min(song.duration)
    }

    /// Whether the player's report settles the jump, so the bar can follow it again: it has
    /// reached the new spot, the song changed, the player said no, or it is taking too long.
    fn settled(&self, song: &Song, refused: bool) -> bool {
        let Some(t) = self.sent else { return song.key() != self.song };
        song.key() != self.song || refused || t.elapsed() > SEEK_WAIT || (song.position - self.position(song)).abs() < 1.5
    }
}

/// How long the bar keeps showing a jump the player has not reported yet.
const SEEK_WAIT: Duration = Duration::from_millis(2500);

struct Shown {
    key: String,
    pixels: Arc<Pixels>,
    placed: Option<(i32, i32, u8)>,
}

/// How many times a second the screen is redrawn, from the desktop compositor.
fn refresh_rate() -> f32 {
    let mut info = DWM_TIMING_INFO { cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let rate = match unsafe { DwmGetCompositionTimingInfo(windows::Win32::Foundation::HWND::default(), &mut info) } {
        Ok(()) if info.rateRefresh.uiDenominator > 0 => info.rateRefresh.uiNumerator as f32 / info.rateRefresh.uiDenominator as f32,
        _ => 60.0,
    };
    if rate.is_finite() { rate.clamp(30.0, 500.0) } else { 60.0 }
}

/// Waits for the next frame. While something moves, that is every screen refresh (up to 240 a
/// second), in step with the display; with only the equalizer going, about 60 a second.
fn pace(last_frame: &mut Instant, synced: bool, animating: bool, smooth: bool, watching: bool, hz: f32) {
    let period = 1.0 / hz.max(1.0);
    if !animating {
        // While the island can be hovered, look at the cursor often so it answers at once.
        std::thread::sleep(Duration::from_millis(if watching { 8 } else { 50 }));
    } else {
        let target = if smooth { period.max(1.0 / 240.0) } else { 1.0 / 60.0 };
        let enough = Duration::from_secs_f32((target - period / 2.0).max(0.0));
        let mut flushed = 0;
        loop {
            if !synced || unsafe { DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_secs_f32(target).saturating_sub(last_frame.elapsed()));
                break;
            }
            flushed += 1;
            if last_frame.elapsed() >= enough || flushed >= 8 {
                break;
            }
        }
    }
    *last_frame = Instant::now();
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new().name("now-playing".into()).spawn(move || {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        run(&app);
    });
}

fn run(app: &AppHandle) {
    let mut poller = poll::Poller::start();
    let mut screen: Option<screen::Screen> = None;
    let mut announced: Option<(String, String, String)> = None;
    let mut shown_at = Instant::now() - Duration::from_secs(3600);
    let mut paused_at: Option<Instant> = None;
    // How far the overlay has slid in: 0 hidden, 1 shown.
    let mut show = island::Tween::default();
    let mut hz = refresh_rate();
    let mut hz_at = Instant::now();
    // Each island button's hover light and press flash, easing in and out.
    let mut lit = [island::Tween::default(); 3];
    let mut flashes = [island::Tween::default(); 3];
    let mut beat = 0.0f32;
    let mut last = Instant::now();
    let mut on_screen: Option<Shown> = None;
    let mut screen_paint: Option<Renderer> = None;
    let mut clip_paint: Option<Renderer> = None;
    let mut last_frame = Instant::now();
    let mut spectrum = spectrum::Spectrum::new();
    let mut capture: (Option<Instant>, Option<(u32, Option<String>)>) = (None, None);
    // Card: Kyrie. How bright the screen is behind the glass card's text and shelf, and when it
    // was last read.
    let mut behind: (Option<Instant>, [f32; 2]) = (None, [1.0; 2]);
    let mut in_clip: Option<(String, Arc<OverlayImage>)> = None;
    let mut clip_set = false;
    let mut motion = island::Motion::default();
    // Where the on-screen window is, how it is laid out and its scale, for hover and clicks.
    let mut area: Option<(POINT, Layout, f32)> = None;
    // Paused from the island: keep it up so it can be resumed.
    let mut held = false;
    let mut pressed: Option<(island::Action, Instant)> = None;
    // What a press on play/pause leads to, shown until the player agrees.
    let mut expect: Option<(bool, Instant)> = None;
    let mut hovered_at: Option<Instant> = None;
    // How long each sliding line has been in view: the closed title (and the notch's closed artist),
    // the open title and artist, and the lines in clips.
    let mut clocks: [marquee::Clock; 4] = Default::default();
    // Dragging the progress bar, its hover light and how far it is held.
    let mut scrub: Option<Scrub> = None;
    let mut bar_lit = island::Tween::default();
    let mut bar_held = island::Tween::default();
    loop {
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.25);
        last = now;
        // Motion never skips ahead by more than a frame, so it starts gently even after a long wait.
        let step = dt.min(0.02);
        let cfg = CONFIG.lock().clone().unwrap_or_default();
        poller.want(cfg.enabled, cfg.browsers);
        if !cfg.enabled {
            if let Some(s) = screen.as_mut() {
                s.hide();
                s.pump();
            }
            if clip_set {
                set_clip(app, None);
                clip_set = false;
            }
            show.set(false);
            spectrum.stop();
            *NOW.lock() = None;
            announced = None;
            motion.reset();
            area = None;
            held = false;
            expect = None;
            scrub = None;
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        let just_pressed = pressed.is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(1500));
        if let Some(result) = poller.take() {
            match result {
                Some(poll::Found { mut song, art }) => {
                    if let Some((want, at)) = expect {
                        if song.playing == want || at.elapsed() > Duration::from_secs(2) {
                            expect = None;
                        } else {
                            song.playing = want;
                        }
                    }
                    let key = song.key();
                    if song.playing && announced.as_ref() != Some(&key) {
                        announced = Some(key);
                        shown_at = now;
                    }
                    paused_at = if song.playing { None } else { paused_at.or(Some(now)) };
                    // The bar keeps showing a jump until the player reports the new spot.
                    let refused = poller.sought() == Some(false);
                    if scrub.as_ref().is_some_and(|d| !d.dragging() && d.settled(&song, refused)) {
                        scrub = None;
                    }
                    if song.playing && !just_pressed {
                        held = false;
                    }
                    *NOW.lock() = Some((song, art));
                }
                // Players report nothing for a moment while skipping.
                None if just_pressed => {}
                None => {
                    held = false;
                    announced = None;
                    *NOW.lock() = None;
                }
            }
        }
        // The styles that open into a player on hover: the island and the notch.
        let style = Style::parse(&cfg.style);
        let island_on = cfg.on_screen && Layout::hovers(style);
        motion.feel = Layout::feel(style);
        let cursor = if island_on && show.value() > 0.0 { screen::cursor() } else { None };
        // The cursor in the island's own units, measured against the shape as it is drawn now.
        let local = cursor
            .zip(area)
            .map(|(p, (at, frame, scale))| ((p.x - at.x) as f32 / scale, (p.y - at.y) as f32 / scale, frame));
        let inside = local.is_some_and(|(x, y, f)| f.shape(motion.pose).contains(x, y));
        // A drag keeps the island open even when the pointer strays off it.
        let dragging = scrub.as_ref().is_some_and(Scrub::dragging);
        if island_on {
            motion.step(inside || dragging, now, step);
        } else {
            motion.reset();
        }
        if motion.open {
            hovered_at = Some(now);
        }
        let mut current = NOW.lock().clone();
        // A button the player has turned off is shown dimmed, does not light up and ignores presses.
        let usable = |a: island::Action| current.as_ref().is_some_and(|(s, _)| s.can(a));
        let hover = local
            .filter(|_| inside)
            .and_then(|(x, y, f)| f.hit(x, y, motion.pose))
            .filter(|a| usable(*a));
        let can_seek = current.as_ref().is_some_and(|(s, _)| s.can_seek);
        let over_bar = can_seek && local.filter(|_| inside).and_then(|(x, y, f)| f.seek_at(x, y, motion.pose)).is_some();
        if let Some(s) = screen.as_mut() {
            s.set_interactive(inside || dragging);
            for m in s.take_mouse() {
                let local_at = |p: POINT| area.map(|(_, f, scale)| (p.x as f32 / scale, p.y as f32 / scale, f));
                match m {
                    screen::Mouse::Down(p) => {
                        let Some((x, y, f)) = local_at(p) else { continue };
                        if let Some(at) = f.seek_at(x, y, motion.pose) {
                            // A bar the player has turned off is shown dimmed and ignores presses.
                            if let Some((song, _)) = current.as_ref().filter(|(s, _)| s.can_seek) {
                                scrub = Some(Scrub { song: song.key(), at, sent: None });
                            }
                            continue;
                        }
                        let usable = |a: island::Action| current.as_ref().is_some_and(|(s, _)| s.can(a));
                        let Some(action) = f.hit(x, y, motion.pose).filter(|a| usable(*a)) else { continue };
                        poller.control(action);
                        pressed = Some((action, now));
                        if action == island::Action::Toggle {
                            if let Some((song, _)) = current.as_mut() {
                                song.playing = !song.playing;
                                held = !song.playing;
                                expect = Some((song.playing, now));
                                paused_at = if song.playing { None } else { Some(now) };
                                *NOW.lock() = current.clone();
                            }
                        }
                    }
                    // Let go: ask the player to jump there.
                    screen::Mouse::Up(p) => {
                        if let Some(d) = scrub.as_mut().filter(|d| d.dragging()) {
                            if let Some((x, _, f)) = local_at(p) {
                                d.at = f.along(x);
                            }
                            poller.seek(d.at as f64);
                            d.sent = Some(now);
                        }
                    }
                    screen::Mouse::Lost => {
                        if scrub.as_ref().is_some_and(Scrub::dragging) {
                            scrub = None;
                        }
                    }
                }
            }
        }
        // While dragging, the bar follows the pointer.
        if let (Some(d), Some((x, _, f))) = (scrub.as_mut().filter(|d| d.dragging()), local) {
            d.at = f.along(x);
        }
        if scrub.as_ref().is_some_and(|d| d.sent.is_some_and(|t| t.elapsed() > SEEK_WAIT)) {
            scrub = None;
        }
        let dragging = scrub.as_ref().is_some_and(Scrub::dragging);
        bar_lit.step((over_bar && motion.open) || dragging, step, 0.10, 0.20);
        bar_held.step(dragging, step, 0.08, 0.20);
        let flash = pressed.filter(|(_, t)| now.duration_since(*t) < Duration::from_millis(90)).map(|(a, _)| a);
        let mut glow = [0.0f32; 3];
        let mut size = [1.0f32; 3];
        for (i, action) in island::ACTIONS.into_iter().enumerate() {
            lit[i].step(hover == Some(action) && motion.open, step, 0.10, 0.20);
            flashes[i].step(flash == Some(action), step, 0.05, 0.28);
            glow[i] = 0.12 * lit[i].value() + 0.14 * flashes[i].value();
            // The icon swells a touch under the cursor and dips while pressed.
            size[i] = 1.0 + 0.06 * lit[i].value() - 0.14 * flashes[i].value();
        }
        let glowing = lit.iter().chain(flashes.iter()).any(|t| t.moving());
        // Stays a moment after the cursor leaves.
        let in_use = hovered_at.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        let visible = match &current {
            None => false,
            Some((song, _)) => {
                if in_use {
                    true
                } else if cfg.show == "always" {
                    song.playing || held || paused_at.is_some_and(|t| t.elapsed() < Duration::from_secs(2))
                } else {
                    now.duration_since(shown_at) < Duration::from_secs(cfg.seconds.clamp(2, 60) as u64)
                }
            }
        };
        show.step(visible, step, 0.38, 0.30);
        let e = show.value();
        let Some((mut song, art)) = current.filter(|_| e > 0.0) else {
            if let Some(s) = screen.as_mut() {
                s.hide();
                s.pump();
            }
            if clip_set {
                set_clip(app, None);
                clip_set = false;
            }
            on_screen = None;
            motion.reset();
            area = None;
            clocks = Default::default();
            scrub = None;
            spectrum.stop();
            std::thread::sleep(Duration::from_millis(if visible { 33 } else { 200 }));
            continue;
        };
        if song.playing {
            beat += dt;
        }
        // Dragged, or let go and not yet reported by the player: the bar and times show that spot.
        if let Some(d) = scrub.as_ref().filter(|d| d.song == song.key()) {
            song.position = d.position(&song);
        }
        let bar = card::Bar { lit: bar_lit.value(), held: bar_held.value() };
        let id = format!("{:?}", song.key());
        let pose = motion.pose;
        let open_text = clocks[1].tick(e > 0.0 && pose.reveal > 0.0 && pose.part(island::Part::Text) > 0.0, &id, now);
        let marquee = match style {
            // The card's title and artist are always in view while it shows; hover does not restart them.
            Style::Card => [clocks[0].tick(e > 0.0, &id, now), clocks[1].tick(e > 0.0, &id, now), 0.0, 0.0],
            _ => {
                let closed = clocks[0].tick(e > 0.0 && pose.closed_row() > 0.0, &id, now);
                [closed, open_text, open_text, closed]
            }
        };
        // Clips show the closed overlay, whose lines all share one clock.
        let o = Opts { marquee: [clocks[3].tick(e > 0.0, &id, now); LINES], ..opts(&cfg, art.as_ref()) };
        // Only while a line is gliding is anything redrawn for it; at rest it costs nothing.
        let mut scrolling = false;
        let levels = if song.playing {
            spectrum.follow(&song.source);
            spectrum.levels(card::bar_count(o.style), dt).unwrap_or_else(|| card::bars(beat, true))
        } else {
            card::bars(0.0, false)
        };
        let base = format!(
            "{:?}|{}|{}{}|{}|{}|{}|{}|{:?}|{}|{}|{}",
            song.key(),
            song.playing,
            song.can_previous,
            song.can_next,
            if scrub.is_some() { (song.position * 100.0) as u64 } else { song.position as u64 },
            cfg.style,
            cfg.art,
            cfg.progress,
            o.tint.map(|v| (v * 255.0) as u8),
            cfg.size,
            cfg.color,
            cfg.glass
        );
        let smooth = show.moving() || motion.moving() || glowing || dragging || bar_lit.moving() || bar_held.moving();
        let animating = song.playing || smooth;
        if hz_at.elapsed() >= Duration::from_secs(2) {
            hz = refresh_rate();
            hz_at = now;
        }
        let mut synced = false;
        let mut shown_on: Option<String> = None;
        if cfg.on_screen {
            if screen.is_none() {
                screen = screen::Screen::new().ok();
            }
            let m = screen::monitor();
            let scale = m.scale * factor(&cfg.size);
            let mut o = Opts { pose: motion.pose, glow, size, marquee, bar, ..opts(&cfg, art.as_ref()) };
            if island_on {
                o.frame = hover_frame(&cfg, o.style);
            }
            // Card: Kyrie. What is behind the card, read about twice a second where it last showed,
            // so its text gets only the shadow that backdrop needs.
            if o.style == Style::Card {
                let placed = on_screen.as_ref().and_then(|s| s.placed);
                if let Some((x, y, _)) = placed.filter(|_| behind.0.is_none_or(|t| t.elapsed() >= Duration::from_millis(500))) {
                    let px = |v: f32| (v * scale).round() as i32;
                    let areas = glass::regions(&o).map(|r| windows::Win32::Foundation::RECT { left: x + px(r.left), top: y + px(r.top), right: x + px(r.right), bottom: y + px(r.bottom) });
                    if let Some(seen) = backdrop::brightness(&areas) {
                        for (level, seen) in behind.1.iter_mut().zip(seen) {
                            *level = backdrop::settle(*level, seen);
                        }
                    }
                    behind.0 = Some(now);
                }
                o.backdrop = behind.1;
            }
            let key = format!(
                "{base}|{scale}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
                ((o.bar.lit * 1000.0).round() as i32, (o.bar.held * 1000.0).round() as i32),
                o.pose,
                o.frame,
                o.glow.map(|g| (g * 1000.0).round() as i32),
                o.size.map(|g| (g * 1000.0).round() as i32),
                o.backdrop.map(|b| (b * 100.0).round() as i32)
            );
            let sliding = screen_paint.as_ref().is_some_and(|r| r.scrolling(&song, &o, scale));
            scrolling |= sliding;
            if song.playing || sliding || on_screen.as_ref().is_none_or(|s| s.key != key) {
                if screen_paint.is_none() {
                    screen_paint = Renderer::new();
                }
                if let Some(p) = screen_paint.as_mut().and_then(|r| r.render(&key, &song, art.as_ref(), &o, scale, levels)) {
                    on_screen = Some(Shown { key, pixels: Arc::new(p), placed: None });
                }
            }
            if let (Some(s), Some(shown)) = (screen.as_mut(), on_screen.as_mut()) {
                shown_on = Some(m.device.clone());
                let at = if island_on { window_at(&cfg, o.layout(), &m, scale, e) } else { screen_point(&cfg, o.style, &m, &shown.pixels, e) };
                area = island_on.then(|| (at, o.layout(), scale));
                let placed = Some((at.x, at.y, (e.clamp(0.0, 1.0) * 255.0).round() as u8));
                if shown.placed != placed && s.show(&shown.pixels, at, e).is_ok() {
                    shown.placed = placed;
                }
                synced = true;
            }
        } else if let Some(s) = screen.as_mut() {
            s.hide();
            on_screen = None;
            area = None;
        }
        if let Some(s) = screen.as_ref() {
            s.pump();
        }
        if capture.0.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            capture = (Some(now), session_view(app));
        }
        let doubled = matches!((&shown_on, &capture.1), (Some(a), Some((_, Some(b)))) if a == b);
        if cfg.in_clips && doubled {
            if clip_set {
                set_clip(app, None);
                clip_set = false;
            }
        } else if cfg.in_clips {
            if let Some((h, _)) = capture.1.clone() {
                let scale = h as f32 / 1080.0 * factor(&cfg.size);
                let key = format!("{base}|{scale}");
                let sliding = clip_paint.as_ref().is_some_and(|r| r.scrolling(&song, &o, scale));
                scrolling |= sliding;
                if song.playing || sliding || in_clip.as_ref().is_none_or(|(k, _)| *k != key) {
                    if clip_paint.is_none() {
                        clip_paint = Renderer::new();
                    }
                    if let Some(p) = clip_paint.as_mut().and_then(|r| r.render(&key, &song, art.as_ref(), &o, scale, levels)) {
                        let image = Arc::new(OverlayImage {
                            pixels: p.data,
                            width: p.width,
                            height: p.height,
                            version: VERSION.fetch_add(1, Relaxed),
                            mips: false,
                        });
                        in_clip = Some((key, image));
                    }
                }
                if let Some((_, image)) = in_clip.as_ref() {
                    set_clip(app, Some(clip_overlay(&cfg, o.style, image.clone(), e)));
                    clip_set = true;
                }
            }
        } else if clip_set {
            set_clip(app, None);
            clip_set = false;
        }
        pace(&mut last_frame, synced, animating || scrolling, smooth, island_on && e > 0.0, hz);
    }
}

fn session_view(app: &AppHandle) -> Option<(u32, Option<String>)> {
    let state = app.try_state::<AppState>()?;
    state.controller.session_view()
}

fn set_clip(app: &AppHandle, overlay: Option<Overlay>) {
    if let Some(state) = app.try_state::<AppState>() {
        state.controller.set_overlay(overlay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island::Pose;
    use windows::Win32::Foundation::RECT;

    fn cfg(style: &str, position: &str) -> Config {
        Config { style: style.into(), position: position.into(), ..Config::default() }
    }

    fn image() -> Arc<OverlayImage> {
        Arc::new(OverlayImage { pixels: vec![0; 16], width: 2, height: 2, version: 1, mips: false })
    }

    #[test]
    fn the_notch_hangs_from_the_top_edge_and_slides_down() {
        let c = cfg("notch", "bottom-right");
        let shown = clip_overlay(&c, Style::Notch, image(), 1.0);
        assert_eq!((shown.y, shown.anchor.1), (0.0, 0.0));
        assert_eq!((shown.x, shown.anchor.0), (0.982, 1.0));
        let coming = clip_overlay(&c, Style::Notch, image(), 0.0);
        assert!(coming.y < 0.0 && coming.alpha == 0.0);
    }

    #[test]
    fn cards_sit_in_the_chosen_corner() {
        let o = clip_overlay(&cfg("card", "bottom-left"), Style::Card, image(), 1.0);
        assert_eq!((o.x, o.anchor), (0.018, (0.0, 1.0)));
        assert!((o.y - 0.97).abs() < 1e-6);
        let big = clip_overlay(&Config { size: "large".into(), ..cfg("card", "top") }, Style::Card, image(), 1.0);
        assert!(big.height > o.height);
    }

    #[test]
    fn dragged_overlays_stay_inside_the_frame() {
        let c = Config { x: 1.0, y: 1.0, ..cfg("card", "custom") };
        let o = clip_overlay(&c, Style::Card, image(), 1.0);
        assert_eq!((o.x, o.y, o.anchor), (1.0, 1.0, (1.0, 1.0)));
        let coming = clip_overlay(&c, Style::Card, image(), 0.0);
        assert!(coming.y > 1.0);
        let wild = Config { x: 7.0, y: -3.0, ..cfg("pill", "custom") };
        let o = clip_overlay(&wild, Style::Pill, image(), 1.0);
        assert_eq!((o.x, o.y), (1.0, 0.0));
        let notch = Config { x: 0.25, y: 0.8, ..cfg("notch", "custom") };
        let o = clip_overlay(&notch, Style::Notch, image(), 1.0);
        assert_eq!((o.x, o.y, o.anchor), (0.25, 0.0, (0.25, 0.0)));
        let m = screen::Monitor { rect: RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, scale: 1.0, device: String::new() };
        let p = Pixels { data: vec![], width: 380, height: 96 };
        let at = screen_point(&Config { x: 0.5, y: 1.0, ..cfg("card", "custom") }, Style::Card, &m, &p, 1.0);
        assert_eq!((at.x, at.y), (770, 984));
    }

    #[test]
    fn open_overlays_stay_on_screen_in_every_corner() {
        let m = screen::Monitor { rect: RECT { left: -1920, top: 0, right: 0, bottom: 1080 }, scale: 1.25, device: String::new() };
        let r = m.rect;
        let mut places: Vec<Config> = ["top-left", "top", "top-right", "bottom-left", "bottom", "bottom-right"].into_iter().map(|p| cfg("", p)).collect();
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.97, 0.52), (0.5, 0.49)] {
            places.push(Config { x, y, ..cfg("", "custom") });
        }
        for style in [Style::Pill, Style::Notch, Style::Card] {
            for place in &places {
                for (size, progress) in [("small", true), ("medium", false), ("large", true)] {
                    let c = Config { style: format!("{style:?}").to_lowercase(), size: size.into(), progress, ..place.clone() };
                    let scale = m.scale * factor(&c.size);
                    let layout = Layout::new(style, hover_frame(&c, style));
                    let at = window_at(&c, layout, &m, scale, 1.0);
                    let px = |v: f32| v * scale;
                    for pose in [Pose::CLOSED, Pose::even(0.5), Pose::OPEN] {
                        let s = layout.shape(pose);
                        let (l, t, rt, b) = (at.x as f32 + px(s.l), at.y as f32 + px(s.t), at.x as f32 + px(s.r), at.y as f32 + px(s.b));
                        let what = format!("{style:?} at {} ({}, {}) {size} {pose:?}", c.position, c.x, c.y);
                        assert!(l >= r.left as f32 - 1.0 && rt <= r.right as f32 + 1.0, "{what}: {l}..{rt} wide");
                        assert!(t >= r.top as f32 - 1.0 && b <= r.bottom as f32 + 1.0, "{what}: {t}..{b} tall");
                    }
                    // The closed overlay sits exactly where it would if it never opened.
                    let closed = layout.spot();
                    let spot = Pixels { data: vec![], width: (px(closed.r - closed.l)).ceil() as u32, height: (px(closed.b - closed.t)).ceil() as u32 };
                    let want = screen_point(&c, style, &m, &spot, 1.0);
                    assert!((at.x + px(closed.l).round() as i32 - want.x).abs() <= 1 && (at.y + px(closed.t).round() as i32 - want.y).abs() <= 1);
                    if style == Style::Notch {
                        assert_eq!(at.y, r.top, "the notch hangs from the top edge");
                    }
                }
            }
        }
    }

    #[test]
    fn a_jump_is_shown_until_the_player_reports_it() {
        let song = card::sample();
        let mut d = Scrub { song: song.key(), at: 0.5, sent: None };
        assert!(d.dragging());
        assert_eq!(d.position(&song), 106.0);
        assert!(!d.settled(&song, false), "reports never pull a bar that is being dragged");
        d.sent = Some(Instant::now());
        assert!(!d.settled(&song, false), "the old position does not pull the bar back");
        assert!(d.settled(&Song { position: 106.4, ..song.clone() }, false), "the player reached it");
        assert!(d.settled(&song, true), "a refusal lets the bar go back at once");
        assert!(d.settled(&Song { title: "Other".into(), ..song.clone() }, false), "a new song");
        d.sent = Some(Instant::now() - SEEK_WAIT - Duration::from_millis(1));
        assert!(d.settled(&song, false), "taking too long");
        // While it plays it moves on from where it was let go; paused, it stays.
        d.sent = Some(Instant::now() - Duration::from_secs(1));
        assert!((d.position(&song) - 107.0).abs() < 0.05);
        assert_eq!(d.position(&Song { playing: false, ..song.clone() }), 106.0);
    }

    #[test]
    fn custom_colors_parse() {
        assert_eq!(hex("#ff0000"), Some([1.0, 0.0, 0.0]));
        assert_eq!(hex("nope"), None);
    }
}
