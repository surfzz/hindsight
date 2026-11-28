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
}

impl TimelineClip {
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
        if b.transition.xfade().is_none() {
            return 0.0;
        }
        let limit = a.duration().min(b.duration()) / 2.0;
        b.transition.duration.min(limit).max(0.0)
    }

    pub fn duration(&self) -> f64 {
        (0..self.clips.len())
            .map(|i| self.clips[i].duration() - self.overlap(i))
            .sum::<f64>()
            .max(0.0)
    }

    pub fn frame_size(&self, resolution: u32) -> (u32, u32) {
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
    fn desktop_and_microphone_are_found_in_two_and_three_tracks() {
        assert_eq!(separate_tracks(1), None);
        assert_eq!(separate_tracks(2), Some((0, 1)));
        assert_eq!(separate_tracks(3), Some((1, 2)));
    }
}
