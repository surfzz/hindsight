//! A picture the user puts on top of everything they capture, like a logo or a watermark. It is
//! read once with the Windows Imaging Component (PNG, JPEG, GIF, BMP, TIFF, and WebP where
//! Windows can read it), turned into premultiplied BGRA so transparency blends right, and made
//! smaller once when it is larger than it could ever be drawn.

use crate::error::{EngineError, Result};
use crate::grade::{Overlay, OverlayImage};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeHighQualityCubic,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

/// No side is kept longer than this. Half the width of a 4K video is 1920 pixels.
pub const MAX_SIDE: u32 = 1920;

static VERSION: AtomicU64 = AtomicU64::new(1);

/// The size a `w` × `h` picture is kept at: never larger than `max` on its longest side.
pub fn fit(w: u32, h: u32, max: u32) -> (u32, u32) {
    let (w, h) = (w.max(1), h.max(1));
    if w <= max && h <= max {
        return (w, h);
    }
    let k = max as f64 / w.max(h) as f64;
    (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1))
}

/// Where and how big the picture is drawn. `position` is a corner such as "bottom-right", or
/// "custom" to use `x` and `y` (0 to 1 across the video). `size` and `margin` are percentages of
/// the video's width, `opacity` runs from 0 to 1.
pub fn overlay(image: Arc<OverlayImage>, position: &str, x: f32, y: f32, size: f32, opacity: f32, margin: f32) -> Overlay {
    let (x, y) = match position {
        "top-left" => (0.0, 0.0),
        "top-right" => (1.0, 0.0),
        "bottom-left" => (0.0, 1.0),
        "custom" => (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)),
        _ => (1.0, 1.0),
    };
    Overlay {
        image,
        x,
        y,
        anchor: (x, y),
        height: size.clamp(1.0, 100.0) / 100.0,
        alpha: opacity.clamp(0.0, 1.0),
        by_width: true,
        margin: margin.clamp(0.0, 25.0) / 100.0,
    }
}

/// Reads the picture at `path`. Only the first frame of an animated GIF is used.
pub fn load(path: &Path, max_side: u32) -> Result<OverlayImage> {
    let (pixels, width, height) = decode(path, max_side).map_err(|e| {
        let code = e.code().0 as u32;
        let why = match code {
            0x8007_0002 | 0x8007_0003 => "the file is not there any more".to_string(),
            0x8007_0005 | 0x8007_0020 => "the file cannot be opened".to_string(),
            0x8898_2F50 | 0x8898_2F44 | 0x8898_2F61 => "this kind of picture cannot be read".to_string(),
            _ => e.message().to_string(),
        };
        EngineError::other(format!("Overlay picture: {why}"))
    })?;
    Ok(OverlayImage { pixels, width, height, version: VERSION.fetch_add(1, Relaxed), mips: true })
}

fn decode(path: &Path, max_side: u32) -> windows::core::Result<(Vec<u8>, u32, u32)> {
    use windows::core::Interface;
    let wide: Vec<u16> = path.as_os_str().encode_wide_null();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder =
            factory.CreateDecoderFromFilename(PCWSTR(wide.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h)?;
        // Premultiply before scaling, so see-through edges do not pick up a dark fringe.
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut source: IWICBitmapSource = converter.cast()?;
        let (tw, th) = fit(w, h, max_side);
        if (tw, th) != (w, h) {
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&source, tw, th, WICBitmapInterpolationModeHighQualityCubic)?;
            source = scaler.cast()?;
        }
        let mut pixels = vec![0u8; tw as usize * th as usize * 4];
        source.CopyPixels(std::ptr::null(), tw * 4, &mut pixels)?;
        Ok((pixels, tw, th))
    }
}

trait WideNull {
    fn encode_wide_null(&self) -> Vec<u16>;
}

impl WideNull for std::ffi::OsStr {
    fn encode_wide_null(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain(std::iter::once(0)).collect()
    }
}

// Moving pictures: animated GIF, APNG and animated WebP. Every frame is decoded once with FFmpeg,
// which knows how GIF frames build on each other, and kept premultiplied in memory, so capture
// only has to pick the frame that is due and upload it when it changes.

/// A moving picture is kept no larger than this on its longest side.
pub const ANIMATED_MAX_SIDE: u32 = 1024;
/// At most this many frames are used: 20 seconds at 30 frames a second.
pub const MAX_FRAMES: usize = 600;
/// All frames together stay under this. A longer animation is kept smaller to fit.
pub const MAX_ANIMATION_BYTES: u64 = 64 << 20;
/// Files larger than this are not read.
pub const MAX_FILE_BYTES: u64 = 50 << 20;

/// Every frame of a moving picture and when each one ends within the loop.
pub struct Animation {
    pub frames: Vec<Arc<OverlayImage>>,
    ends_ms: Vec<u32>,
}

impl Animation {
    pub fn new(frames: Vec<Arc<OverlayImage>>, durations_ms: &[u32]) -> Self {
        let mut end = 0u32;
        let ends_ms = (0..frames.len())
            .map(|i| {
                end = end.saturating_add(frame_ms(durations_ms.get(i).copied().unwrap_or(0)));
                end
            })
            .collect();
        Self { frames, ends_ms }
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// How long one pass through all frames takes.
    pub fn loop_ms(&self) -> u32 {
        self.ends_ms.last().copied().unwrap_or(0)
    }

    /// The frame shown `ms` milliseconds after the animation started. It loops forever.
    pub fn frame_at(&self, ms: u64) -> Option<&Arc<OverlayImage>> {
        let total = self.loop_ms() as u64;
        if total == 0 || self.frames.len() < 2 {
            return self.frames.first();
        }
        let t = (ms % total) as u32;
        let i = self.ends_ms.partition_point(|&end| end <= t);
        self.frames.get(i.min(self.frames.len() - 1))
    }

    /// Memory held by the frames.
    pub fn bytes(&self) -> u64 {
        self.frames.iter().map(|f| f.pixels.len() as u64).sum()
    }
}

/// Like web browsers, a frame that asks for 10 ms or less is shown for 100 ms.
fn frame_ms(asked: u32) -> u32 {
    if asked <= 10 {
        100
    } else {
        asked
    }
}

/// What a moving picture holds, read without keeping its frames.
#[derive(Debug, Clone)]
pub struct AnimationInfo {
    pub frames: usize,
    pub width: u32,
    pub height: u32,
    pub durations_ms: Vec<u32>,
    /// The size every frame is kept at.
    pub kept: (u32, u32),
}

impl AnimationInfo {
    pub fn loop_ms(&self) -> u32 {
        self.durations_ms.iter().map(|&d| frame_ms(d)).fold(0u32, u32::saturating_add)
    }
}

/// The size `frames` frames of `w` × `h` are kept at: no longer than `max_side`, and smaller when
/// they would not all fit in [`MAX_ANIMATION_BYTES`].
pub fn animation_size(w: u32, h: u32, frames: usize, max_side: u32) -> (u32, u32) {
    let (kw, kh) = fit(w, h, max_side.min(ANIMATED_MAX_SIDE));
    let bytes = frames.max(1) as u64 * kw as u64 * kh as u64 * 4;
    if bytes <= MAX_ANIMATION_BYTES {
        return (kw, kh);
    }
    let k = (MAX_ANIMATION_BYTES as f64 / bytes as f64).sqrt();
    (((kw as f64 * k).floor() as u32).max(1), ((kh as f64 * k).floor() as u32).max(1))
}

/// True when the file holds more than one frame: an animated GIF, an APNG or an animated WebP.
/// Only the file's own structure is looked at, not its name.
pub fn is_animated(bytes: &[u8]) -> bool {
    gif_frames(bytes) > 1 || is_apng(bytes) || is_animated_webp(bytes)
}

fn gif_frames(b: &[u8]) -> usize {
    if b.len() < 13 || !(b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        return 0;
    }
    let table = |packed: u8| if packed & 0x80 != 0 { 3usize << ((packed & 7) + 1) } else { 0 };
    let skip_blocks = |mut i: usize| -> Option<usize> {
        loop {
            let n = *b.get(i)? as usize;
            i += 1;
            if n == 0 {
                return Some(i);
            }
            i += n;
        }
    };
    let mut i = 13 + table(b[10]);
    let mut frames = 0;
    while let Some(&tag) = b.get(i) {
        let next = match tag {
            0x21 => skip_blocks(i + 2),
            0x2C => {
                let Some(&packed) = b.get(i + 9) else { break };
                frames += 1;
                if frames > 1 {
                    return frames;
                }
                // The descriptor, its own colors, the LZW code size, then the image data.
                skip_blocks(i + 10 + table(packed) + 1)
            }
            _ => None,
        };
        match next {
            Some(n) => i = n,
            None => break,
        }
    }
    frames
}

fn is_apng(b: &[u8]) -> bool {
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return false;
    }
    let mut i = 8usize;
    while let Some(head) = b.get(i..i + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        match &head[4..8] {
            b"acTL" => {
                return b.get(i + 8..i + 12).is_some_and(|n| u32::from_be_bytes([n[0], n[1], n[2], n[3]]) > 1)
            }
            b"IDAT" | b"IEND" => return false,
            _ => i = i.saturating_add(12).saturating_add(len),
        }
    }
    false
}

fn is_animated_webp(b: &[u8]) -> bool {
    b.len() > 20 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" && &b[12..16] == b"VP8X" && b[20] & 0x02 != 0
}

fn read_moving(path: &Path) -> Result<Option<Vec<u8>>> {
    let fail = |e: std::io::Error| {
        let why = match e.kind() {
            std::io::ErrorKind::NotFound => "the file is not there any more".to_string(),
            std::io::ErrorKind::PermissionDenied => "the file cannot be opened".to_string(),
            _ => e.to_string(),
        };
        EngineError::other(format!("Overlay picture: {why}"))
    };
    let size = std::fs::metadata(path).map_err(fail)?.len();
    if size > MAX_FILE_BYTES {
        return Err(EngineError::other(format!(
            "Overlay picture: the file is {} MB, more than the {} MB Hindsight reads. Choose a smaller file",
            size.div_ceil(1 << 20),
            MAX_FILE_BYTES >> 20
        )));
    }
    let bytes = std::fs::read(path).map_err(fail)?;
    Ok(is_animated(&bytes).then_some(bytes))
}

fn ffmpeg_run(ffmpeg: &Path, args: &[std::ffi::OsString]) -> Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    std::process::Command::new(ffmpeg)
        .args(args)
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .output()
        .map_err(|e| EngineError::other(format!("Overlay picture: FFmpeg could not start ({e})")))
}

fn ffmpeg_args(path: &Path, rest: &[&str]) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> =
        ["-hide_banner", "-nostdin", "-nostats", "-i"].iter().map(Into::into).collect();
    args.push(path.as_os_str().to_owned());
    args.extend(["-map", "0:v:0", "-fps_mode", "passthrough"].iter().map(Into::into));
    args.extend(rest.iter().map(Into::into));
    args
}

/// Reads what the moving picture at `path` holds, using FFmpeg at `ffmpeg`. `None` means the file
/// is a still picture, which [`load`] reads.
pub fn probe_animation(path: &Path, ffmpeg: &Path, max_side: u32) -> Result<Option<AnimationInfo>> {
    if read_moving(path)?.is_none() {
        return Ok(None);
    }
    probe_frames(path, ffmpeg, max_side).map(Some)
}

fn probe_frames(path: &Path, ffmpeg: &Path, max_side: u32) -> Result<AnimationInfo> {
    let limit = (MAX_FRAMES + 1).to_string();
    let out = ffmpeg_run(ffmpeg, &ffmpeg_args(path, &["-frames:v", &limit, "-vf", "showinfo", "-f", "null", "-"]))?;
    let log = String::from_utf8_lossy(&out.stderr);
    let mut starts = Vec::new();
    let mut asked = Vec::new();
    let mut size = (0u32, 0u32);
    for line in log.lines().filter(|l| l.contains("Parsed_showinfo") && l.contains(" n:")) {
        let field = |name: &str| {
            line.find(name).map(|at| line[at + name.len()..].split_whitespace().next().unwrap_or(""))
        };
        starts.push(field("pts_time:").and_then(|v| v.parse::<f64>().ok()).unwrap_or(f64::NAN));
        asked.push(field("duration_time:").and_then(|v| v.parse::<f64>().ok()).filter(|d| *d > 0.0));
        if size == (0, 0) {
            if let Some((w, h)) = field(" s:").and_then(|v| v.split_once('x')) {
                size = (w.parse().unwrap_or(0), h.parse().unwrap_or(0));
            }
        }
    }
    if starts.is_empty() || size.0 == 0 || size.1 == 0 {
        let why = log.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no frames");
        return Err(EngineError::other(format!("Overlay picture: this animation cannot be read ({why})")));
    }
    if starts.len() > MAX_FRAMES {
        return Err(EngineError::other(format!(
            "Overlay picture: the animation has more than {MAX_FRAMES} frames. Choose a shorter one"
        )));
    }
    let durations_ms = (0..starts.len())
        .map(|i| {
            let next = starts.get(i + 1).map(|n| n - starts[i]).filter(|d| d.is_finite() && *d > 0.0);
            let seconds = asked[i].or(next).unwrap_or(0.1);
            (seconds * 1000.0).round().clamp(0.0, 60_000.0) as u32
        })
        .collect();
    Ok(AnimationInfo {
        frames: starts.len(),
        width: size.0,
        height: size.1,
        durations_ms,
        kept: animation_size(size.0, size.1, starts.len(), max_side),
    })
}

/// Reads every frame of the moving picture at `path`, using FFmpeg at `ffmpeg`. `None` means the
/// file is a still picture, which [`load`] reads.
pub fn load_animation(path: &Path, ffmpeg: &Path, max_side: u32) -> Result<Option<Animation>> {
    let Some(info) = probe_animation(path, ffmpeg, max_side)? else {
        return Ok(None);
    };
    let (w, h) = info.kept;
    let frames = info.frames.to_string();
    // Premultiply before scaling, so see-through edges do not pick up a dark fringe.
    let filter = format!("format=gbrap,premultiply=inplace=1,scale={w}:{h}:flags=lanczos,format=bgra");
    let out = ffmpeg_run(
        ffmpeg,
        &ffmpeg_args(path, &["-loglevel", "error", "-frames:v", &frames, "-vf", &filter, "-f", "rawvideo", "-pix_fmt", "bgra", "-"]),
    )?;
    let frame_bytes = w as usize * h as usize * 4;
    let count = (out.stdout.len() / frame_bytes).min(info.frames);
    if count == 0 {
        let log = String::from_utf8_lossy(&out.stderr);
        let why = log.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no frames");
        return Err(EngineError::other(format!("Overlay picture: this animation cannot be read ({why})")));
    }
    let frames = out.stdout[..count * frame_bytes]
        .chunks_exact(frame_bytes)
        .map(|f| {
            let mut pixels = f.to_vec();
            // Scaling can ring a color a little above its own alpha; premultiplied colors never are.
            for p in pixels.chunks_exact_mut(4) {
                let a = p[3];
                p[0] = p[0].min(a);
                p[1] = p[1].min(a);
                p[2] = p[2].min(a);
            }
            Arc::new(OverlayImage { pixels, width: w, height: h, version: VERSION.fetch_add(1, Relaxed), mips: true })
        })
        .collect();
    Ok(Some(Animation::new(frames, &info.durations_ms[..count])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_and_custom_spots_anchor_the_picture_inside_the_video() {
        let img = Arc::new(OverlayImage { pixels: vec![0; 16], width: 2, height: 1, version: 1, mips: true });
        let content = windows::Win32::Foundation::RECT { left: 0, top: 0, right: 1000, bottom: 500 };
        let br = overlay(img.clone(), "bottom-right", 0.0, 0.0, 10.0, 1.0, 2.0).place(content);
        assert_eq!(br.map(f32::round), [880.0, 430.0, 100.0, 50.0]);
        let tl = overlay(img.clone(), "top-left", 0.0, 0.0, 10.0, 1.0, 2.0).place(content);
        assert_eq!(tl.map(f32::round), [20.0, 20.0, 100.0, 50.0]);
        let mid = overlay(img.clone(), "custom", 0.5, 0.5, 10.0, 0.5, 2.0);
        assert_eq!(mid.place(content).map(f32::round), [450.0, 225.0, 100.0, 50.0]);
        assert_eq!(mid.alpha, 0.5);
        assert_eq!(overlay(img, "nonsense", 0.0, 0.0, 10.0, 1.0, 0.0).anchor, (1.0, 1.0));
    }

    #[test]
    fn big_pictures_shrink_once_and_keep_their_shape() {
        assert_eq!(fit(400, 200, MAX_SIDE), (400, 200));
        assert_eq!(fit(4000, 2000, MAX_SIDE), (1920, 960));
        assert_eq!(fit(1000, 8000, MAX_SIDE), (240, 1920));
        assert_eq!(fit(0, 0, MAX_SIDE), (1, 1));
    }

    #[test]
    fn a_missing_file_says_so() {
        let e = load(Path::new(r"C:\definitely\not\here\logo.png"), MAX_SIDE).err().map(|e| e.to_string());
        assert!(e.as_deref().is_some_and(|m| m.contains("not there")), "{e:?}");
    }

    #[test]
    fn reads_a_png_with_transparency_premultiplied() {
        let dir = std::env::temp_dir().join(format!("hs-picture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("half.png");
        // 2×1 RGBA: opaque red, then white at half opacity.
        std::fs::write(&path, png(&[255, 0, 0, 255, 255, 255, 255, 128], 2, 1)).unwrap();
        let img = load(&path, MAX_SIDE).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((img.width, img.height), (2, 1));
        assert_eq!(&img.pixels[0..4], &[0, 0, 255, 255], "BGRA order");
        let p = &img.pixels[4..8];
        assert_eq!(p[3], 128);
        assert!(p[0].abs_diff(128) <= 1 && p[1].abs_diff(128) <= 1 && p[2].abs_diff(128) <= 1, "{p:?}");
    }

    fn frames(n: usize) -> Vec<Arc<OverlayImage>> {
        (0..n)
            .map(|i| Arc::new(OverlayImage { pixels: vec![0; 4], width: 1, height: 1, version: 100 + i as u64, mips: true }))
            .collect()
    }

    #[test]
    fn a_moving_picture_shows_each_frame_for_its_own_time_and_loops() {
        let a = Animation::new(frames(3), &[50, 100, 0]);
        // A frame that asks for no time at all shows for 100 ms, as in web browsers.
        assert_eq!(a.loop_ms(), 250);
        let at = |ms| a.frame_at(ms).map(|f| f.version);
        assert_eq!(at(0), Some(100));
        assert_eq!(at(49), Some(100));
        assert_eq!(at(50), Some(101));
        assert_eq!(at(149), Some(101));
        assert_eq!(at(150), Some(102));
        assert_eq!(at(249), Some(102));
        assert_eq!(at(250), Some(100), "loops");
        assert_eq!(at(250 * 1000 + 60), Some(101));
        assert_eq!(Animation::new(frames(1), &[0]).frame_at(12_345).map(|f| f.version), Some(100));
        assert!(Animation::new(Vec::new(), &[]).frame_at(5).is_none());
    }

    #[test]
    fn long_animations_are_kept_smaller_to_stay_within_memory() {
        assert_eq!(animation_size(220, 220, 30, MAX_SIDE), (220, 220));
        assert_eq!(animation_size(4000, 2000, 2, MAX_SIDE), (1024, 512));
        let (w, h) = animation_size(1920, 1080, MAX_FRAMES, MAX_SIDE);
        assert!(MAX_FRAMES as u64 * w as u64 * h as u64 * 4 <= MAX_ANIMATION_BYTES, "{w}x{h}");
        assert!((w as f64 / h as f64 - 1024.0 / 576.0).abs() < 0.02, "keeps its shape: {w}x{h}");
        assert!(w >= 200, "{w}");
    }

    fn gif(images: usize) -> Vec<u8> {
        let mut b = b"GIF89a".to_vec();
        b.extend_from_slice(&[1, 0, 1, 0, 0x80, 0, 0]); // 1×1, two global colors
        b.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
        b.extend_from_slice(&[0x21, 0xFF, 11]); // a looping extension
        b.extend_from_slice(b"NETSCAPE2.0");
        b.extend_from_slice(&[3, 1, 0, 0, 0]);
        for _ in 0..images {
            b.extend_from_slice(&[0x21, 0xF9, 4, 0, 10, 0, 0, 0]); // 100 ms
            b.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
            b.extend_from_slice(&[2, 2, 0x4C, 0x01, 0]);
        }
        b.push(0x3B);
        b
    }

    #[test]
    fn tells_moving_pictures_from_still_ones_by_their_contents() {
        assert!(!is_animated(&gif(1)));
        assert!(is_animated(&gif(2)));
        assert!(!is_animated(&gif(2)[..40]), "a cut-off file is not called moving");
        let still = png(&[255, 0, 0, 255], 1, 1);
        assert!(!is_animated(&still));
        // An APNG says how many frames it has before its image data.
        let mut apng = still[..33].to_vec();
        let mut actl = Vec::new();
        actl.extend_from_slice(&8u32.to_be_bytes());
        actl.extend_from_slice(b"acTL");
        actl.extend_from_slice(&2u32.to_be_bytes());
        actl.extend_from_slice(&0u32.to_be_bytes());
        actl.extend_from_slice(&[0; 4]);
        apng.extend_from_slice(&actl);
        apng.extend_from_slice(&still[33..]);
        assert!(is_animated(&apng));
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
        webp.extend_from_slice(&[0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(is_animated(&webp));
        webp[20] = 0x10;
        assert!(!is_animated(&webp), "a still WebP with transparency");
        assert!(!is_animated(b"not a picture"));
    }

    #[test]
    fn a_too_large_file_says_so() {
        let dir = std::env::temp_dir().join(format!("hs-moving-big-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.gif");
        let f = std::fs::File::create(&path).unwrap();
        f.set_len(MAX_FILE_BYTES + 1).unwrap();
        drop(f);
        let e = probe_animation(&path, Path::new("ffmpeg.exe"), MAX_SIDE).err().map(|e| e.to_string());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(e.as_deref().is_some_and(|m| m.contains("51 MB") && m.contains("50 MB")), "{e:?}");
    }

    /// Decodes a real animated GIF with the FFmpeg that ships with the app, when it is there.
    #[test]
    fn decodes_every_frame_of_an_animated_gif_with_its_timing_and_transparency() {
        let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\src-tauri\binaries\ffmpeg\ffmpeg.exe");
        if !ffmpeg.is_file() {
            eprintln!("skipped: no bundled FFmpeg");
            return;
        }
        let dir = std::env::temp_dir().join(format!("hs-moving-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moving.gif");
        // 8 frames at 10 a second; a square that moves, on a see-through background.
        let made = std::process::Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-filter_complex"])
            .arg(
                "color=c=black@0:s=64x32:r=10:d=0.8,format=rgba[bg];color=c=red:s=16x16:r=10:d=0.8,format=rgba[fg];\
                 [bg][fg]overlay=x='t*60':y=8:format=auto,split[a][b];\
                 [a]palettegen=reserve_transparent=1[p];[b][p]paletteuse=alpha_threshold=128",
            )
            .args(["-loop", "0"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        assert!(is_animated(&std::fs::read(&path).unwrap()));
        let a = load_animation(&path, &ffmpeg, MAX_SIDE).unwrap().expect("moving");
        let still = load(&path, MAX_SIDE);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(a.len(), 8);
        assert_eq!(a.loop_ms(), 800);
        assert_eq!((a.frames[0].width, a.frames[0].height), (64, 32));
        assert!(a.frames.windows(2).all(|w| w[0].version != w[1].version));
        assert_ne!(a.frames[0].pixels, a.frames[7].pixels, "the frames differ");
        let corner = &a.frames[0].pixels[0..4];
        assert_eq!(corner[3], 0, "transparency is kept: {corner:?}");
        let red = |p: &[u8]| p[0] < 24 && p[1] < 24 && p[2] > 230 && p[3] == 255;
        assert!(a.frames[0].pixels.chunks_exact(4).any(red), "red, in BGRA order");
        assert!(still.is_ok(), "the first frame still reads as a still picture");
    }

    fn png(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
        fn crc(data: &[u8]) -> u32 {
            let mut c = 0xFFFF_FFFFu32;
            for &x in data {
                c ^= x as u32;
                for _ in 0..8 {
                    c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        }
        fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let start = out.len();
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            let c = crc(&out[start..]);
            out.extend_from_slice(&c.to_be_bytes());
        }
        let mut raw = Vec::new();
        for row in rgba.chunks_exact(w as usize * 4) {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        let mut z = vec![0x78, 0x01, 1];
        z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
        z.extend_from_slice(&raw);
        let (mut a, mut b) = (1u32, 0u32);
        for &x in &raw {
            a = (a + x as u32) % 65_521;
            b = (b + a) % 65_521;
        }
        z.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::new();
        header.extend_from_slice(&w.to_be_bytes());
        header.extend_from_slice(&h.to_be_bytes());
        header.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &header);
        chunk(&mut out, b"IDAT", &z);
        chunk(&mut out, b"IEND", &[]);
        out
    }
}
