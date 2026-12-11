//! Card: Kyrie. How bright the screen is behind the glass card, so its text gets only as much
//! shadow as the backdrop needs: almost none over a dark editor, a firm one over a white page.
//!
//! The screen is read with a plain copy (no `CAPTUREBLT`), which leaves out layered windows such
//! as the card itself, so the card never measures its own glass.

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};

/// Relative luminance (WCAG) of an sRGB channel, 0 to 255.
fn linear(c: u8) -> f32 {
    let v = c as f32 / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// How bright the brighter part of each area is: the luminance that only 0.3% of its pixels pass,
/// from 0 to 1, so even thin bright ticks or letters behind the text count, but a stray pixel does
/// not.
/// `pixels` is a top-down BGRA picture `width` wide; areas are in its pixels.
pub fn brightness_of(pixels: &[u8], width: usize, areas: &[RECT]) -> Vec<f32> {
    let height = pixels.len() / 4 / width.max(1);
    let table: Vec<f32> = (0..=255u8).map(linear).collect();
    areas
        .iter()
        .map(|r| {
            let (x0, y0) = (r.left.max(0) as usize, r.top.max(0) as usize);
            let (x1, y1) = ((r.right.max(0) as usize).min(width), (r.bottom.max(0) as usize).min(height));
            let mut counts = [0u32; 101];
            let mut n = 0u32;
            for y in (y0..y1).step_by(2) {
                for x in (x0..x1).step_by(2) {
                    let k = (y * width + x) * 4;
                    let l = 0.0722 * table[pixels[k] as usize] + 0.7152 * table[pixels[k + 1] as usize] + 0.2126 * table[pixels[k + 2] as usize];
                    counts[(l * 100.0).round() as usize] += 1;
                    n += 1;
                }
            }
            if n == 0 {
                return 1.0;
            }
            let mut above = 0u32;
            for (i, c) in counts.iter().enumerate().rev() {
                above += c;
                if above as f32 > n as f32 * 0.003 {
                    return i as f32 / 100.0;
                }
            }
            0.0
        })
        .collect()
}

/// The brightness behind each area of the screen, in screen pixels, or nothing when the screen
/// cannot be read (then the card assumes a bright backdrop).
pub fn brightness(areas: &[RECT]) -> Option<Vec<f32>> {
    let l = areas.iter().map(|r| r.left).min()?;
    let t = areas.iter().map(|r| r.top).min()?;
    let r = areas.iter().map(|r| r.right).max()?;
    let b = areas.iter().map(|r| r.bottom).max()?;
    let (w, h) = (r - l, b - t);
    if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let dc = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let out = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bmp) if !bits.is_null() => {
                let old = SelectObject(dc, bmp.into());
                let copied = BitBlt(dc, 0, 0, w, h, Some(screen), l, t, SRCCOPY).is_ok();
                let result = copied.then(|| {
                    let pixels = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                    let local: Vec<RECT> = areas.iter().map(|a| RECT { left: a.left - l, top: a.top - t, right: a.right - l, bottom: a.bottom - t }).collect();
                    brightness_of(pixels, w as usize, &local)
                });
                SelectObject(dc, old);
                let _ = DeleteObject(bmp.into());
                result
            }
            _ => None,
        };
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    }
}

/// Steps a measured brightness to the card's: up at once to the next 0.05, so the text is never
/// short of shadow, but down only once it has fallen clearly, so the card does not flicker
/// between two steps.
pub fn settle(now: f32, measured: f32) -> f32 {
    let up = ((measured * 20.0).ceil() / 20.0).clamp(0.0, 1.0);
    if up >= now || now - up >= 0.1 { up } else { now }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_the_bright_marks_on_a_dark_page_and_ignores_strays() {
        let (w, h) = (100usize, 40usize);
        let mut px = vec![0u8; w * h * 4];
        fn put(px: &mut [u8], w: usize, x: usize, y: usize, v: u8) {
            let k = (y * w + x) * 4;
            px[k..k + 3].copy_from_slice(&[v, v, v]);
        }
        for y in 0..h {
            for x in 0..w {
                put(&mut px, w, x, y, 30);
            }
        }
        let all = [RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }];
        let dark = brightness_of(&px, w, &all)[0];
        assert!(dark < 0.02, "a dark page: {dark}");
        // One stray bright pixel does not count.
        put(&mut px, w, 10, 10, 255);
        assert!(brightness_of(&px, w, &all)[0] < 0.02);
        // A band of light text does.
        for y in 0..h {
            for x in 0..20 {
                put(&mut px, w, x, y, 200);
            }
        }
        let lit = brightness_of(&px, w, &all)[0];
        assert!(lit > 0.5, "light marks: {lit}");
        // Each area on its own.
        let parts = brightness_of(&px, w, &[RECT { left: 0, top: 0, right: 20, bottom: h as i32 }, RECT { left: 40, top: 0, right: 100, bottom: h as i32 }]);
        assert!(parts[0] > 0.5 && parts[1] < 0.02, "{parts:?}");
    }

    #[test]
    fn it_rises_at_once_and_falls_only_clearly() {
        assert_eq!(settle(0.2, 0.61), 0.65);
        assert_eq!(settle(0.65, 0.58), 0.65, "a small dip keeps the step");
        assert_eq!(settle(0.65, 0.4), 0.4);
        assert_eq!(settle(1.0, 0.0), 0.0);
    }
}
