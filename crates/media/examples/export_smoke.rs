use hindsight_media::export::{self, ExportSettings, Format, Quality, RenderedText};
use hindsight_media::project::ProjectDoc;
use hindsight_media::{assets, probe, process, trim, CancelToken, Tools};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Instant;

struct Logger;
impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{}] {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}

fn main() -> anyhow::Result<()> {
    let _ = log::set_logger(&Logger);
    log::set_max_level(log::LevelFilter::Warn);
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (one, two, out) = (&a[0], &a[1], PathBuf::from(&a[2]));
    std::fs::create_dir_all(&out)?;
    let tools = Tools::locate(&[])?;
    let i1 = probe(&tools, Path::new(one))?;
    let i2 = probe(&tools, Path::new(two))?;
    println!("a: {i1:?}\nb: {i2:?}");

    let t = Instant::now();
    assets::thumbnail(
        &tools,
        Path::new(one),
        1000,
        &out.join("thumb.jpg"),
        process::Priority::Interactive,
    )?;
    println!("thumbnail {} ms", t.elapsed().as_millis());
    let t = Instant::now();
    let f = assets::filmstrip(&tools, Path::new(one), &i1, 20, &out.join("strip.jpg"))?;
    println!("filmstrip {} ms {f:?}", t.elapsed().as_millis());
    let t = Instant::now();
    assets::waveform(&tools, Path::new(one), Some(0), &out.join("wave.bin"))?;
    println!(
        "waveform {} ms, {} peaks",
        t.elapsed().as_millis(),
        std::fs::metadata(out.join("wave.bin"))?.len()
    );

    let png = out.join("text.png");
    process::run(
        &tools.ffmpeg,
        &process::args([
            "-v", "error", "-y", "-f", "lavfi", "-i", "color=c=red@0.8:s=400x80,format=rgba",
            "-frames:v", "1", &png.to_string_lossy(),
        ]),
        process::Priority::Interactive,
    )?;
    let music = out.join("music.mp3");
    process::run(
        &tools.ffmpeg,
        &process::args([
            "-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=220:duration=3",
            &music.to_string_lossy(),
        ]),
        process::Priority::Interactive,
    )?;

    let doc: ProjectDoc = serde_json::from_value(json!({
        "aspect": "16:9",
        "background": "black",
        "masterVolume": 1.0,
        "clips": [
            {"id":"1","path":one,"width":i1.width,"height":i1.height,"fps":i1.fps,"audioTracks":i1.audio_tracks,
             "in":0.5,"out":3.5,"speed":1.0,"volume":1.0,"fadeIn":0.4},
            {"id":"2","path":two,"width":i2.width,"height":i2.height,"fps":i2.fps,"audioTracks":i2.audio_tracks,
             "in":0.0,"out":2.0,"speed":0.5,"volume":0.5,"transition":{"type":"crossfade","duration":0.5},
             "crop":{"x":0.1,"y":0.1,"w":0.8,"h":0.8}},
            {"id":"3","path":one,"width":i1.width,"height":i1.height,"fps":i1.fps,"audioTracks":i1.audio_tracks,
             "in":1.0,"out":4.0,"speed":2.0,"muted":true},
            {"id":"4","path":two,"width":i2.width,"height":i2.height,"fps":i2.fps,"audioTracks":i2.audio_tracks,
             "in":0.2,"out":2.2,"speed":1.0,"fadeOut":0.5,"scale":0.6,"offsetX":0.1,"transition":{"type":"slideLeft","duration":0.4}},
        ],
        "texts": [{"id":"t","start":1.0,"duration":2.0,"fade":0.3}],
        "music": [{"id":"m","path":music,"start":0.5,"in":0.0,"duration":6.0,"volume":0.4,"fadeIn":0.5,"fadeOut":0.5,"sourceDuration":3.0}]
    }))?;
    let texts = [RenderedText {
        id: "t".into(),
        image: png,
        x: 0.3,
        y: 0.8,
        w: 0.4,
        h: 0.08,
    }];
    let expect = doc.duration();
    println!("project length {expect:.3} s");

    let variants = [
        ("mp4-1080p60", "16:9", "black", 1080, 60, Format::H264, true),
        ("hevc-1440p60", "16:9", "black", 1440, 60, Format::Hevc, true),
        ("webm-720p30", "16:9", "black", 720, 30, Format::Webm, true),
        ("vertical-blur-1080p60", "9:16", "blur", 1080, 60, Format::H264, true),
        ("square-720p30", "1:1", "blur", 720, 30, Format::H264, true),
        ("uhd-60", "16:9", "black", 2160, 60, Format::H264, true),
        ("software-720p60", "16:9", "black", 720, 60, Format::H264, false),
        ("vp9-720p30", "16:9", "black", 720, 30, Format::Webm, false),
    ];
    for (name, aspect, bg, res, fps, format, hardware) in variants {
        let mut d = doc.clone();
        d.aspect = aspect.into();
        d.background = if bg == "blur" {
            hindsight_media::project::Background::Blur
        } else {
            hindsight_media::project::Background::Black
        };
        let s = ExportSettings {
            resolution: res,
            fps,
            format,
            quality: Quality::Medium,
            bitrate_kbps: 0,
            hardware,
        };
        let file = out.join(format!("{name}.{}", export::extension(format)));
        let t = Instant::now();
        let enc = export::run(
            &tools,
            &d,
            &s,
            &texts,
            &file,
            &CancelToken::default(),
            |_, _| {},
        )?;
        let took = t.elapsed().as_secs_f64();
        let info = probe(&tools, &file)?;
        let estimate = export::estimate_bytes(&d, &s);
        println!(
            "{name:<24} {:<14} {:>4}x{:<4} {:>5.2} fps  {:>6.3} s (want {:.3})  {:>6.2} MB (est {:.2})  {:.2} s = {:.1}x realtime",
            enc.name,
            info.width,
            info.height,
            info.fps,
            info.duration_ms as f64 / 1000.0,
            expect,
            info.size as f64 / 1e6,
            estimate as f64 / 1e6,
            took,
            expect / took
        );
        assert!((info.duration_ms as f64 / 1000.0 - expect).abs() < 0.12, "length is off");
        assert_eq!((info.width as u32, info.height as u32), d.frame_size(res));
    }

    let cancel = CancelToken::default();
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        c2.cancel();
    });
    let file = out.join("cancelled.mp4");
    let s = ExportSettings {
        resolution: 2160,
        fps: 60,
        format: Format::H264,
        quality: Quality::High,
        bitrate_kbps: 0,
        hardware: false,
    };
    let r = export::run(&tools, &doc, &s, &texts, &file, &cancel, |_, _| {});
    println!("cancel -> {:?}, leftovers: {}", r.err().map(|e| e.to_string()),
        std::fs::read_dir(&out)?.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "part")).count());

    let token = CancelToken::default();
    let marks: std::sync::Arc<std::sync::Mutex<Vec<(u128, f64)>>> = Default::default();
    let (t2, start) = (token.clone(), Instant::now());
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(3500));
        t2.set_paused(true);
        std::thread::sleep(std::time::Duration::from_millis(3000));
        t2.set_paused(false);
    });
    let m = marks.clone();
    export::run(&tools, &doc, &s, &texts, &out.join("paused.mp4"), &token, move |p, _| {
        m.lock().unwrap().push((start.elapsed().as_millis(), p));
    })?;
    let marks = marks.lock().unwrap();
    let gap = marks.windows(2).map(|w| w[1].0 - w[0].0).max().unwrap_or(0);
    println!("pause: longest silence {gap} ms, finished at {:.0}%", marks.last().unwrap().1 * 100.0);
    assert!(gap > 2000, "the export did not pause");

    for lossless in [true, false] {
        let file = out.join(format!("trim-{lossless}.mp4"));
        let t = Instant::now();
        trim::trim(
            &tools, Path::new(one), &i1, 1500, 3500, lossless, &file,
            &CancelToken::default(), |_| {},
        )?;
        let info = probe(&tools, &file)?;
        println!("trim lossless={lossless}: {} ms long, took {} ms", info.duration_ms, t.elapsed().as_millis());
    }
    Ok(())
}
