use hindsight_engine::audio::{self, wasapi::Source};
use hindsight_engine::capture::CaptureMethod;
use hindsight_engine::encode::{video, EncoderPreference, VideoCodec};
use hindsight_engine::session::*;
use hindsight_engine::{d3d, targets, CaptureTarget};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

struct Logger;
impl log::Log for Logger {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        eprintln!("[{}] {}", r.level(), r.args());
    }
    fn flush(&self) {}
}

fn cpu_seconds() -> f64 {
    unsafe {
        let (mut a, mut b, mut k, mut u) = Default::default();
        let _ = GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u);
        let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64;
        (f(k) + f(u)) / 1e7
    }
}

fn memory_mb() -> f64 {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS::default();
        let _ = GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut c,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        );
        c.WorkingSetSize as f64 / 1048576.0
    }
}

fn list() {
    println!("adapters");
    for (_, a) in d3d::adapters().unwrap_or_default() {
        println!("  {} ({} MB)", a.name, a.dedicated_memory >> 20);
    }
    println!("monitors");
    for m in targets::monitors() {
        println!(
            "  {} {} {}x{}@{} primary={}",
            m.device, m.name, m.width, m.height, m.refresh, m.primary
        );
    }
    println!("windows");
    let all = targets::windows();
    for w in &all {
        println!(
            "  {:>8} {:<24} {:<24} {}x{} game={} sure={} fullscreen={}",
            w.hwnd, w.app, w.exe, w.width, w.height, w.is_game, w.certain, w.fullscreen
        );
    }
    match targets::running_game(&all, None) {
        Some(w) => println!("automatic pick: {} ({})", w.app, w.exe),
        None => println!("automatic pick: none, waiting for a game"),
    }
    println!("encoders");
    for e in video::list_encoders() {
        println!("  {} [{}]", e.label, e.name);
    }
    println!("microphones");
    for d in audio::list_microphones().unwrap_or_default() {
        println!("  {}{}", d.name, if d.is_default { " (default)" } else { "" });
    }
    for (name, made_up, used) in audio::devices::describe_outputs() {
        println!("  output {name}: virtual={made_up} in use={used}");
    }
    println!("outputs");
    for d in audio::list_outputs().unwrap_or_default() {
        println!("  {}{}", d.name, if d.is_default { " (default)" } else { "" });
    }
}

fn watch() {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    let seen = Arc::new(AtomicU32::new(0));
    let s = seen.clone();
    let watcher = targets::ForegroundWatcher::start(move || {
        s.fetch_add(1, Relaxed);
    });
    std::thread::sleep(Duration::from_secs(40));
    drop(watcher);
    println!("foreground changes seen: {}", seen.load(Relaxed));
}

fn main() {
    let _ = log::set_logger(&Logger);
    log::set_max_level(log::LevelFilter::Info);
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("list") => list(),
        Some("watch") => watch(),
        Some("outputs") => {
            for d in audio::list_outputs().unwrap_or_default() {
                println!("{}	{}", d.id, d.name);
            }
            for (name, virt, used) in audio::devices::describe_outputs() {
                println!("{name}: virtual {virt}, in use {used}");
            }
        }
        Some("tone") => tone(&args[1..]),
        Some("record") => {
            if let Err(e) = record(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        _ => eprintln!("usage: engine-cli list | record [options]"),
    }
}

fn tone(args: &[String]) {
    let device = args.first().cloned().unwrap_or_default();
    let hz: f32 = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(440.0);
    let secs: f32 = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(5.0);
    let db: f32 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(-30.0);
    let rate = 48_000u32;
    let amp = 10f32.powf(db / 20.0) * 32767.0;
    let n = (secs * rate as f32) as usize;
    let mut file = Vec::new();
    let data_len = (n * 4) as u32;
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + data_len).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&2u16.to_le_bytes());
    file.extend_from_slice(&rate.to_le_bytes());
    file.extend_from_slice(&(rate * 4).to_le_bytes());
    file.extend_from_slice(&4u16.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..n {
        let v = ((i as f32 / rate as f32 * hz * std::f32::consts::TAU).sin() * amp) as i16;
        file.extend_from_slice(&v.to_le_bytes());
        file.extend_from_slice(&v.to_le_bytes());
    }
    let wav = audio::player::Wav::parse(&file).expect("wav");
    if let Err(e) = audio::player::play(&wav, &device) {
        eprintln!("error: {e}");
    }
}

fn record(args: &[String]) -> hindsight_engine::Result<()> {
    let get = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let has = |k: &str| args.iter().any(|a| a == k);
    let num = |k: &str, d: f64| get(k).and_then(|v| v.parse().ok()).unwrap_or(d);

    let mut pid = 0;
    let target = match get("--window") {
        Some(title) => {
            let w = targets::windows()
                .into_iter()
                .find(|w| w.title.contains(&title))
                .ok_or(hindsight_engine::EngineError::TargetGone)?;
            pid = w.pid;
            CaptureTarget::Window { hwnd: w.hwnd }
        }
        None => CaptureTarget::Monitor {
            device: get("--monitor"),
        },
    };
    let out = PathBuf::from(get("--out").unwrap_or_else(|| ".".into()));
    let replay = num("--replay", 0.0) as u32;
    let config = SessionConfig {
        video: VideoConfig {
            target,
            method: match get("--method").as_deref() {
                Some("dda") => CaptureMethod::DesktopDuplication,
                Some("wgc") => CaptureMethod::GraphicsCapture,
                _ => CaptureMethod::Auto,
            },
            max_height: get("--height").and_then(|v| v.parse().ok()),
            fps: num("--fps", 60.0) as u32,
            codec: match get("--codec").as_deref() {
                Some("hevc") => VideoCodec::Hevc,
                _ => VideoCodec::H264,
            },
            encoder: match get("--encoder").as_deref() {
                Some("software") => EncoderPreference::Software,
                _ => EncoderPreference::Auto,
            },
            bitrate_kbps: num("--bitrate", 20_000.0) as u32,
            quality_vs_speed: num("--quality", 50.0) as u32,
            gop_seconds: 1,
            min_qp: num("--min-qp", 0.0) as u32,
            cursor: true,
            gpu_priority: num("--gpu-priority", 7.0) as i32,
            grade: hindsight_engine::grade::Grade {
                brightness: num("--brightness", 1.0) as f32,
                contrast: num("--contrast", 1.0) as f32,
                saturation: num("--saturation", 1.0) as f32,
                lut: get("--lut").map(|path| {
                    let lut = hindsight_engine::lut::read(std::path::Path::new(&path), None)
                        .unwrap_or_else(|e| panic!("--lut: {e}"));
                    std::sync::Arc::new(hindsight_engine::lut::GpuLut::new(
                        &lut.table,
                        num("--lut-strength", 1.0) as f32,
                    ))
                }),
            },
        },
        audio: AudioConfig {
            desktop: match get("--audio").as_deref() {
                Some("process") => Some(Source::Process(num("--audio-pid", pid as f64) as u32)),
                Some("system") => Some(Source::Loopback(None)),
                Some("all") => Some(Source::AllButUs),
                _ => None,
            },
            microphone: if has("--stand-in") {
                Some(Source::Loopback(None))
            } else {
                has("--mic").then_some(Source::Microphone(None))
            },
            mic_muted: false,
            desktop_gain: 1.0,
            mic_gain: 1.0,
            tracks: match get("--tracks").as_deref() {
                Some("3") => AudioTracks::MixedAndSeparate,
                Some("2") => AudioTracks::Separate,
                _ => AudioTracks::Mixed,
            },
            bitrate_kbps: 192,
        },
        buffer: Some(BufferConfig {
            seconds: replay.max(5),
            max_bytes: 1 << 30,
            storage: match get("--disk") {
                Some(d) => BufferStorage::Disk(d.into()),
                None => BufferStorage::Memory,
            },
        }),
    };
    let rec = Recorder::start(
        config,
        Arc::new(|e| eprintln!("event: {e:?}")),
    )?;
    println!("{}", serde_json::to_string(rec.info()).unwrap_or_default());
    if let Some(file) = get("--picture") {
        use hindsight_engine::picture;
        let path = std::path::Path::new(&file);
        // A moving picture needs FFmpeg, given with --ffmpeg or found on PATH like the app finds it.
        let ffmpeg = get("--ffmpeg").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("ffmpeg.exe"));
        let started = std::time::Instant::now();
        let frames = picture::load_animation(path, &ffmpeg, picture::MAX_SIDE)?.map(Arc::new);
        let image = match &frames {
            Some(a) => {
                println!(
                    "picture: moving, {} frames, {} ms loop, {}x{}, {:.1} MB, read in {} ms",
                    a.len(),
                    a.loop_ms(),
                    a.frames[0].width,
                    a.frames[0].height,
                    a.bytes() as f64 / 1048576.0,
                    started.elapsed().as_millis()
                );
                a.frames[0].clone()
            }
            None => {
                let image = picture::load(path, picture::MAX_SIDE)?;
                println!("picture: {}x{}", image.width, image.height);
                Arc::new(image)
            }
        };
        rec.set_moving_picture(
            Some(picture::overlay(
                image,
                &get("--picture-at").unwrap_or_else(|| "bottom-right".into()),
                num("--picture-x", 0.5) as f32,
                num("--picture-y", 0.5) as f32,
                num("--picture-size", 12.0) as f32,
                num("--picture-opacity", 1.0) as f32,
                num("--picture-margin", 2.0) as f32,
            )),
            frames,
        );
    }
    // A folder of input overlay pictures, shown one after another while recording, like the app
    // hands the capture a new picture whenever a key or the mouse changes.
    let mut input_frames: Vec<Arc<hindsight_engine::grade::OverlayImage>> = Vec::new();
    if let Some(dir) = get("--input-frames") {
        let mut files: Vec<_> = std::fs::read_dir(&dir)?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "png")).collect();
        files.sort();
        for f in files {
            input_frames.push(Arc::new(hindsight_engine::picture::load(&f, hindsight_engine::picture::MAX_SIDE)?));
        }
        println!("input frames: {}", input_frames.len());
    }
    let input_file = get("--input-image").or_else(|| (!input_frames.is_empty()).then(String::new));
    let mut input_slot: Option<hindsight_engine::grade::Overlay> = None;
    if let Some(file) = input_file {
        // The input overlay's own slot, placed the way the app places it: a picture drawn for a
        // 1080p frame, at the bottom left unless asked otherwise.
        let image = match input_frames.first() {
            Some(first) => first.clone(),
            None => Arc::new(hindsight_engine::picture::load(std::path::Path::new(&file), hindsight_engine::picture::MAX_SIDE)?),
        };
        println!("input overlay: {}x{}", image.width, image.height);
        let (x, ax, y, ay) = match get("--input-at").as_deref() {
            Some("top-left") => (0.018, 0.0, 0.03, 0.0),
            Some("top-right") => (0.982, 1.0, 0.03, 0.0),
            Some("bottom-right") => (0.982, 1.0, 0.97, 1.0),
            _ => (0.018, 0.0, 0.97, 1.0),
        };
        let height = image.height as f32 / num("--input-base", 1080.0) as f32;
        let slot = hindsight_engine::grade::Overlay {
            image,
            x,
            y,
            anchor: (ax, ay),
            height,
            alpha: num("--input-opacity", 0.9) as f32,
            by_width: false,
            margin: 0.0,
        };
        rec.set_input(Some(slot.clone()));
        input_slot = Some(slot);
    }
    let seconds = num("--seconds", 10.0);
    if let Some(file) = get("--sound") {
        let beside = has("--beside");
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            let data = std::fs::read(file).expect("file");
            let wav = audio::player::Wav::parse(&data).expect("16-bit wav");
            let outputs = audio::list_outputs().unwrap_or_default();
            let default = outputs.iter().find(|d| d.is_default).map(|d| d.id.clone()).unwrap_or_default();
            let device = if beside { audio::devices::beside(None).unwrap_or(default) } else { default };
            println!("played: {:?}", audio::player::play(&wav, &device).is_ok());
        });
    }
    let manual = get("--manual");
    if let Some(name) = &manual {
        rec.start_recording(&out.join(name))?;
    }
    let pause = has("--pause");
    std::thread::sleep(Duration::from_millis(1000));
    let cpu0 = cpu_seconds();
    let s0 = rec.stats();
    let t0 = std::time::Instant::now();
    if pause {
        std::thread::sleep(Duration::from_secs_f64(seconds / 3.0));
        rec.pause_recording(true)?;
        std::thread::sleep(Duration::from_secs_f64(seconds / 3.0));
        rec.pause_recording(false)?;
        std::thread::sleep(Duration::from_secs_f64(seconds / 3.0));
    } else if let (Some(slot), false) = (&input_slot, input_frames.is_empty()) {
        let every = Duration::from_secs_f64(1.0 / num("--input-fps", 60.0).max(1.0));
        let mut i = 0usize;
        while t0.elapsed().as_secs_f64() < seconds {
            let image = input_frames[i % input_frames.len()].clone();
            rec.set_input(Some(hindsight_engine::grade::Overlay { image, ..slot.clone() }));
            i += 1;
            std::thread::sleep(every);
        }
        println!("input frames shown: {i}");
    } else {
        std::thread::sleep(Duration::from_secs_f64(seconds));
    }
    let wall = t0.elapsed().as_secs_f64();
    let cpu = cpu_seconds() - cpu0;
    let s1 = rec.stats();
    let buffer = rec.buffer_info();
    println!(
        "{{\"wall\":{:.2},\"cpuPercentOfOneCore\":{:.2},\"memoryMb\":{:.1},\"encodedFps\":{:.2},\"sessionFps\":{:.2},\"targetLost\":{},\"captured\":{},\"repeated\":{},\"droppedEncoder\":{},\"droppedLate\":{},\"mbps\":{:.2},\"frameCpuUs\":{},\"bufferSeconds\":{:.2},\"bufferMb\":{:.1},\"bufferRamMb\":{:.1},\"desktopPeak\":{:.4},\"micPeak\":{:.4}}}",
        wall,
        cpu / wall * 100.0,
        memory_mb(),
        (s1.encoded - s0.encoded) as f64 / wall,
        s1.encoded as f64 / rec.uptime_seconds(),
        !rec.is_running(),
        s1.captured,
        s1.repeated,
        s1.dropped_encoder,
        s1.dropped_late,
        (s1.video_bytes - s0.video_bytes) as f64 * 8.0 / wall / 1e6,
        s1.frame_cpu_us,
        buffer.seconds,
        buffer.bytes as f64 / 1048576.0,
        buffer.memory_bytes as f64 / 1048576.0,
        s1.desktop_level,
        s1.mic_level,
    );
    if replay > 0 {
        if let Some(r) = rec.replay() {
            let path = out.join(get("--replay-name").unwrap_or_else(|| "replay.mp4".into()));
            let t = std::time::Instant::now();
            let f = r.save(replay, false, &path)?;
            println!(
                "{{\"replayMs\":{},\"bytes\":{},\"saveTookMs\":{}}}",
                f.duration_ms,
                f.bytes,
                t.elapsed().as_millis()
            );
        }
    }
    if let (Some(r), Some(wait)) = (rec.replay(), get("--again").and_then(|v| v.parse().ok())) {
        std::thread::sleep(Duration::from_secs_f64(wait));
        println!("{{\"available\":{:.2}}}", r.available(true));
        let f = r.save(replay, true, &out.join("again.mp4"))?;
        let b = rec.buffer_info();
        println!("{{\"againMs\":{},\"bytes\":{},\"bufferSecondsLeft\":{:.2}}}", f.duration_ms, f.bytes, b.seconds);
    }
    if manual.is_some() {
        let t = std::time::Instant::now();
        let f = rec.stop_recording()?;
        println!(
            "{{\"recordingMs\":{},\"bytes\":{},\"stopTookMs\":{}}}",
            f.duration_ms,
            f.bytes,
            t.elapsed().as_millis()
        );
    }
    rec.stop();
    Ok(())
}
