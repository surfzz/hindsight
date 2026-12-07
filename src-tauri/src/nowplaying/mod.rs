mod card;
mod media;
mod screen;

use crate::state::AppState;
use card::{Opts, Pixels, Style};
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
    Opts {
        style: Style::parse(&cfg.style),
        art: cfg.art,
        progress: cfg.progress,
        tint,
    }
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

pub fn clip_overlay(cfg: &Config, style: Style, image: Arc<OverlayImage>, ease: f32) -> Overlay {
    let (vertical, horizontal) = position(cfg, style);
    let height = style.size().1 / 1080.0 * factor(&cfg.size);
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
    Overlay { image, x, y, anchor: (ax, ay), height, alpha: ease }
}

fn screen_point(cfg: &Config, style: Style, m: &screen::Monitor, p: &Pixels, ease: f32) -> POINT {
    let (vertical, horizontal) = position(cfg, style);
    let r = m.rect;
    let margin = (20.0 * m.scale) as i32;
    let (w, h) = (p.width as i32, p.height as i32);
    let x = match horizontal {
        "left" => r.left + margin,
        "right" => r.right - w - margin,
        _ => r.left + (r.right - r.left - w) / 2,
    };
    let notch = style == Style::Notch;
    let slide = ((1.0 - ease) * h as f32 * if notch { 1.0 } else { 0.6 }) as i32;
    let y = if vertical == "bottom" {
        r.bottom - h - margin + slide
    } else if notch {
        r.top - slide
    } else {
        r.top + margin - slide
    };
    POINT { x, y }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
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
    for px in p.data.chunks_exact(4) {
        let a = px[3] as u32;
        let un = |v: u8| if a == 0 { 0 } else { ((v as u32 * 255 + a / 2) / a).min(255) as u8 };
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

struct Shown {
    key: String,
    pixels: Arc<Pixels>,
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new().name("now-playing".into()).spawn(move || {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        run(&app);
    });
}

fn run(app: &AppHandle) {
    let mut reader = media::Reader::new();
    let mut screen: Option<screen::Screen> = None;
    let mut polled: Option<Instant> = None;
    let mut song_key: Option<(String, String, String)> = None;
    let mut announced: Option<(String, String, String)> = None;
    let mut shown_at = Instant::now() - Duration::from_secs(3600);
    let mut paused_at: Option<Instant> = None;
    let mut level = 0.0f32;
    let mut beat = 0.0f32;
    let mut last = Instant::now();
    let mut on_screen: Option<Shown> = None;
    let mut in_clip: Option<(String, Arc<OverlayImage>)> = None;
    let mut clip_set = false;
    loop {
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.25);
        last = now;
        let cfg = CONFIG.lock().clone().unwrap_or_default();
        if !cfg.enabled {
            if let Some(s) = screen.as_mut() {
                s.hide();
                s.pump();
            }
            if clip_set {
                set_clip(app, None);
                clip_set = false;
            }
            level = 0.0;
            *NOW.lock() = None;
            song_key = None;
            announced = None;
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        if polled.is_none_or(|t| t.elapsed() >= Duration::from_millis(1000)) {
            polled = Some(now);
            match reader.current(cfg.browsers) {
                Some((song, session)) => {
                    let key = song.key();
                    let changed = song_key.as_ref() != Some(&key);
                    let art = if changed {
                        media::art(&session)
                    } else {
                        NOW.lock().as_ref().and_then(|(_, a)| a.clone())
                    };
                    if song.playing && announced.as_ref() != Some(&key) {
                        announced = Some(key.clone());
                        shown_at = now;
                    }
                    if changed {
                        song_key = Some(key);
                    }
                    paused_at = if song.playing { None } else { paused_at.or(Some(now)) };
                    *NOW.lock() = Some((song, art));
                }
                None => {
                    song_key = None;
                    announced = None;
                    *NOW.lock() = None;
                }
            }
        }
        let current = NOW.lock().clone();
        let visible = match &current {
            None => false,
            Some((song, _)) => {
                if cfg.show == "always" {
                    song.playing || paused_at.is_some_and(|t| t.elapsed() < Duration::from_secs(2))
                } else {
                    now.duration_since(shown_at) < Duration::from_secs(cfg.seconds.clamp(2, 60) as u64)
                }
            }
        };
        let step = dt / 0.38;
        level = if visible { (level + step).min(1.0) } else { (level - step).max(0.0) };
        let e = ease(level);
        let Some((song, art)) = current.filter(|_| level > 0.0) else {
            if let Some(s) = screen.as_mut() {
                s.hide();
                s.pump();
            }
            if clip_set {
                set_clip(app, None);
                clip_set = false;
            }
            on_screen = None;
            std::thread::sleep(Duration::from_millis(if visible { 33 } else { 200 }));
            continue;
        };
        if song.playing {
            beat += dt;
        }
        let o = opts(&cfg, art.as_ref());
        let frame = if song.playing { (beat * 14.0) as u64 } else { 0 };
        let base = format!(
            "{:?}|{}|{}|{}|{}|{}|{:?}|{}|{}",
            song.key(),
            song.playing,
            song.position as u64,
            cfg.style,
            cfg.art,
            cfg.progress,
            o.tint.map(|v| (v * 255.0) as u8),
            frame,
            cfg.size
        );
        if cfg.on_screen {
            if screen.is_none() {
                screen = screen::Screen::new().ok();
            }
            let m = screen::monitor();
            let scale = m.scale * factor(&cfg.size);
            let key = format!("{base}|{scale}");
            if on_screen.as_ref().is_none_or(|s| s.key != key) {
                if let Some(p) = card::render(&song, art.as_ref(), &o, scale, beat) {
                    on_screen = Some(Shown { key, pixels: Arc::new(p) });
                }
            }
            if let (Some(s), Some(shown)) = (screen.as_mut(), on_screen.as_ref()) {
                let at = screen_point(&cfg, o.style, &m, &shown.pixels, e);
                let _ = s.show(&shown.pixels, at, e);
            }
        } else if let Some(s) = screen.as_mut() {
            s.hide();
        }
        if let Some(s) = screen.as_ref() {
            s.pump();
        }
        if cfg.in_clips {
            let height = clip_height(app);
            if let Some(h) = height {
                let scale = h as f32 / 1080.0 * factor(&cfg.size);
                let key = format!("{base}|{scale}");
                if in_clip.as_ref().is_none_or(|(k, _)| *k != key) {
                    if let Some(p) = card::render(&song, art.as_ref(), &o, scale, beat) {
                        let image = Arc::new(OverlayImage {
                            pixels: p.data,
                            width: p.width,
                            height: p.height,
                            version: VERSION.fetch_add(1, Relaxed),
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
        std::thread::sleep(Duration::from_millis(33));
    }
}

fn clip_height(app: &AppHandle) -> Option<u32> {
    let state = app.try_state::<AppState>()?;
    state.controller.status().session.map(|s| s.height)
}

fn set_clip(app: &AppHandle, overlay: Option<Overlay>) {
    if let Some(state) = app.try_state::<AppState>() {
        state.controller.set_overlay(overlay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(style: &str, position: &str) -> Config {
        Config { style: style.into(), position: position.into(), ..Config::default() }
    }

    fn image() -> Arc<OverlayImage> {
        Arc::new(OverlayImage { pixels: vec![0; 16], width: 2, height: 2, version: 1 })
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
    fn custom_colors_parse() {
        assert_eq!(hex("#ff0000"), Some([1.0, 0.0, 0.0]));
        assert_eq!(hex("nope"), None);
    }
}
