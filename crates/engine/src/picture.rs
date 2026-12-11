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
