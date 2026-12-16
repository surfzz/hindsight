use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDoc {
    #[serde(default = "default_aspect")]
    pub aspect: String,
    #[serde(default)]
    pub background: Background,
    #[serde(default)]
    pub clips: Vec<TimelineClip>,
    #[serde(default)]
    pub texts: Vec<TextOverlay>,
    #[serde(default)]
    pub music: Vec<MusicClip>,
    /// Pictures and animated GIFs on top of the video. Older projects have none.
    #[serde(default)]
    pub images: Vec<ImageOverlay>,
    #[serde(default = "one")]
    pub master_volume: f64,
    #[serde(default)]
    pub motion_blur: MotionBlur,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MotionBlur {
    pub enabled: bool,
    pub amount: f64,
    pub fps: u32,
    pub weighting: String,
}

impl Default for MotionBlur {
    fn default() -> Self {
        Self {
            enabled: false,
            amount: 1.0,
            fps: 60,
            weighting: "even".into(),
        }
    }
}

impl MotionBlur {
    pub fn frames(&self, fps: f64, speed: f64) -> usize {
        if !self.enabled || fps <= 0.0 {
            return 1;
        }
        (self.amount * fps * speed / self.fps.max(1) as f64).round().max(1.0) as usize
    }

    pub fn weights(&self, n: usize) -> Option<String> {
        if self.weighting != "smooth" || n < 3 {
            return None;
        }
        let sigma = (n as f64 / 4.0).max(0.5);
        let mid = (n as f64 - 1.0) / 2.0;
        let w: Vec<String> = (0..n)
            .map(|i| {
                let x = i as f64 - mid;
                format!("{:.3}", (-(x * x) / (2.0 * sigma * sigma)).exp())
            })
            .collect();
        Some(w.join(" "))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorAdjust {
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
}

impl Default for ColorAdjust {
    fn default() -> Self {
        Self {
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
        }
    }
}

impl ColorAdjust {
    pub fn is_neutral(&self) -> bool {
        (self.brightness - 1.0).abs() < 1e-3
            && (self.contrast - 1.0).abs() < 1e-3
            && (self.saturation - 1.0).abs() < 1e-3
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    #[default]
    Black,
    Blur,
}

pub fn separate_tracks(count: u32) -> Option<(u32, u32)> {
    match count {
        0 | 1 => None,
        2 => Some((0, 1)),
        _ => Some((1, 2)),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineClip {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub height: f64,
    #[serde(default)]
    pub fps: f64,
    #[serde(default)]
    pub audio_tracks: u32,
    #[serde(rename = "in")]
    pub start: f64,
    #[serde(rename = "out")]
    pub end: f64,
    #[serde(default = "one")]
    pub speed: f64,
    #[serde(default = "one")]
    pub volume: f64,
    #[serde(default)]
    pub muted: bool,
    #[serde(default = "one")]
    pub game_volume: f64,
    #[serde(default = "one")]
    pub mic_volume: f64,
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    #[serde(default)]
    pub crop: Crop,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default = "one")]
    pub scale: f64,
    #[serde(default)]
    pub offset_x: f64,
    #[serde(default)]
    pub offset_y: f64,
    #[serde(default)]
    pub transition: Transition,
    #[serde(default)]
    pub color: ColorAdjust,
    /// An imported LUT (look) applied before the colour sliders: its id in the app's LUT
    /// folder, empty for none. Older projects have none.
    #[serde(default)]
    pub lut: String,
    /// How much of the LUT shows, 0..=1.
    #[serde(default = "one")]
    pub lut_strength: f64,
    /// The `.cube` file the export reads, with the strength already blended in. Filled in
    /// just before an export; never saved.
    #[serde(skip)]
    pub lut_file: Option<String>,
    /// Empty time on the timeline before this clip, in seconds.
    #[serde(default)]
    pub gap: f64,
}

impl TimelineClip {
    /// Whether a LUT is picked and shows at all.
    pub fn has_lut(&self) -> bool {
        !self.lut.trim().is_empty() && self.lut_strength > 0.001
    }

    pub fn gap(&self) -> f64 {
        if self.gap > 0.0005 {
            self.gap
        } else {
            0.0
        }
    }

    pub fn duration(&self) -> f64 {
        ((self.end - self.start) / self.speed.max(0.05)).max(0.0)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Crop {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Default for Crop {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    #[default]
    Fit,
    Fill,
    Stretch,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Transition {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub duration: f64,
}

impl Transition {
    pub fn xfade(&self) -> Option<&'static str> {
        Some(match self.kind.as_str() {
            "crossfade" => "fade",
            "dipBlack" => "fadeblack",
            "dipWhite" => "fadewhite",
            "wipeLeft" => "wipeleft",
            "slideLeft" => "slideleft",
            "slideUp" => "slideup",
            "circle" => "circleopen",
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextOverlay {
    pub id: String,
    pub start: f64,
    pub duration: f64,
    #[serde(default)]
    pub fade: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicClip {
    pub id: String,
    pub path: String,
    pub start: f64,
    #[serde(rename = "in")]
    pub offset: f64,
    pub duration: f64,
    #[serde(default = "one")]
    pub volume: f64,
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    #[serde(default)]
    pub source_duration: f64,
}

/// A picture on top of the video: a still image, or an animated GIF, WebP or
/// PNG that loops for as long as it stays on the timeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageOverlay {
    pub id: String,
    pub path: String,
    pub start: f64,
    pub duration: f64,
    /// How far into the animation it starts, in seconds. Trimming the start moves it.
    #[serde(rename = "in", default)]
    pub offset: f64,
    /// The centre of the picture, as a share of the frame.
    #[serde(default = "half")]
    pub x: f64,
    #[serde(default = "half")]
    pub y: f64,
    /// The width of the picture as a share of the frame width.
    #[serde(default = "quarter")]
    pub size: f64,
    /// Width divided by height of the picture itself.
    #[serde(default = "one")]
    pub aspect: f64,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default)]
    pub fade: f64,
    /// More than one frame: the export decodes and loops it.
    #[serde(default)]
    pub animated: bool,
}

impl ImageOverlay {
    /// Where the picture sits in a frame of `fw` by `fh` pixels: left, top, width, height.
    pub fn rect(&self, fw: u32, fh: u32) -> (i64, i64, i64, i64) {
        let w = (self.size.clamp(0.005, 4.0) * fw as f64).round().max(2.0);
        let h = (w / self.aspect.clamp(0.02, 50.0)).round().max(2.0);
        let even = |v: f64| ((v / 2.0).round() as i64 * 2).max(2);
        let (w, h) = (even(w), even(h));
        let x = (self.x * fw as f64 - w as f64 / 2.0).round() as i64;
        let y = (self.y * fh as f64 - h as f64 / 2.0).round() as i64;
        (x, y, w, h)
    }
}

fn half() -> f64 {
    0.5
}

fn quarter() -> f64 {
    0.25
}

fn one() -> f64 {
    1.0
}

fn default_aspect() -> String {
    "16:9".into()
}

impl ProjectDoc {
    pub fn overlap(&self, i: usize) -> f64 {
        if i == 0 {
            return 0.0;
        }
        let (a, b) = (&self.clips[i - 1], &self.clips[i]);
        if b.transition.xfade().is_none() || b.gap() > 0.0 {
            return 0.0;
        }
        let limit = a.duration().min(b.duration()) / 2.0;
        b.transition.duration.min(limit).max(0.0)
    }

    /// Where each clip starts on the timeline, counting gaps and transitions.
    pub fn starts(&self) -> Vec<f64> {
        let mut t = 0.0;
        let mut out = Vec::with_capacity(self.clips.len());
        for (i, c) in self.clips.iter().enumerate() {
            let start = (t + c.gap() - self.overlap(i)).max(0.0);
            out.push(start);
            t = start + c.duration();
        }
        out
    }

    /// Where the last video clip ends.
    pub fn video_end(&self) -> f64 {
        let starts = self.starts();
        match (starts.last(), self.clips.last()) {
            (Some(s), Some(c)) => s + c.duration(),
            _ => 0.0,
        }
    }

    /// The length of the whole timeline: the end of the last item on any track.
    pub fn duration(&self) -> f64 {
        let texts = self.texts.iter().map(|t| t.start.max(0.0) + t.duration.max(0.0));
        let music = self.music.iter().map(|m| m.start.max(0.0) + m.duration.max(0.0));
        let images = self.images.iter().map(|m| m.start.max(0.0) + m.duration.max(0.0));
        texts
            .chain(music)
            .chain(images)
            .fold(self.video_end(), f64::max)
            .max(0.0)
    }

    /// The short side of the frame that keeps the source pixels one to one:
    /// the frame is as tall as the tallest clip and at least as wide as the
    /// widest.
    pub fn original_resolution(&self) -> u32 {
        let mut r: f64 = 0.0;
        for c in &self.clips {
            let (w, h) = (c.width.max(0.0), c.height.max(0.0));
            if w < 16.0 || h < 16.0 {
                continue;
            }
            let short = match self.aspect.as_str() {
                "9:16" => h * 9.0 / 16.0,
                "1:1" => h,
                _ => h.max(w * 9.0 / 16.0),
            };
            r = r.max(short);
        }
        if r < 16.0 {
            return 1080;
        }
        (((r / 2.0).round() as u32) * 2).clamp(240, 4320)
    }

    /// The frame size for an export resolution. 0 means the original size.
    pub fn frame_size(&self, resolution: u32) -> (u32, u32) {
        let resolution = if resolution == 0 {
            self.original_resolution()
        } else {
            resolution
        };
        let r = resolution.max(16);
        let long = ((r as f64 * 16.0 / 9.0) / 2.0).round() as u32 * 2;
        match self.aspect.as_str() {
            "9:16" => (r, long),
            "1:1" => (r, r),
            _ => (long, r),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_projects_load_without_pictures() {
        let doc: ProjectDoc = serde_json::from_str(r#"{"clips":[],"texts":[],"music":[]}"#).unwrap();
        assert!(doc.images.is_empty());
    }

    #[test]
    fn a_picture_fills_its_defaults_and_counts_toward_the_length() {
        let doc: ProjectDoc = serde_json::from_str(
            r#"{"images":[{"id":"a","path":"x.gif","start":2,"duration":3}]}"#,
        )
        .unwrap();
        let p = &doc.images[0];
        assert_eq!((p.x, p.y, p.size, p.opacity, p.offset), (0.5, 0.5, 0.25, 1.0, 0.0));
        assert!(!p.animated);
        assert!((doc.duration() - 5.0).abs() < 1e-9);
        // A square picture a quarter of a 1920 wide frame, centred.
        assert_eq!(p.rect(1920, 1080), (720, 300, 480, 480));
    }

    #[test]
    fn clips_from_before_luts_load_with_no_look() {
        let doc: ProjectDoc = serde_json::from_str(
            r#"{"clips":[{"id":"a","path":"x.mp4","in":0,"out":2,"color":{"brightness":1.2,"contrast":1,"saturation":0.5}}]}"#,
        )
        .unwrap();
        let c = &doc.clips[0];
        assert_eq!((c.color.brightness, c.color.saturation, c.lut.as_str(), c.lut_strength), (1.2, 0.5, "", 1.0));
        assert!(!c.has_lut());
        let doc: ProjectDoc = serde_json::from_str(
            r#"{"clips":[{"id":"a","path":"x.mp4","in":0,"out":2,"lut":"teal","lutStrength":0.5}]}"#,
        )
        .unwrap();
        let c = &doc.clips[0];
        assert!(c.has_lut() && c.color.is_neutral() && c.lut_strength == 0.5 && c.lut_file.is_none());
    }

    #[test]
    fn desktop_and_microphone_are_found_in_two_and_three_tracks() {
        assert_eq!(separate_tracks(1), None);
        assert_eq!(separate_tracks(2), Some((0, 1)));
        assert_eq!(separate_tracks(3), Some((1, 2)));
    }
}
