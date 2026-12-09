use super::island::Action;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub app: String,
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    /// Whether the player takes a press on previous, either to go back or to restart the song.
    pub can_previous: bool,
    pub can_next: bool,
    /// Whether the player lets the song be moved to another point. Some turn this off, for example
    /// Apple Music while shuffling a playlist; the island then shows its bar dimmed and ignores it.
    pub can_seek: bool,
}

impl Song {
    pub fn key(&self) -> (String, String, String) {
        (self.app.clone(), self.title.clone(), self.artist.clone())
    }

    /// Whether the player takes this button right now. Some players turn previous off, for
    /// example Apple Music while shuffling; the island then shows it dimmed instead of ignoring presses.
    pub fn can(&self, action: Action) -> bool {
        match action {
            Action::Previous => self.can_previous,
            Action::Toggle => true,
            Action::Next => self.can_next,
        }
    }
}

#[derive(Clone)]
pub struct Art {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub color: [f32; 3],
}

const MUSIC: &[(&str, &str)] = &[
    ("spotify", "Spotify"),
    ("applemusic", "Apple Music"),
    ("itunes", "iTunes"),
    ("tidal", "TIDAL"),
    ("deezer", "Deezer"),
    ("amazonmusic", "Amazon Music"),
    ("amazon music", "Amazon Music"),
    ("youtube music", "YouTube Music"),
    ("youtubemusic", "YouTube Music"),
    ("soundcloud", "SoundCloud"),
    ("zunemusic", "Media Player"),
    ("foobar2000", "foobar2000"),
    ("musicbee", "MusicBee"),
    ("cider", "Cider"),
    ("plexamp", "Plexamp"),
    ("winamp", "Winamp"),
    ("aimp", "AIMP"),
];

const BROWSERS: &[&str] = &["chrome", "msedge", "firefox", "308046b0af4a39cb", "opera", "brave", "vivaldi", "arc"];

pub fn label(aumid: &str) -> String {
    let low = aumid.to_lowercase();
    if let Some((_, name)) = MUSIC.iter().find(|(k, _)| low.contains(k)) {
        return name.to_string();
    }
    if is_browser(aumid) {
        return "Browser".into();
    }
    let base = aumid.split('!').next_back().unwrap_or(aumid);
    base.trim_end_matches(".exe").trim_end_matches(".EXE").to_string()
}

pub fn is_browser(aumid: &str) -> bool {
    let low = aumid.to_lowercase();
    BROWSERS.iter().any(|b| low.contains(b))
}

fn ticks_now() -> i64 {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    d.as_nanos() as i64 / 100 + 116_444_736_000_000_000
}

pub struct Reader {
    manager: Option<Manager>,
    tried: Option<Instant>,
    last: Option<String>,
}

/// Which buttons the player takes now: previous, next, and moving within the song.
fn buttons(session: &Session) -> (bool, bool, bool) {
    let Ok(c) = session.GetPlaybackInfo().and_then(|i| i.Controls()) else {
        // A player that does not say is given the benefit of the doubt.
        return (true, true, false);
    };
    (
        c.IsPreviousEnabled().unwrap_or(true),
        c.IsNextEnabled().unwrap_or(true),
        c.IsPlaybackPositionEnabled().unwrap_or(false),
    )
}

/// How long a player may take to answer a button press.
const ANSWER: std::time::Duration = std::time::Duration::from_secs(2);

/// Waits for the player's answer to a request, which is whether it took it. The request must be
/// kept until the player answers: dropping it early cancels it, and the player never sees it.
macro_rules! answer {
    ($op:expr) => {{
        match $op {
            Err(_) => false,
            Ok(op) => {
                let start = Instant::now();
                loop {
                    match op.Status().map(|s| s.0) {
                        // Started: still waiting on the player.
                        Ok(0) if start.elapsed() < ANSWER => std::thread::sleep(std::time::Duration::from_millis(5)),
                        // Completed.
                        Ok(1) => break op.GetResults().unwrap_or(false),
                        _ => break false,
                    }
                }
            }
        }
    }};
}

/// Moves the song to `fraction` of the way through, measured on the player's own timeline and
/// kept inside the range it allows, and waits for its answer.
pub fn seek(session: &Session, fraction: f64) -> bool {
    let (_, _, allowed) = buttons(session);
    let Ok(t) = session.GetTimelineProperties() else { return false };
    let ticks = |d: windows::core::Result<windows::Foundation::TimeSpan>| d.map(|d| d.Duration).unwrap_or(0);
    let (start, end) = (ticks(t.StartTime()), ticks(t.EndTime()));
    if !allowed || end <= start {
        return false;
    }
    let mut at = start + ((end - start) as f64 * fraction.clamp(0.0, 1.0)) as i64;
    let (lo, hi) = (ticks(t.MinSeekTime()), ticks(t.MaxSeekTime()));
    if hi > lo {
        at = at.clamp(lo, hi);
    }
    answer!(session.TryChangePlaybackPositionAsync(at))
}

/// Sends a button press to the player and waits for its answer, which is whether it took it.
pub fn control(session: &Session, action: Action) -> bool {
    let (previous, _, seek) = buttons(session);
    answer!(match action {
        Action::Previous if !previous && seek => session.TryChangePlaybackPositionAsync(0),
        Action::Previous => session.TrySkipPreviousAsync(),
        Action::Toggle => session.TryTogglePlayPauseAsync(),
        Action::Next => session.TrySkipNextAsync(),
    })
}

impl Reader {
    pub fn new() -> Self {
        Self { manager: None, tried: None, last: None }
    }

    fn manager(&mut self) -> Option<Manager> {
        if self.manager.is_none() && self.tried.is_none_or(|t| t.elapsed().as_secs() > 30) {
            self.tried = Some(Instant::now());
            self.manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
        }
        self.manager.clone()
    }

    fn pick(&mut self, browsers: bool) -> Option<Session> {
        let manager = self.manager()?;
        let sessions = manager.GetSessions().ok()?;
        let mut fallback = None;
        for s in sessions {
            let Ok(id) = s.SourceAppUserModelId() else { continue };
            if !browsers && is_browser(&id.to_string()) {
                continue;
            }
            let playing = s
                .GetPlaybackInfo()
                .and_then(|i| i.PlaybackStatus())
                .is_ok_and(|st| st == Status::Playing);
            if playing {
                return Some(s);
            }
            // With everything paused, stay on the player that was showing.
            if fallback.is_none() || self.last.as_deref() == Some(id.to_string().as_str()) {
                fallback = Some(s);
            }
        }
        fallback
    }

    pub fn current(&mut self, browsers: bool) -> Option<(Song, Session)> {
        let session = self.pick(browsers)?;
        let source = session.SourceAppUserModelId().ok()?.to_string();
        let app = label(&source);
        self.last = Some(source.clone());
        let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let title = props.Title().map(|t| t.to_string()).unwrap_or_default();
        if title.trim().is_empty() {
            return None;
        }
        let (artist, album) = split_artist(
            props.Artist().map(|t| t.to_string()).unwrap_or_default(),
            props.AlbumTitle().map(|t| t.to_string()).unwrap_or_default(),
        );
        let playing = session
            .GetPlaybackInfo()
            .and_then(|i| i.PlaybackStatus())
            .is_ok_and(|st| st == Status::Playing);
        let (mut position, mut duration) = (0.0, 0.0);
        if let Ok(t) = session.GetTimelineProperties() {
            let pos = t.Position().map(|p| p.Duration).unwrap_or(0);
            let end = t.EndTime().map(|p| p.Duration).unwrap_or(0);
            let updated = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
            let since = if playing && updated > 0 { (ticks_now() - updated).max(0) } else { 0 };
            duration = end as f64 / 1e7;
            position = ((pos + since) as f64 / 1e7).min(duration.max(0.0));
        }
        let (previous, next, seek) = buttons(&session);
        let (can_previous, can_next) = (previous || seek, next);
        // Without a length there is nowhere on the bar to aim at.
        let can_seek = seek && duration >= 1.0;
        Some((Song { app, source, title, artist, album, playing, position, duration, can_previous, can_next, can_seek }, session))
    }
}

fn split_artist(artist: String, album: String) -> (String, String) {
    match artist.split_once(" — ") {
        Some((who, rest)) if !who.trim().is_empty() => {
            let album = if album.trim().is_empty() { rest.trim().to_string() } else { album };
            (who.trim().to_string(), album)
        }
        _ => (artist, album),
    }
}

pub fn art(session: &Session) -> Option<Art> {
    let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let thumb = props.Thumbnail().ok()?;
    let stream = thumb.OpenReadAsync().ok()?.join().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let (w, h) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    let side = w.min(h);
    let transform = BitmapTransform::new().ok()?;
    let target = 256u32;
    let k = target as f64 / side as f64;
    let (sw, sh) = (((w as f64) * k).round() as u32, ((h as f64) * k).round() as u32);
    transform.SetScaledWidth(sw).ok()?;
    transform.SetScaledHeight(sh).ok()?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant).ok()?;
    transform
        .SetBounds(windows::Graphics::Imaging::BitmapBounds {
            X: (sw - target.min(sw)) / 2,
            Y: (sh - target.min(sh)) / 2,
            Width: target.min(sw),
            Height: target.min(sh),
        })
        .ok()?;
    let data = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .join()
        .ok()?;
    let pixels = data.DetachPixelData().ok()?.to_vec();
    let (width, height) = (target.min(sw), target.min(sh));
    if pixels.len() < (width * height * 4) as usize {
        return None;
    }
    let color = dominant(&pixels);
    Some(Art { pixels, width, height, color })
}

pub fn dominant(bgra: &[u8]) -> [f32; 3] {
    let mut sum = [0f64; 3];
    let mut weight = 0f64;
    for px in bgra.as_chunks::<4>().0.iter().step_by(3) {
        let (b, g, r) = (px[0] as f64 / 255.0, px[1] as f64 / 255.0, px[2] as f64 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        let w = sat * sat * max * (1.0 - (max - 0.75).abs()).max(0.05);
        sum[0] += r * w;
        sum[1] += g * w;
        sum[2] += b * w;
        weight += w;
    }
    if weight < 1e-3 {
        return [0.42, 0.46, 0.56];
    }
    let c = sum.map(|v| v / weight);
    let max = c[0].max(c[1]).max(c[2]).max(1e-3);
    let lift = (0.85 / max).min(1.6);
    [(c[0] * lift).min(1.0) as f32, (c[1] * lift).min(1.0) as f32, (c[2] * lift).min(1.0) as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_pause_is_always_offered_and_skips_follow_the_player() {
        let song = Song {
            app: String::new(),
            source: String::new(),
            title: "x".into(),
            artist: String::new(),
            album: String::new(),
            playing: true,
            position: 0.0,
            duration: 0.0,
            can_previous: false,
            can_next: true,
            can_seek: false,
        };
        assert!(!song.can(Action::Previous) && song.can(Action::Toggle) && song.can(Action::Next));
        let song = Song { can_previous: true, can_next: false, ..song };
        assert!(song.can(Action::Previous) && !song.can(Action::Next));
    }

    #[test]
    fn sources_get_friendly_names() {
        assert_eq!(label("Spotify.exe"), "Spotify");
        assert_eq!(label("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(label("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"), "Apple Music");
        assert_eq!(label("TIDAL.exe"), "TIDAL");
        assert_eq!(label("MSEdge"), "Browser");
        assert!(is_browser("308046B0AF4A39CB"));
        assert!(!is_browser("Spotify.exe"));
    }

    #[test]
    fn packed_artist_and_album_are_split() {
        let (a, b) = split_artist("Lil Durk — 7220 (Deluxe)".into(), String::new());
        assert_eq!((a.as_str(), b.as_str()), ("Lil Durk", "7220 (Deluxe)"));
        let (a, b) = split_artist("Lil Durk — 7220".into(), "7220 (Deluxe)".into());
        assert_eq!((a.as_str(), b.as_str()), ("Lil Durk", "7220 (Deluxe)"));
        let (a, _) = split_artist("Daft Punk".into(), String::new());
        assert_eq!(a, "Daft Punk");
    }

    #[test]
    fn album_color_follows_the_strongest_color() {
        let red: Vec<u8> = (0..300).flat_map(|_| [30u8, 30, 200, 255]).collect();
        let c = dominant(&red);
        assert!(c[0] > c[1] * 2.0 && c[0] > c[2] * 2.0, "{c:?}");
        let gray: Vec<u8> = (0..300).flat_map(|_| [128u8, 128, 128, 255]).collect();
        assert_eq!(dominant(&gray), [0.42, 0.46, 0.56]);
    }
}
