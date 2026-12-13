//! Exports a plain blue clip with a picture on top and checks the result:
//! an animated picture must move and loop, a still one must stay put, and
//! the see-through parts must stay see-through.
//!
//! cargo run -p hindsight-media --example export_pictures -- <out dir> <picture> [<picture>...]
use hindsight_media::export::{self, ExportSettings, Format, Quality};
use hindsight_media::project::ProjectDoc;
use hindsight_media::{probe, process, CancelToken, Tools};
use serde_json::json;
use std::path::{Path, PathBuf};

/// One row of pixels through the middle of the picture, as 16 grey levels.
fn row(tools: &Tools, file: &Path, at: f64) -> anyhow::Result<Vec<u8>> {
    let out = process::run(
        &tools.ffmpeg,
        &process::args([
            "-v", "error", "-ss", &format!("{at:.3}"), "-i", &file.to_string_lossy(),
            "-frames:v", "1", "-vf", "crop=320:2:480:360,scale=16:1:flags=area,format=gray",
            "-f", "rawvideo", "-",
        ]),
        process::Priority::Interactive,
    )?;
    Ok(out)
}

fn differs(a: &[u8], b: &[u8]) -> u32 {
    a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs()).sum()
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(&a[0]);
    std::fs::create_dir_all(&out)?;
    let tools = Tools::locate(&[])?;

    let clip = out.join("blue.mp4");
    process::run(
        &tools.ffmpeg,
        &process::args([
            "-v", "error", "-y", "-f", "lavfi", "-i", "color=c=blue:s=1280x720:r=30:d=4",
            "-f", "lavfi", "-i", "sine=frequency=330:duration=4", "-c:v", "libx264",
            "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", &clip.to_string_lossy(),
        ]),
        process::Priority::Interactive,
    )?;
    let info = probe(&tools, &clip)?;
    let still = out.join("still.png");
    process::run(
        &tools.ffmpeg,
        &process::args([
            "-v", "error", "-y", "-f", "lavfi", "-i",
            "color=c=black@0:s=160x120,format=rgba[bg];color=c=red:s=40x40[sq];[bg][sq]overlay=x=60:y=40",
            "-frames:v", "1", &still.to_string_lossy(),
        ]),
        process::Priority::Interactive,
    )?;

    let mut pictures: Vec<(String, bool)> = a[1..].iter().map(|p| (p.clone(), true)).collect();
    pictures.push((still.to_string_lossy().into_owned(), false));
    let mut failed = 0;
    for (n, (picture, animated)) in pictures.iter().enumerate() {
        let doc: ProjectDoc = serde_json::from_value(json!({
            "aspect": "16:9", "background": "black", "masterVolume": 1.0,
            "clips": [{"id":"c","path":clip,"width":info.width,"height":info.height,"fps":info.fps,
                       "audioTracks":info.audio_tracks,"in":0.0,"out":4.0,"speed":1.0,"volume":1.0}],
            "images": [{"id":"p","path":picture,"start":0.5,"duration":3.0,"in":0.0,
                        "x":0.5,"y":0.5,"size":0.25,"aspect":160.0/120.0,"animated":animated}]
        }))?;
        let s = ExportSettings {
            resolution: 720,
            fps: 30,
            format: Format::H264,
            quality: Quality::High,
            bitrate_kbps: 0,
            hardware: false,
        };
        let file = out.join(format!("picture-{n}.mp4"));
        export::run(&tools, &doc, &s, &[], &file, &CancelToken::default(), |_, _| {})?;
        let length = probe(&tools, &file)?.duration_ms as f64 / 1000.0;

        // Same moment in three loops, a different moment, and after the end.
        let first = row(&tools, &file, 0.85)?;
        let second = row(&tools, &file, 1.85)?;
        let third = row(&tools, &file, 2.85)?;
        let other = row(&tools, &file, 1.35)?;
        let after = row(&tools, &file, 3.75)?;
        let blue = *after.iter().max().unwrap_or(&0) as i32;
        let loops = differs(&first, &second) < 40 && differs(&first, &third) < 40;
        let moves = differs(&first, &other) > 200;
        let clear = first.iter().filter(|v| (**v as i32 - blue).abs() < 8).count() >= 6;
        let gone = differs(&after, &vec![after[0]; after.len()]) < 20;
        let ok = loops && moves == *animated && clear && gone && (length - 4.0).abs() < 0.12;
        if !ok {
            failed += 1;
        }
        println!(
            "{} {picture}\n  length {length:.3} s, loops {loops}, moves {moves}, see-through {clear}, gone after {gone}\n  0.85 {first:?}\n  1.35 {other:?}\n  1.85 {second:?}\n  3.75 {after:?}",
            if ok { "ok  " } else { "FAIL" }
        );
    }
    anyhow::ensure!(failed == 0, "{failed} picture export(s) failed");
    Ok(())
}
