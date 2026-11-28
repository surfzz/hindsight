use crate::encoders::{self, Codec};
use crate::probe::MediaInfo;
use crate::process::{args, run_with_progress, CancelToken, Tools};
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
