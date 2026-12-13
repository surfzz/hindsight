//! Exports one real recording the way the editor does, so the output can be
//! compared with the source (ffprobe, SSIM), and checks that gaps and music
//! longer than the video set the length of the export.
//!
//! cargo run -p hindsight-media --example export_quality -- <clip.mp4> <out dir>

use hindsight_media::export::{self, ExportSettings, Format, Quality};
use hindsight_media::project::ProjectDoc;
use hindsight_media::{probe, process, CancelToken, Tools};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (source, out) = (&a[0], PathBuf::from(&a[1]));
    std::fs::create_dir_all(&out)?;
    let tools = Tools::locate(&[])?;
    let info = probe(&tools, Path::new(source))?;
    println!(
        "source {}x{} {:.2} fps, {:.1} s, {:.1} Mbps",
        info.width,
        info.height,
        info.fps,
        info.duration_ms as f64 / 1000.0,
        info.size as f64 * 8.0 / (info.duration_ms as f64 / 1000.0) / 1e6
    );
    let len = (info.duration_ms as f64 / 1000.0).min(12.0);
    let clip = |id: &str, from: f64, to: f64, gap: f64| {
        json!({"id":id,"path":source,"width":info.width,"height":info.height,"fps":info.fps,
               "audioTracks":info.audio_tracks,"in":from,"out":to,"gap":gap})
    };
    let single: ProjectDoc = serde_json::from_value(json!({
        "aspect": "16:9", "background": "black", "masterVolume": 1.0,
        "clips": [clip("a", 1.0, len - 1.0, 0.0)], "texts": [], "music": []
    }))?;

    let run = |name: &str, doc: &ProjectDoc, s: &ExportSettings| -> anyhow::Result<PathBuf> {
        let file = out.join(format!("{name}.mp4"));
        let t = Instant::now();
        let enc = export::run(&tools, doc, s, &[], &file, &CancelToken::default(), |_, _| {})?;
        let got = probe(&tools, &file)?;
        let secs = got.duration_ms as f64 / 1000.0;
        println!(
            "{name:<10} {:<12} {}x{} {:.2} fps  {:.3} s (timeline {:.3})  {:.1} Mbps  {:.1} s to export",
            enc.name,
            got.width,
            got.height,
            got.fps,
            secs,
            doc.duration(),
            got.size as f64 * 8.0 / secs / 1e6,
            t.elapsed().as_secs_f64()
        );
        Ok(file)
    };

    let settings = |resolution, fps| ExportSettings {
        resolution,
        fps,
        format: Format::H264,
        quality: Quality::High,
        bitrate_kbps: 0,
        hardware: true,
    };
    // What the dialog used to start with, and the new default.
    run("old-1080p60", &single, &settings(1080, 60))?;
    run("original", &single, &settings(0, 0))?;

    // Two clips with 2 s of empty time between them and 12 s of music.
    let music = out.join("music-12s.m4a");
    process::run(
        &tools.ffmpeg,
        &process::args([
            "-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=330:duration=12",
            "-c:a", "aac", &music.to_string_lossy(),
        ]),
        process::Priority::Interactive,
    )?;
    let gaps: ProjectDoc = serde_json::from_value(json!({
        "aspect": "16:9", "background": "black", "masterVolume": 1.0,
        "clips": [clip("a", 1.0, 4.0, 0.0), clip("b", 4.0, 7.0, 2.0)],
        "texts": [],
        "music": [{"id":"m","path":music,"start":0.0,"in":0.0,"duration":12.0,"volume":0.5,
                   "fadeIn":0.0,"fadeOut":0.0,"sourceDuration":12.0}]
    }))?;
    println!("gap project: clips end at 8.0 s, music at 12.0 s, timeline {:.3} s", gaps.duration());
    run("gap-music", &gaps, &settings(1080, 60))?;
    Ok(())
}
