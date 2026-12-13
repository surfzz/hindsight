use crate::encoders::{self, Codec};
use crate::probe::MediaInfo;
use crate::process::{args, run_for_report, run_with_progress, CancelToken, Priority, Tools};
use anyhow::{bail, Result};
use std::path::Path;

#[allow(clippy::too_many_arguments)]
pub fn trim(
    tools: &Tools,
    input: &Path,
    info: &MediaInfo,
    in_ms: i64,
    out_ms: i64,
    lossless: bool,
    out: &Path,
    cancel: &CancelToken,
    mut progress: impl FnMut(f64),
) -> Result<()> {
    let length = out_ms - in_ms;
    if length < 100 {
        bail!("The selection is too short.");
    }
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let part = out.with_extension("part.mp4");
    let mut a = args(["-v", "error", "-y", "-nostats", "-progress", "pipe:1"]);
    a.extend(args(["-ss", &format!("{:.3}", in_ms as f64 / 1000.0)]));
    a.extend(args(["-t", &format!("{:.3}", length as f64 / 1000.0)]));
    a.push("-i".into());
    a.push(input.to_string_lossy().into_owned());
    a.extend(args(["-map", "0:v:0", "-map", "0:a?"]));
    if lossless {
        a.extend(args(["-c", "copy", "-avoid_negative_ts", "make_zero"]));
        if info.video_codec.as_deref() == Some("hevc") {
            a.extend(args(["-tag:v", "hvc1"]));
        }
    } else {
        let source_kbps = if info.duration_ms > 0 {
            (info.size * 8 / info.duration_ms) as u32
        } else {
            20_000
        };
        let encoder = encoders::best(tools, Codec::H264);
        let gop = (info.fps.max(24.0)).round() as u32;
        a.extend(args(["-pix_fmt", "yuv420p", "-g", &gop.to_string()]));
        a.extend(encoder.arguments((source_kbps * 12 / 10).clamp(4_000, 120_000)));
        a.extend(args(["-c:a", "aac", "-b:a", "192k"]));
    }
    a.extend(args(["-movflags", "+faststart"]));
    a.push(part.to_string_lossy().into_owned());
    let total = length as f64 / 1000.0;
    let result = run_with_progress(&tools.ffmpeg, &a, cancel, |p| {
        progress((p.seconds / total).clamp(0.0, 1.0))
    });
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, out)?;
    Ok(())
}

/// When the first picture shows, in seconds on the file's own clock. With `from`,
/// it is the keyframe at or before that time: where a trim that keeps the original
/// quality really starts.
pub fn first_frame(tools: &Tools, input: &Path, from: Option<f64>) -> Result<f64> {
    let mut a = args(["-hide_banner", "-nostdin", "-copyts"]);
    if let Some(t) = from {
        a.extend(args(["-noaccurate_seek", "-ss", &format!("{:.3}", t.max(0.0))]));
    }
    a.push("-i".into());
    a.push(input.to_string_lossy().into_owned());
    a.extend(args(["-map", "0:v:0", "-frames:v", "1", "-vf", "showinfo", "-f", "null", "-"]));
    let report = run_for_report(&tools.ffmpeg, &a, Priority::Interactive)?;
    first_pts(&report).ok_or_else(|| anyhow::anyhow!("The video's first picture could not be read."))
}

fn first_pts(report: &str) -> Option<f64> {
    report
        .lines()
        .filter(|l| l.contains("showinfo") && l.contains(" n:"))
        .find_map(|l| l.split("pts_time:").nth(1)?.split_whitespace().next()?.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reads_the_time_of_the_first_picture() {
        let r = "[Parsed_showinfo_0 @ 0] config in time_base: 1/15360\n\
[Parsed_showinfo_0 @ 0] n:   0 pts:   1118 pts_time:0.0727865 duration: 512\n\
[Parsed_showinfo_0 @ 0] n:   1 pts:   1630 pts_time:0.10612 duration: 512\n";
        assert_eq!(first_pts(r), Some(0.0727865));
        assert_eq!(first_pts("nothing here"), None);
    }

    fn ffmpeg() -> Option<Tools> {
        let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\src-tauri\binaries\ffmpeg\ffmpeg.exe");
        ffmpeg.is_file().then_some(Tools { ffmpeg })
    }

    /// Makes a 10 s video with a keyframe every 2 s and two audio tracks, like a clip
    /// with game and mic sound.
    fn sample(tools: &Tools, dir: &Path) -> PathBuf {
        let out = dir.join("source.mp4");
        let a = args([
            "-hide_banner", "-v", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=10",
            "-f", "lavfi", "-i", "sine=f=440:d=10",
            "-f", "lavfi", "-i", "sine=f=880:d=10",
            "-map", "0", "-map", "1", "-map", "2",
            "-c:v", "libx264", "-g", "60", "-keyint_min", "60", "-sc_threshold", "0",
            "-pix_fmt", "yuv420p", "-c:a", "aac",
            &out.to_string_lossy(),
        ]);
        crate::process::run(&tools.ffmpeg, &a, Priority::Interactive).unwrap();
        out
    }

    /// Every picture's time and checksum.
    fn pictures(tools: &Tools, path: &Path) -> Vec<(f64, String)> {
        let a = args(["-hide_banner", "-copyts", "-i", &path.to_string_lossy(), "-map", "0:v:0", "-vf", "showinfo", "-f", "null", "-"]);
        let report = run_for_report(&tools.ffmpeg, &a, Priority::Interactive).unwrap();
        report
            .lines()
            .filter(|l| l.contains(" n:"))
            .filter_map(|l| {
                let t = l.split("pts_time:").nth(1)?.split_whitespace().next()?.parse().ok()?;
                let sum = l.split("checksum:").nth(1)?.split_whitespace().next()?.to_string();
                Some((t, sum))
            })
            .collect()
    }

    #[test]
    fn a_trim_keeps_every_audio_track_and_says_where_it_really_starts() {
        let Some(tools) = ffmpeg() else { return };
        let dir = std::env::temp_dir().join(format!("hindsight trim {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = sample(&tools, &dir);
        let info = crate::probe(&tools, &source).unwrap();
        assert_eq!(info.audio_tracks, 2);
        assert!((first_frame(&tools, &source, Some(3.0)).unwrap() - 2.0).abs() < 0.001);
        assert!((first_frame(&tools, &source, Some(2.0)).unwrap() - 2.0).abs() < 0.001);
        for lossless in [true, false] {
            let out = dir.join(format!("cut {lossless}.mp4"));
            trim(&tools, &source, &info, 3000, 7000, lossless, &out, &CancelToken::default(), |_| {}).unwrap();
            let cut = crate::probe(&tools, &out).unwrap();
            assert_eq!(cut.audio_tracks, 2, "lossless {lossless}");
            assert_eq!((cut.width, cut.height), (320, 180));
            let start = first_frame(&tools, &out, None).unwrap();
            if lossless {
                // The same picture is at `t` in the new file and at `t + shift` in the old one.
                let shift = first_frame(&tools, &source, Some(3.0)).unwrap() - start;
                let (old, new) = (pictures(&tools, &source), pictures(&tools, &out));
                assert!(new.len() > 100);
                for (t, sum) in new.iter().step_by(17) {
                    let near = |p: &&(f64, String)| (p.0 - (t + shift)).abs();
                    let same = old.iter().min_by(|a, b| near(a).total_cmp(&near(b))).unwrap();
                    assert!(near(&same) < 0.002 && &same.1 == sum, "at {t}");
                }
            }
            if lossless {
                // It starts at the keyframe at 2 s, so it is about a second longer.
                assert!((cut.duration_ms - 5000).abs() < 250, "{}", cut.duration_ms);
            } else {
                assert!(start.abs() < 0.001, "{start}");
                assert!((cut.duration_ms - 4000).abs() < 100, "{}", cut.duration_ms);
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
