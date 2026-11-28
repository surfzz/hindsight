use crate::process::{args, run_for_report, Priority, Tools};
use anyhow::{Context, Result};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub duration_ms: i64,
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub size: i64,
    pub container: String,
    pub video_codec: Option<String>,
    pub pixel_format: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_tracks: i64,
}

impl MediaInfo {
    pub fn playable(&self) -> bool {
        let container = self.container.contains("mp4")
            || self.container.contains("mov")
            || self.container.contains("webm");
        let webm_codecs = matches!(
            self.video_codec.as_deref(),
            Some("vp8" | "vp9" | "av1") | None
        );
        let container = container && (!self.container.contains("matroska") || webm_codecs);
        let video = match self.video_codec.as_deref() {
            None => true,
            Some("h264" | "vp8" | "vp9" | "av1") => {
                !self.pixel_format.as_deref().is_some_and(|p| {
                    p.contains("422") || p.contains("444") || p.contains("10le")
                })
            }
            Some(_) => false,
        };
        let audio = matches!(
            self.audio_codec.as_deref(),
            None | Some("aac" | "mp3" | "opus" | "vorbis" | "flac")
        );
        container && video && audio
    }

    pub fn maybe_playable(&self) -> bool {
        self.video_codec.as_deref() == Some("hevc")
            && (self.container.contains("mp4") || self.container.contains("mov"))
    }
}

pub fn probe(tools: &Tools, path: &Path) -> Result<MediaInfo> {
    let report = run_for_report(
        &tools.ffmpeg,
        &args(["-hide_banner", "-nostdin", "-i", &path.to_string_lossy()]),
        Priority::Interactive,
    )?;
    let mut info = parse_report(&report).with_context(|| {
        let first = report.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
        format!("Not a video or audio file ({})", first.trim())
    })?;
    info.size = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
    Ok(info)
}

pub fn parse_report(report: &str) -> Option<MediaInfo> {
    let mut info = MediaInfo::default();
    let mut found = false;
    let mut in_video = false;
    for line in report.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Input #0, ") {
            found = true;
            info.container = rest.split(", from").next().unwrap_or("").trim().to_string();
        } else if let Some(rest) = t.strip_prefix("Duration: ") {
            info.duration_ms = clock_ms(rest.split(',').next().unwrap_or("")).unwrap_or(0);
        } else if t.starts_with("Stream #0:") {
            in_video = false;
            if let Some(rest) = after(t, ": Video: ") {
                if info.video_codec.is_some() || t.contains("(attached pic)") {
                    continue;
                }
                in_video = true;
                info.video_codec = Some(first_word(rest));
                let parts = top_level(rest);
                info.pixel_format = parts.get(1).map(|p| first_word(p)).filter(|p| !p.is_empty());
                for p in &parts {
                    if let Some((w, h)) = size(p) {
                        info.width = w;
                        info.height = h;
                        break;
                    }
                }
                let num_before = |unit: &str| {
                    parts.iter().find_map(|p| {
                        let p = p.trim();
                        p.strip_suffix(unit).and_then(|n| n.trim().parse::<f64>().ok())
                    })
                };
                info.fps = num_before(" fps").or_else(|| num_before(" tbr")).unwrap_or(0.0);
            } else if let Some(rest) = after(t, ": Audio: ") {
                info.audio_tracks += 1;
                if info.audio_codec.is_none() {
                    info.audio_codec = Some(first_word(rest));
                }
            }
        } else if in_video && t.contains("rotation of") {
            let degrees = t
                .split("rotation of")
                .nth(1)
                .and_then(|r| r.split_whitespace().next())
                .and_then(|n| n.parse::<f64>().ok())
                .unwrap_or(0.0);
            if (degrees.abs().round() as i64) % 180 == 90 {
                std::mem::swap(&mut info.width, &mut info.height);
            }
        }
    }
    found.then_some(info)
}

fn after<'a>(s: &'a str, marker: &str) -> Option<&'a str> {
    s.find(marker).map(|i| &s[i + marker.len()..])
}

fn first_word(s: &str) -> String {
    s.trim()
        .split(|c: char| c.is_whitespace() || c == ',' || c == '(')
        .next()
        .unwrap_or("")
        .to_string()
}

fn top_level(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut depth, mut cur) = (0i32, String::new());
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out
}

fn size(part: &str) -> Option<(i64, i64)> {
    let word = part.trim().split_whitespace().next()?;
    let (w, h) = word.split_once('x')?;
    let (w, h) = (w.parse::<i64>().ok()?, h.parse::<i64>().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

fn clock_ms(s: &str) -> Option<i64> {
    let mut parts = s.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let sec: f64 = parts.next()?.parse().ok()?;
    Some(((h * 3600.0 + m * 60.0 + sec) * 1000.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(container: &str, v: &str, a: &str) -> MediaInfo {
        MediaInfo {
            container: container.into(),
            video_codec: Some(v.into()),
            audio_codec: Some(a.into()),
            pixel_format: Some("yuv420p".into()),
            ..Default::default()
        }
    }

    #[test]
    fn knows_what_the_player_can_handle() {
        assert!(info("mov,mp4,m4a,3gp,3g2,mj2", "h264", "aac").playable());
        assert!(info("matroska,webm", "vp9", "opus").playable());
        assert!(!info("matroska,webm", "h264", "aac").playable());
        assert!(!info("avi", "mpeg4", "mp3").playable());
        assert!(!info("mov,mp4,m4a,3gp,3g2,mj2", "prores", "pcm_s16le").playable());
        assert!(info("mov,mp4,m4a,3gp,3g2,mj2", "hevc", "aac").maybe_playable());
    }

    const OURS: &str = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'C:\\Videos\\Roblox 2026-11-25 18-16-23.mp4':
  Metadata:
    major_brand     : isom
  Duration: 00:00:15.03, start: 0.000000, bitrate: 48972 kb/s
  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 2560x1370 [SAR 1:1 DAR 256:137], 48774 kb/s, 119.34 fps, 120 tbr, 90k tbn (default)
      Metadata:
        handler_name    : Video
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 192 kb/s (default)
  Stream #0:2[0x3](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 192 kb/s
At least one output file must be specified
";

    #[test]
    fn reads_what_ffmpeg_says_about_a_file() {
        let i = parse_report(OURS).unwrap();
        assert_eq!(i.container, "mov,mp4,m4a,3gp,3g2,mj2");
        assert_eq!(i.duration_ms, 15_030);
        assert_eq!((i.width, i.height), (2560, 1370));
        assert!((i.fps - 119.34).abs() < 1e-6);
        assert_eq!(i.video_codec.as_deref(), Some("h264"));
        assert_eq!(i.pixel_format.as_deref(), Some("yuv420p"));
        assert_eq!(i.audio_codec.as_deref(), Some("aac"));
        assert_eq!(i.audio_tracks, 2);
        assert!(i.playable());
    }

    #[test]
    fn phone_videos_cover_art_and_junk() {
        let phone = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'a.mov':
  Duration: 00:01:02.50, start: 0.000000, bitrate: 9000 kb/s
  Stream #0:0[0x1](und): Video: hevc (Main) (hvc1 / 0x31637668), yuv420p(tv, bt709), 1920x1080, 8000 kb/s, 30 fps, 30 tbr, 600 tbn (default)
      Side data:
        displaymatrix: rotation of -90.00 degrees
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 44100 Hz, stereo, fltp, 128 kb/s (default)
";
        let i = parse_report(phone).unwrap();
        assert_eq!((i.width, i.height), (1080, 1920));
        assert_eq!(i.duration_ms, 62_500);
        assert!(i.maybe_playable());
        let song = "Input #0, mp3, from 'song.mp3':
  Duration: 00:03:00.00, start: 0.025057, bitrate: 320 kb/s
  Stream #0:0: Audio: mp3 (mp3float), 44100 Hz, stereo, fltp, 320 kb/s
  Stream #0:1: Video: mjpeg (Baseline), yuvj420p(pc, bt470bg/unknown/unknown), 500x500 [SAR 1:1 DAR 1:1], 90k tbr, 90k tbn (attached pic)
";
        let i = parse_report(song).unwrap();
        assert_eq!(i.video_codec, None);
        assert_eq!(i.audio_tracks, 1);
        assert_eq!(i.width, 0);
        assert!(parse_report("C:\\x.txt: Invalid data found when processing input").is_none());
        let tbr = parse_report("Input #0, matroska,webm, from 'a.mkv':\n  Duration: N/A, start: 0.000000, bitrate: N/A\n  Stream #0:0: Video: vp9 (Profile 0), yuv420p(tv), 1280x720, SAR 1:1 DAR 16:9, 59.94 tbr, 1k tbn (default)\n").unwrap();
        assert!((tbr.fps - 59.94).abs() < 1e-6);
        assert_eq!(tbr.duration_ms, 0);
    }
}
