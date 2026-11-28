use crate::encoders::{self, Codec};
use crate::probe::MediaInfo;
use crate::process::{args, run, run_with_progress, CancelToken, Priority, Tools};
use anyhow::{Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

fn seconds(ms: i64) -> String {
    format!("{:.3}", ms as f64 / 1000.0)
}

fn finish(tmp: &Path, out: &Path) -> Result<()> {
    std::fs::rename(tmp, out).with_context(|| format!("Could not save {}", out.display()))
}

fn temp_for(out: &Path) -> PathBuf {
    let mut name = out.file_stem().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp.", std::process::id()));
    name.push(out.extension().unwrap_or_default());
    out.with_file_name(name)
}

pub fn thumbnail(
    tools: &Tools,
    input: &Path,
    at_ms: i64,
    out: &Path,
    priority: Priority,
) -> Result<()> {
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = temp_for(out);
    let attempt = |at: i64| {
        run(
            &tools.ffmpeg,
            &args([
                "-v",
                "error",
                "-y",
                "-ss",
                &seconds(at),
                "-i",
                &input.to_string_lossy(),
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-vf",
                "scale=640:360:force_original_aspect_ratio=decrease:flags=fast_bilinear",
                "-q:v",
                "4",
                "-threads",
                "1",
                &tmp.to_string_lossy(),
            ]),
            priority,
        )
    };
    attempt(at_ms)?;
    if !tmp.exists() {
        attempt(0)?;
    }
    finish(&tmp, out)
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filmstrip {
    pub frames: u32,
    pub frame_width: u32,
    pub frame_height: u32,
}

pub fn filmstrip(
    tools: &Tools,
    input: &Path,
    info: &MediaInfo,
    frames: u32,
    out: &Path,
) -> Result<Filmstrip> {
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let frames = frames.clamp(1, 120);
    let height = 72u32;
    let width = if info.height > 0 {
        ((height as f64 * info.width as f64 / info.height as f64 / 2.0).round() as u32 * 2).max(2)
    } else {
        128
    };
    let duration = (info.duration_ms as f64 / 1000.0).max(0.1);
    let tmp = temp_for(out);
    if duration <= 240.0 {
        let wanted = duration / frames as f64;
        let sparse = keyframe_interval(tools, input).is_none_or(|k| k > wanted * 1.6 + 0.1);
        let filter = format!(
            "fps={:.6}:round=up:start_time=0,scale={width}:{height}:flags=fast_bilinear,\
             tpad=stop=-1:stop_mode=clone,trim=end_frame={frames},tile={frames}x1",
            frames as f64 / duration
        );
        run(
            &tools.ffmpeg,
            &args([
                "-v",
                "error",
                "-y",
                "-skip_frame",
                if sparse { "default" } else { "nokey" },
                "-i",
                &input.to_string_lossy(),
                "-map",
                "0:v:0",
                "-vf",
                &filter,
                "-frames:v",
                "1",
                "-q:v",
                "5",
                "-threads",
                "2",
                &tmp.to_string_lossy(),
            ]),
            Priority::Interactive,
        )?;
    } else {
        let mut a = args(["-v", "error", "-y"]);
        for i in 0..frames {
            let at = duration * (i as f64 + 0.5) / frames as f64;
            a.extend(args(["-ss", &format!("{at:.3}"), "-t", "1", "-i"]));
            a.push(input.to_string_lossy().into_owned());
        }
        let mut graph = String::new();
        for i in 0..frames {
            graph += &format!(
                "[{i}:v:0]trim=end_frame=1,setpts=0,scale={width}:{height}:flags=fast_bilinear[f{i}];"
            );
        }
        for i in 0..frames {
            graph += &format!("[f{i}]");
        }
        if frames > 1 {
            graph += &format!("hstack=inputs={frames}[out]");
        } else {
            graph += "null[out]";
        }
        a.extend(args([
            "-filter_complex",
            &graph,
            "-map",
            "[out]",
            "-frames:v",
            "1",
            "-q:v",
            "5",
        ]));
        a.push(tmp.to_string_lossy().into_owned());
        run(&tools.ffmpeg, &a, Priority::Interactive)?;
    }
    finish(&tmp, out)?;
    Ok(Filmstrip {
        frames,
        frame_width: width,
        frame_height: height,
    })
}

fn keyframe_interval(tools: &Tools, input: &Path) -> Option<f64> {
    let report = crate::process::run_for_report(
        &tools.ffmpeg,
        &args([
            "-hide_banner",
            "-nostdin",
            "-skip_frame",
            "nokey",
            "-t",
            "12",
            "-i",
            &input.to_string_lossy(),
            "-map",
            "0:v:0",
            "-vf",
            "showinfo",
            "-f",
            "null",
            "-",
        ]),
        Priority::Interactive,
    )
    .ok()?;
    interval_from(&report)
}

fn interval_from(report: &str) -> Option<f64> {
    let times: Vec<f64> = report
        .lines()
        .filter_map(|l| l.split("pts_time:").nth(1))
        .filter_map(|r| r.split_whitespace().next()?.parse().ok())
        .collect();
    let last = times.iter().copied().fold(0.0f64, f64::max);
    (times.len() > 1 && last > 0.0).then(|| last / (times.len() - 1) as f64)
}

pub const PEAKS_PER_SECOND: usize = 50;

pub fn waveform(tools: &Tools, input: &Path, track: Option<u32>, out: &Path) -> Result<()> {
    const RATE: usize = 8000;
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let prep = "aresample=async=1:first_pts=0,aformat=channel_layouts=stereo";
    let graph = match track {
        Some(t) => format!("[0:a:{t}]{prep}[out]"),
        None => format!(
            "[0:a:0]{prep}[a];[0:a:1]{prep}[b];[a][b]amix=inputs=2:normalize=0:duration=longest[out]"
        ),
    };
    let pcm = run(
        &tools.ffmpeg,
        &args([
            "-v",
            "error",
            "-i",
            &input.to_string_lossy(),
            "-filter_complex",
            &graph,
            "-map",
            "[out]",
            "-vn",
            "-ac",
            "1",
            "-ar",
            &RATE.to_string(),
            "-f",
            "s16le",
            "-",
        ]),
        Priority::Interactive,
    )?;
    let window = RATE / PEAKS_PER_SECOND * 2;
    let peaks: Vec<u8> = pcm
        .chunks(window)
        .map(|chunk| {
            let peak = chunk
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
                .max()
                .unwrap_or(0);
            (peak as f32 / 32768.0 * 255.0).round().min(255.0) as u8
        })
        .collect();
    let tmp = temp_for(out);
    std::fs::write(&tmp, peaks)?;
    finish(&tmp, out)
}

pub fn extract_audio(tools: &Tools, input: &Path, track: u32, out: &Path) -> Result<()> {
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = temp_for(out);
    let attempt = |codec: &str| {
        run(
            &tools.ffmpeg,
            &args([
                "-v",
                "error",
                "-y",
                "-i",
                &input.to_string_lossy(),
                "-map",
                &format!("0:a:{track}"),
                "-vn",
                "-c:a",
                codec,
                "-movflags",
                "+faststart",
                "-f",
                "mp4",
                &tmp.to_string_lossy(),
            ]),
            Priority::Interactive,
        )
    };
    attempt("copy").or_else(|_| attempt("aac"))?;
    finish(&tmp, out)
}

pub fn proxy(
    tools: &Tools,
    input: &Path,
    info: &MediaInfo,
    out: &Path,
    cancel: &CancelToken,
    mut progress: impl FnMut(f64),
) -> Result<()> {
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = temp_for(out);
    let codec_ok = info.video_codec.as_deref() == Some("h264")
        && !info
            .pixel_format
            .as_deref()
            .is_some_and(|p| p.contains("422") || p.contains("444") || p.contains("10le"));
    let mut a = args(["-v", "error", "-y", "-nostats", "-progress", "pipe:1", "-i"]);
    a.push(input.to_string_lossy().into_owned());
    a.extend(args(["-map", "0:v:0", "-map", "0:a?"]));
    if codec_ok {
        a.extend(args(["-c:v", "copy"]));
    } else {
        let enc = encoders::best(tools, Codec::H264);
        a.extend(args([
            "-vf",
            "scale='min(1920,iw)':-2:flags=bicubic,format=yuv420p",
            "-g",
            "30",
        ]));
        a.extend(enc.arguments(12_000));
    }
    a.extend(args(["-c:a", "aac", "-b:a", "192k"]));
    a.extend(args(["-movflags", "+faststart", "-f", "mp4"]));
    a.push(tmp.to_string_lossy().into_owned());
    let total = (info.duration_ms as f64 / 1000.0).max(0.1);
    let result = run_with_progress(&tools.ffmpeg, &a, cancel, |p| {
        progress((p.seconds / total).clamp(0.0, 1.0))
    });
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    finish(&tmp, out)
}

#[cfg(test)]
mod keyframe_tests {
    use super::*;

    #[test]
    fn keyframes_one_second_apart() {
        let r = "[Parsed_showinfo_0 @ 0] n:   0 pts:      0 pts_time:0       duration: 750 iskey:1\n\
[Parsed_showinfo_0 @ 0] n:   1 pts:  90000 pts_time:1       duration: 750 iskey:1\n\
[Parsed_showinfo_0 @ 0] n:   2 pts: 180000 pts_time:2       duration: 750 iskey:1\n";
        assert_eq!(interval_from(r), Some(1.0));
        assert_eq!(interval_from("nothing"), None);
    }
}
