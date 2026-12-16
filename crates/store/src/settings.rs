use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    #[serde(default)]
    pub version: u32,
    pub general: General,
    pub recording: Recording,
    pub audio: Audio,
    pub hotkeys: Hotkeys,
    pub storage: Storage,
    #[serde(default)]
    pub now_playing: NowPlaying,
    #[serde(default)]
    pub input_overlay: InputOverlay,
    #[serde(default)]
    pub proof: Proof,
    pub onboarded: bool,
    /// The last version whose "What's new" the user has seen. Empty for settings from
    /// 1.2.36 and earlier, so people who update from those see it once too.
    #[serde(default)]
    pub seen_version: String,
}

/// The input overlay: the keys and mouse the user chose, drawn into clips and recordings.
/// Only these keys are ever read, and nothing pressed is stored anywhere.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InputOverlay {
    pub enabled: bool,
    /// "full", "wasd", "fps", "obby" or "custom" once the user changes the keys.
    pub preset: String,
    pub keys: Vec<InputKey>,
    /// Left, right and middle buttons and the wheel.
    pub mouse: bool,
    /// A wide pad beside the mouse buttons that shows mouse movement.
    pub movement: bool,
    /// A short fading trail in the pad as the mouse moves.
    pub trail: bool,
    /// How far the mouse has moved this session, in the pad's corner.
    pub distance: bool,
    /// The mouse's DPI, so the distance can be worked out from its counts.
    pub dpi: u32,
    /// Clicks per second for the left and right button, in their pills.
    pub cps: bool,
    /// The colour keys and buttons light up in, as "#rrggbb", or empty for the theme's accent.
    pub key_color: String,
    /// The trail's colour, as "#rrggbb", or empty for the theme's text colour.
    pub trail_color: String,
    /// "bottom-left", "bottom-right", "top-left", "top-right" or "custom" with `x` and `y`.
    pub position: String,
    pub x: f32,
    pub y: f32,
    /// Percent of the normal size, 50 to 200.
    pub size: u32,
    /// Percent, 20 to 100.
    pub opacity: u32,
}

/// Proof mode: while on, the input overlay shows every gameplay key, the mouse with clicks per
/// second and movement, and a date and time stamp, all drawn into clips and recordings. Keys
/// only count while the game is in front, and typing in a chat hides them. Nothing pressed is
/// stored anywhere beyond the video itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Proof {
    pub enabled: bool,
    /// Hide keys if 4+ distinct outside keys are tapped one by one in a quick burst (for
    /// click-opened chat). Off by default so pressing or holding many keys never hides gameplay.
    pub click_chat_guard: bool,
}

/// One key on the overlay, placed on a grid of key widths. `code` follows the browser's
/// `KeyboardEvent.code`, like "KeyW", "Space" or "ShiftLeft".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InputKey {
    pub code: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

impl Default for InputKey {
    fn default() -> Self {
        Self { code: String::new(), x: 0.0, y: 0.0, w: 1.0 }
    }
}

impl InputKey {
    pub fn new(code: &str, x: f32, y: f32, w: f32) -> Self {
        Self { code: code.into(), x, y, w }
    }

    /// The left hand of a keyboard, staggered like the real thing: 1 to 4, Tab to R, Shift to F,
    /// then Ctrl, Alt and Space.
    pub fn full() -> Vec<Self> {
        let k = Self::new;
        vec![
            k("Digit1", 1.0, 0.0, 1.0),
            k("Digit2", 2.0, 0.0, 1.0),
            k("Digit3", 3.0, 0.0, 1.0),
            k("Digit4", 4.0, 0.0, 1.0),
            k("Tab", 0.0, 1.0, 1.5),
            k("KeyQ", 1.5, 1.0, 1.0),
            k("KeyW", 2.5, 1.0, 1.0),
            k("KeyE", 3.5, 1.0, 1.0),
            k("KeyR", 4.5, 1.0, 1.0),
            k("ShiftLeft", 0.0, 2.0, 1.75),
            k("KeyA", 1.75, 2.0, 1.0),
            k("KeyS", 2.75, 2.0, 1.0),
            k("KeyD", 3.75, 2.0, 1.0),
            k("KeyF", 4.75, 2.0, 1.0),
            k("ControlLeft", 0.0, 3.0, 1.25),
            k("AltLeft", 1.25, 3.0, 1.25),
            k("Space", 2.5, 3.0, 3.25),
        ]
    }
}

impl Default for InputOverlay {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: "full".into(),
            keys: InputKey::full(),
            mouse: true,
            movement: true,
            trail: true,
            distance: true,
            dpi: 800,
            cps: true,
            key_color: String::new(),
            trail_color: String::new(),
            position: "bottom-left".into(),
            x: 0.03,
            y: 0.9,
            size: 100,
            opacity: 90,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NowPlaying {
    pub enabled: bool,
    pub on_screen: bool,
    pub in_clips: bool,
    pub show: String,
    pub seconds: u32,
    pub style: String,
    pub position: String,
    pub x: f32,
    pub y: f32,
    pub size: String,
    pub color: String,
    pub custom_color: String,
    pub art: bool,
    pub progress: bool,
    pub browsers: bool,
    /// How see-through the Glass card is, from 0 (nearly solid) to 100 (clearest).
    #[serde(default = "glass_default")]
    pub glass: u32,
}

fn glass_default() -> u32 {
    70
}

impl Default for NowPlaying {
    fn default() -> Self {
        Self {
            enabled: false,
            on_screen: true,
            in_clips: true,
            show: "change".into(),
            seconds: 6,
            style: "notch".into(),
            position: "top".into(),
            x: 0.5,
            y: 0.0,
            size: "medium".into(),
            color: "album".into(),
            custom_color: "#4c7dff".into(),
            art: true,
            progress: true,
            browsers: false,
            glass: glass_default(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            general: General::default(),
            recording: Recording::default(),
            audio: Audio::default(),
            hotkeys: Hotkeys::default(),
            storage: Storage::default(),
            now_playing: NowPlaying::default(),
            input_overlay: InputOverlay::default(),
            proof: Proof::default(),
            onboarded: false,
            seen_version: String::new(),
        }
    }
}

impl Settings {
    /// Shortest and longest replay a user can pick, in whole seconds.
    pub const REPLAY_SECONDS: std::ops::RangeInclusive<u32> = 5..=600;

    /// Keeps values that come from the window or an old file inside safe limits.
    pub fn sanitized(mut self) -> Self {
        let r = Self::REPLAY_SECONDS;
        self.recording.replay_seconds = self.recording.replay_seconds.clamp(*r.start(), *r.end());
        if !LAYOUTS.contains(&self.general.layout.as_str()) {
            self.general.layout = "classic".into();
        }
        self
    }

    pub fn upgraded(mut self) -> Self {
        if self.version < 1 {
            if self.storage.buffer_storage == "memory" {
                self.storage.buffer_storage = "auto".into();
            }
        }
        if self.version < 2 && !self.audio.separate_tracks {
            self.audio.tracks = "mix".into();
        }
        self.version = VERSION;
        self.sanitized()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct General {
    pub launch_on_startup: bool,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub theme: String,
    pub accent: String,
    pub sound_on_clip: bool,
    pub sound_volume: u32,
    pub overlay_on_clip: bool,
    pub show_performance: bool,
    pub gradient_from: String,
    pub gradient_to: String,
    pub gradient_angle: u32,
    /// How the window is laid out (Settings > Layouts). "classic" is the original look.
    pub layout: String,
    /// Whether a layout other than Classic uses its own colours instead of the theme and accent.
    pub layout_colors: bool,
}

/// The layouts the window knows. Anything else, such as one removed in 1.2.48 or one from a newer
/// version, falls back to Classic.
pub const LAYOUTS: [&str; 2] = ["classic", "cutroom"];

impl General {
    /// The layout whose own colours are in use, if any: not Classic and with its colours turned on.
    pub fn layout_palette(&self) -> Option<&str> {
        (self.layout != "classic" && self.layout_colors && LAYOUTS.contains(&self.layout.as_str()))
            .then_some(self.layout.as_str())
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            launch_on_startup: false,
            start_minimized: true,
            close_to_tray: true,
            theme: "charcoal".into(),
            accent: "blue".into(),
            sound_on_clip: true,
            sound_volume: 50,
            overlay_on_clip: true,
            show_performance: false,
            gradient_from: "#2a1b6e".into(),
            gradient_to: "#0f6a8c".into(),
            gradient_angle: 135,
            layout: "classic".into(),
            layout_colors: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureMode {
    #[default]
    Auto,
    Monitor,
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    Performance,
    #[default]
    Balanced,
    Quality,
    Custom,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowChoice {
    pub exe: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Recording {
    pub background_capture: bool,
    pub mode: CaptureMode,
    pub monitor: Option<String>,
    pub window: Option<WindowChoice>,
    pub replay_seconds: u32,
    pub fresh_clips: bool,
    pub preset: Preset,
    pub resolution: u32,
    pub fps: u32,
    pub codec: String,
    pub encoder: String,
    pub auto_bitrate: bool,
    pub bitrate_kbps: u32,
    pub quality_vs_speed: u32,
    pub method: String,
    pub cursor: bool,
    pub game_colors: Vec<GameColor>,
    /// A picture of the user's own, burned into every new clip and recording.
    pub picture: Picture,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Picture {
    pub enabled: bool,
    pub path: String,
    /// "top-left", "top-right", "bottom-left", "bottom-right" or "custom".
    pub position: String,
    /// Used when `position` is "custom": 0 to 1 across and down the video.
    pub x: f32,
    pub y: f32,
    /// Width as a percentage of the video's width.
    pub size: f32,
    /// 0 to 1.
    pub opacity: f32,
    /// Room from the edges as a percentage of the video's width.
    pub margin: f32,
}

impl Default for Picture {
    fn default() -> Self {
        Self {
            enabled: false,
            path: String::new(),
            position: "bottom-right".into(),
            x: 0.5,
            y: 0.5,
            size: 12.0,
            opacity: 1.0,
            margin: 2.0,
        }
    }
}

impl Picture {
    /// Whether there is anything to draw.
    pub fn wanted(&self) -> bool {
        self.enabled && !self.path.trim().is_empty() && self.opacity > 0.002
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameColor {
    pub game: String,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub since: i64,
    /// The imported LUT (look) applied before the sliders: its id in the app's LUT folder,
    /// empty for none.
    pub lut: String,
    /// How much of the LUT shows, 0..=1.
    pub lut_strength: f32,
}

impl Default for GameColor {
    fn default() -> Self {
        Self {
            game: String::new(),
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            since: 0,
            lut: String::new(),
            lut_strength: 1.0,
        }
    }
}

impl Recording {
    pub fn color_for(&self, game: &str) -> Option<&GameColor> {
        let game = game.trim();
        self.game_colors
            .iter()
            .find(|c| !game.is_empty() && c.game.trim().eq_ignore_ascii_case(game))
    }
}

impl Default for Recording {
    fn default() -> Self {
        Self {
            background_capture: true,
            mode: CaptureMode::Auto,
            monitor: None,
            window: None,
            replay_seconds: 60,
            fresh_clips: true,
            preset: Preset::Balanced,
            resolution: 1440,
            fps: 60,
            codec: "h264".into(),
            encoder: "auto".into(),
            auto_bitrate: true,
            bitrate_kbps: 20_000,
            quality_vs_speed: 50,
            method: "auto".into(),
            cursor: true,
            game_colors: Vec::new(),
            picture: Picture::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Audio {
    pub desktop: bool,
    pub desktop_source: String,
    pub output_device: Option<String>,
    pub desktop_gain: f32,
    pub microphone: bool,
    pub mic_device: Option<String>,
    pub mic_gain: f32,
    pub tracks: String,
    #[serde(skip_serializing)]
    pub separate_tracks: bool,
    pub bitrate_kbps: u32,
    pub apps: Vec<AppRule>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppRule {
    pub exe: String,
    pub name: String,
    pub volume: u32,
    pub muted: bool,
    pub live: bool,
    pub before: Option<(u32, bool)>,
}

impl Default for AppRule {
    fn default() -> Self {
        Self {
            exe: String::new(),
            name: String::new(),
            volume: 100,
            muted: false,
            live: false,
            before: None,
        }
    }
}

impl Default for Audio {
    fn default() -> Self {
        Self {
            desktop: true,
            desktop_source: "system".into(),
            output_device: None,
            desktop_gain: 1.0,
            microphone: false,
            mic_device: None,
            mic_gain: 1.0,
            tracks: "all".into(),
            separate_tracks: true,
            bitrate_kbps: 192,
            apps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkeys {
    pub save_replay: String,
    pub toggle_recording: String,
    pub pause_recording: String,
    pub open_app: String,
    pub toggle_mic: String,
    /// Turns Proof mode on or off. Not set unless the user picks one.
    pub toggle_proof: String,
    /// A hotkey only works when exactly its keys are held, with no other keyboard key down.
    pub strict: bool,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            save_replay: "Alt+F8".into(),
            toggle_recording: "Alt+F7".into(),
            pause_recording: "Alt+F6".into(),
            open_app: "Alt+F12".into(),
            toggle_mic: "Alt+F11".into(),
            toggle_proof: String::new(),
            strict: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Storage {
    pub library_dir: String,
    pub max_gb: u32,
    pub auto_cleanup: bool,
    pub cleanup_days: u32,
    pub cleanup_recordings: bool,
    pub keep_favorites: bool,
    pub buffer_storage: String,
    pub buffer_max_mb: u32,
    pub shrink_after_days: u32,
}

impl Default for Storage {
    fn default() -> Self {
        Self {
            library_dir: String::new(),
            max_gb: 100,
            auto_cleanup: false,
            cleanup_days: 0,
            cleanup_recordings: false,
            keep_favorites: true,
            buffer_storage: "auto".into(),
            shrink_after_days: 0,
            buffer_max_mb: 1024,
        }
    }
}

impl Recording {
    pub fn bitrate_for(&self, width: u32, height: u32) -> u32 {
        if !self.auto_bitrate {
            return self.bitrate_kbps.clamp(1_000, 200_000);
        }
        let pixels = (width as f64 * height as f64) / (1920.0 * 1080.0);
        let rate = self.fps as f64 / 60.0;
        let factor = match self.preset {
            Preset::Performance => 0.75,
            Preset::Balanced => 1.0,
            Preset::Quality => 1.9,
            Preset::Custom => 1.0 + self.quality_vs_speed as f64 / 100.0 * 0.6,
        };
        let codec = if self.codec == "hevc" { 0.7 } else { 1.0 };
        let kbps = 18_000.0 * pixels.powf(0.8) * rate.powf(0.5) * factor * codec;
        ((kbps / 500.0).round() as u32 * 500).clamp(2_000, 150_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_files_still_load() {
        let s: Settings =
            serde_json::from_str(r#"{"recording":{"fps":120},"unknown":{"x":1}}"#).unwrap();
        assert_eq!(s.recording.fps, 120);
        assert_eq!(s.recording.replay_seconds, 60);
        assert!(!s.audio.microphone);
        assert_eq!(s.version, 0);
    }

    #[test]
    fn settings_from_before_layouts_keep_the_classic_look() {
        let s: Settings = serde_json::from_str(r#"{"general":{"theme":"slate"}}"#).unwrap();
        assert_eq!((s.general.layout.as_str(), s.general.layout_colors), ("classic", true));
        assert_eq!(s.general.layout_palette(), None);
        let odd: Settings = serde_json::from_str(r#"{"general":{"layout":"future"}}"#).unwrap();
        assert_eq!(odd.sanitized().general.layout, "classic");
        let mut cutroom: Settings = serde_json::from_str(r#"{"general":{"layout":"cutroom"}}"#).unwrap();
        assert_eq!(cutroom.general.layout_palette(), Some("cutroom"));
        cutroom.general.layout_colors = false;
        assert_eq!(cutroom.general.layout_palette(), None);
        let text = serde_json::to_string(&cutroom).unwrap();
        assert!(text.contains(r#""layout":"cutroom""#) && text.contains(r#""layoutColors":false"#), "{text}");
    }

    #[test]
    fn a_removed_layout_falls_back_to_classic() {
        for old in ["ember", "arena", "basecamp", "lobby", "contact", "reel"] {
            let json = format!(r#"{{"version":2,"general":{{"theme":"slate","accent":"teal","layout":"{old}","layoutColors":true}}}}"#);
            let s: Settings = serde_json::from_str(&json).unwrap();
            // Even before it is cleaned up, the old name never brings its colours back.
            assert_eq!(s.general.layout_palette(), None, "{old}");
            let s = s.upgraded();
            assert_eq!(s.general.layout, "classic", "{old}");
            assert_eq!((s.general.theme.as_str(), s.general.accent.as_str()), ("slate", "teal"), "{old}");
        }
    }

    #[test]
    fn settings_from_before_whats_new_have_seen_no_version() {
        let s: Settings = serde_json::from_str(r#"{"onboarded":true,"recording":{"fps":60}}"#).unwrap();
        assert_eq!(s.seen_version, "");
        let mut s = s;
        s.seen_version = "1.2.38".into();
        let text = serde_json::to_string(&s).unwrap();
        assert!(text.contains(r#""seenVersion":"1.2.38""#));
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.seen_version, "1.2.38");
    }

    #[test]
    fn game_colours_from_before_luts_load_with_no_look() {
        let old: Settings = serde_json::from_str(
            r#"{"recording":{"gameColors":[{"game":"Valorant","brightness":1.1,"contrast":1.0,"saturation":1.3,"since":5}]}}"#,
        )
        .unwrap();
        let c = old.recording.color_for("valorant").unwrap();
        assert_eq!((c.brightness, c.saturation, c.since), (1.1, 1.3, 5));
        assert_eq!((c.lut.as_str(), c.lut_strength), ("", 1.0));
        let mut c = c.clone();
        c.lut = "teal".into();
        c.lut_strength = 0.4;
        let text = serde_json::to_string(&c).unwrap();
        assert!(text.contains(r#""lut":"teal""#) && text.contains(r#""lutStrength":0.4"#), "{text}");
    }

    #[test]
    fn strict_keybinds_are_on_unless_turned_off() {
        assert!(Settings::default().hotkeys.strict);
        let old: Settings =
            serde_json::from_str(r#"{"hotkeys":{"saveReplay":"Ctrl+E","toggleRecording":"Alt+F7"}}"#).unwrap();
        assert!(old.hotkeys.strict);
        assert_eq!(old.hotkeys.save_replay, "Ctrl+E");
        let off: Settings = serde_json::from_str(r#"{"hotkeys":{"strict":false}}"#).unwrap();
        assert!(!off.hotkeys.strict);
        assert!(serde_json::to_string(&off).unwrap().contains(r#""strict":false"#));
    }

    #[test]
    fn custom_replay_lengths_are_kept_and_kept_in_range() {
        let load = |n: i64| -> u32 {
            let s: Settings =
                serde_json::from_str(&format!(r#"{{"recording":{{"replaySeconds":{n}}}}}"#)).unwrap();
            s.upgraded().recording.replay_seconds
        };
        assert_eq!(load(20), 20);
        assert_eq!(load(45), 45);
        assert_eq!(load(0), 5);
        assert_eq!(load(9999), 600);
        assert_eq!(Settings::default().sanitized().recording.replay_seconds, 60);
    }

    #[test]
    fn the_overlay_picture_starts_off_and_keeps_its_choices() {
        let s: Settings = serde_json::from_str(r#"{"recording":{"fps":60}}"#).unwrap();
        assert_eq!(s.recording.picture, Picture::default());
        assert!(!s.recording.picture.wanted());
        let s: Settings = serde_json::from_str(
            r#"{"recording":{"picture":{"enabled":true,"path":"C:\\logo.png","position":"top-left","size":20}}}"#,
        )
        .unwrap();
        let p = &s.recording.picture;
        assert!(p.wanted());
        assert_eq!((p.position.as_str(), p.size, p.opacity, p.margin), ("top-left", 20.0, 1.0, 2.0));
    }

    #[test]
    fn the_input_overlay_starts_off_and_keeps_its_keys() {
        let s: Settings = serde_json::from_str(r#"{"recording":{"fps":60}}"#).unwrap();
        assert_eq!(s.input_overlay, InputOverlay::default());
        assert!(!s.input_overlay.enabled);
        let s: Settings = serde_json::from_str(
            r#"{"inputOverlay":{"enabled":true,"keys":[{"code":"CapsLock","x":0,"y":0}],"size":150}}"#,
        )
        .unwrap();
        let o = &s.input_overlay;
        assert!(o.enabled);
        assert_eq!(o.keys, vec![InputKey::new("CapsLock", 0.0, 0.0, 1.0)]);
        assert_eq!((o.size, o.opacity, o.position.as_str()), (150, 90, "bottom-left"));
        assert!(o.movement && o.trail && o.distance);
        assert_eq!(o.dpi, 800);
        // Settings saved before the trail and distance existed keep their keys and gain both.
        let s: Settings = serde_json::from_str(
            r#"{"inputOverlay":{"preset":"wasd","keys":[{"code":"KeyW","x":1,"y":0,"w":1}],"mouse":true,"movement":false}}"#,
        )
        .unwrap();
        let o = &s.input_overlay;
        assert_eq!((o.preset.as_str(), o.keys.len(), o.movement, o.trail, o.distance), ("wasd", 1, false, true, true));
        assert_eq!(InputOverlay::default().keys.len(), 17);
        // Settings saved before 1.2.35 gain the clicks per second and keep the theme's colours.
        assert!(o.cps && o.key_color.is_empty() && o.trail_color.is_empty());
        // Chosen colours are kept through a save and a restart.
        let mut s = s;
        (s.input_overlay.key_color, s.input_overlay.trail_color, s.input_overlay.cps) = ("#ff5fb0".into(), "#2ec5ff".into(), false);
        let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        let o = &again.input_overlay;
        assert_eq!((o.key_color.as_str(), o.trail_color.as_str(), o.cps), ("#ff5fb0", "#2ec5ff", false));
    }

    #[test]
    fn proof_mode_starts_off_with_no_hotkey_and_is_kept() {
        let old: Settings = serde_json::from_str(r#"{"hotkeys":{"saveReplay":"Ctrl+E"},"inputOverlay":{"enabled":true}}"#).unwrap();
        assert!(!old.proof.enabled);
        assert!(!old.proof.click_chat_guard);
        assert_eq!(old.hotkeys.toggle_proof, "");
        assert_eq!(Settings::default().proof, Proof::default());
        let mut s = old;
        s.proof.enabled = true;
        s.proof.click_chat_guard = true;
        s.hotkeys.toggle_proof = "Alt+F9".into();
        let text = serde_json::to_string(&s).unwrap();
        assert!(
            text.contains(r#""proof":{"enabled":true,"clickChatGuard":true}"#) && text.contains(r#""toggleProof":"Alt+F9""#),
            "{text}"
        );
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert!(back.proof.enabled);
        assert!(back.proof.click_chat_guard);
        assert_eq!(back.hotkeys.toggle_proof, "Alt+F9");
    }

    #[test]
    fn the_old_buffer_default_is_replaced_once() {
        let old: Settings = serde_json::from_str(r#"{"storage":{"bufferStorage":"memory"}}"#).unwrap();
        let mut s = old.upgraded();
        assert_eq!(s.storage.buffer_storage, "auto");
        s.storage.buffer_storage = "memory".into();
        let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(again.upgraded().storage.buffer_storage, "memory");
    }

    #[test]
    fn the_old_track_switch_is_understood() {
        let load = |json: &str| serde_json::from_str::<Settings>(json).unwrap().upgraded();
        assert_eq!(load(r#"{"audio":{"separateTracks":true}}"#).audio.tracks, "all");
        assert_eq!(load(r#"{"audio":{"separateTracks":false}}"#).audio.tracks, "mix");
        let mut s = Settings::default();
        s.audio.tracks = "two".into();
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("separateTracks"));
        assert_eq!(load(&json).audio.tracks, "two");
    }

    #[test]
    fn auto_bitrate_scales_with_the_picture() {
        let r = Recording::default();
        assert_eq!(r.bitrate_for(1920, 1080), 18_000);
        let qhd = r.bitrate_for(2560, 1440);
        assert!((26_000..32_000).contains(&qhd), "{qhd}");
        let perf = Recording {
            preset: Preset::Performance,
            ..Default::default()
        };
        assert!(perf.bitrate_for(1920, 1080) < 18_000);
        let fast = Recording { fps: 120, ..Default::default() };
        let k = fast.bitrate_for(2560, 1440) as f64 / qhd as f64;
        assert!((1.35..1.45).contains(&k), "{k}");
    }
}
