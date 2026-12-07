use super::media::{Art, Song};
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Notch,
    Card,
    Pill,
}

impl Style {
    pub fn parse(s: &str) -> Self {
        match s {
            "card" => Style::Card,
            "pill" => Style::Pill,
            _ => Style::Notch,
        }
    }

    pub fn size(self) -> (f32, f32) {
        match self {
            Style::Notch => (396.0, 62.0),
            Style::Card => (380.0, 96.0),
            Style::Pill => (300.0, 50.0),
        }
    }
}

pub struct Opts {
    pub style: Style,
    pub art: bool,
    pub progress: bool,
    pub tint: [f32; 3],
}

pub struct Pixels {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn c(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn v(x: f32, y: f32) -> windows_numerics::Vector2 {
    windows_numerics::Vector2 { X: x, Y: y }
}

fn rr(l: f32, t: f32, r: f32, b: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: l, top: t, right: r, bottom: b },
        radiusX: radius,
        radiusY: radius,
    }
}

pub fn bars(beat: f32, playing: bool) -> [f32; 5] {
    let speeds = [5.3, 7.1, 4.4, 6.2, 5.7];
    let phases = [0.0, 1.3, 2.1, 0.7, 2.9];
    std::array::from_fn(|i| {
        if playing {
            0.3 + 0.7 * ((beat * speeds[i] + phases[i]).sin() * 0.5 + 0.5)
        } else {
            0.22
        }
    })
}

struct Painter<'a> {
    rt: &'a ID2D1RenderTarget,
    factory: &'a ID2D1Factory,
    dw: &'a IDWriteFactory,
}

impl Painter<'_> {
    unsafe fn brush(&self, color: D2D1_COLOR_F) -> Result<ID2D1Brush> {
        self.rt.CreateSolidColorBrush(&color, None)?.cast()
    }

    unsafe fn text(&self, s: &str, size: f32, weight: i32, rect: D2D_RECT_F, color: D2D1_COLOR_F) -> Result<()> {
        let f = self.dw.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            DWRITE_FONT_WEIGHT(weight),
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-us"),
        )?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
        f.SetTrimming(
            &DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            },
            &sign,
        )?;
        let wide: Vec<u16> = s.encode_utf16().collect();
        let b = self.brush(color)?;
        self.rt
            .DrawText(&wide, &f, &rect, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        Ok(())
    }

    unsafe fn art(&self, art: Option<&Art>, rect: D2D_RECT_F, radius: f32, tint: [f32; 3]) -> Result<()> {
        let shape = D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius };
        if let Some(a) = art {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bitmap = self.rt.CreateBitmap(
                D2D_SIZE_U { width: a.width, height: a.height },
                Some(a.pixels.as_ptr() as _),
                a.width * 4,
                &props,
            )?;
            let brush = self.rt.CreateBitmapBrush(&bitmap, None, None)?;
            let sx = (rect.right - rect.left) / a.width as f32;
            let sy = (rect.bottom - rect.top) / a.height as f32;
            brush.SetTransform(&(windows_numerics::Matrix3x2::scale(sx, sy) * windows_numerics::Matrix3x2::translation(rect.left, rect.top)));
            let b: ID2D1Brush = brush.cast()?;
            self.rt.FillRoundedRectangle(&shape, &b);
        } else {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: c(tint[0], tint[1], tint[2], 1.0) },
                D2D1_GRADIENT_STOP { position: 1.0, color: c(tint[0] * 0.35, tint[1] * 0.35, tint[2] * 0.35, 1.0) },
            ];
            let coll = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let g = self.rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: v(rect.left, rect.top),
                    endPoint: v(rect.right, rect.bottom),
                },
                None,
                &coll,
            )?;
            let b: ID2D1Brush = g.cast()?;
            self.rt.FillRoundedRectangle(&shape, &b);
            let (cx, cy) = ((rect.left + rect.right) / 2.0, (rect.top + rect.bottom) / 2.0);
            let r = (rect.right - rect.left) * 0.3;
            self.rt.FillEllipse(&D2D1_ELLIPSE { point: v(cx, cy), radiusX: r, radiusY: r }, &self.brush(c(0.04, 0.04, 0.05, 0.85))?);
            self.rt.FillEllipse(&D2D1_ELLIPSE { point: v(cx, cy), radiusX: r * 0.28, radiusY: r * 0.28 }, &self.brush(c(tint[0], tint[1], tint[2], 1.0))?);
        }
        self.rt
            .DrawRoundedRectangle(&shape, &self.brush(c(1.0, 1.0, 1.0, 0.12))?, 1.0, None);
        Ok(())
    }

    unsafe fn bars(&self, x: f32, cy: f32, height: f32, levels: [f32; 5], count: usize, width: f32, tint: [f32; 3]) -> Result<()> {
        let b = self.brush(c(tint[0], tint[1], tint[2], 1.0))?;
        for (i, l) in levels.iter().take(count).enumerate() {
            let h = (height * l).max(width);
            let left = x + i as f32 * width * 2.0;
            self.rt.FillRoundedRectangle(&rr(left, cy - h / 2.0, left + width, cy + h / 2.0, width / 2.0), &b);
        }
        Ok(())
    }

    unsafe fn progress(&self, l: f32, r: f32, y: f32, thick: f32, fraction: f32, tint: [f32; 3]) -> Result<()> {
        let track = self.brush(c(1.0, 1.0, 1.0, 0.16))?;
        self.rt.FillRoundedRectangle(&rr(l, y, r, y + thick, thick / 2.0), &track);
        let fill = self.brush(c(tint[0], tint[1], tint[2], 1.0))?;
        let right = l + (r - l) * fraction.clamp(0.0, 1.0);
        if right > l + 0.5 {
            self.rt.FillRoundedRectangle(&rr(l, y, right, y + thick, thick / 2.0), &fill);
        }
        Ok(())
    }

    unsafe fn notch_shape(&self, w: f32, h: f32) -> Result<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
        let ear = 18.0;
        let corner = 20.0;
        let g = self.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        s.BeginFigure(v(0.0, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        s.AddLine(v(w, 0.0));
        s.AddArc(&D2D1_ARC_SEGMENT {
            point: v(w - ear, ear),
            size: D2D_SIZE_F { width: ear, height: ear },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        s.AddLine(v(w - ear, h - corner));
        s.AddArc(&D2D1_ARC_SEGMENT {
            point: v(w - ear - corner, h),
            size: D2D_SIZE_F { width: corner, height: corner },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        s.AddLine(v(ear + corner, h));
        s.AddArc(&D2D1_ARC_SEGMENT {
            point: v(ear, h - corner),
            size: D2D_SIZE_F { width: corner, height: corner },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        s.AddLine(v(ear, ear));
        s.AddArc(&D2D1_ARC_SEGMENT {
            point: v(0.0, 0.0),
            size: D2D_SIZE_F { width: ear, height: ear },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        s.Close()?;
        Ok(g)
    }
}

fn fraction(song: &Song) -> f32 {
    if song.duration > 0.5 {
        (song.position / song.duration) as f32
    } else {
        0.0
    }
}

unsafe fn paint(p: &Painter, song: &Song, art: Option<&Art>, o: &Opts, beat: f32) -> Result<()> {
    let (w, h) = o.style.size();
    let t = o.tint;
    let white = c(0.97, 0.97, 0.98, 1.0);
    let dim = c(0.97, 0.97, 0.98, 0.62);
    let levels = bars(beat, song.playing);
    let artist = if song.artist.trim().is_empty() { song.app.clone() } else { song.artist.clone() };
    match o.style {
        Style::Notch => {
            let shape = p.notch_shape(w, h)?;
            p.rt.FillGeometry(&shape, &p.brush(c(0.043, 0.047, 0.055, 0.96))?, None);
            let mut x = 18.0 + 12.0;
            if o.art {
                p.art(art, D2D_RECT_F { left: x, top: 9.0, right: x + 40.0, bottom: 49.0 }, 9.0, t)?;
                x += 52.0;
            }
            let right = w - 18.0 - 46.0;
            p.text(&song.title, 14.0, 600, D2D_RECT_F { left: x, top: 8.0, right, bottom: 29.0 }, white)?;
            p.text(&artist, 12.0, 400, D2D_RECT_F { left: x, top: 28.0, right, bottom: 46.0 }, dim)?;
            p.bars(w - 18.0 - 36.0, 28.0, 20.0, levels, 4, 3.0, t)?;
            if o.progress {
                p.progress(x, w - 18.0 - 16.0, h - 9.0, 2.5, fraction(song), t)?;
            }
        }
        Style::Card => {
            let body = rr(0.5, 0.5, w - 0.5, h - 0.5, 20.0);
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: c(t[0] * 0.42, t[1] * 0.42, t[2] * 0.42, 0.9) },
                D2D1_GRADIENT_STOP { position: 1.0, color: c(0.05, 0.055, 0.07, 0.86) },
            ];
            let coll = p.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let g = p.rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v(0.0, 0.0), endPoint: v(w, h) },
                None,
                &coll,
            )?;
            let gb: ID2D1Brush = g.cast()?;
            p.rt.FillRoundedRectangle(&body, &gb);
            p.rt.DrawRoundedRectangle(&body, &p.brush(c(1.0, 1.0, 1.0, 0.14))?, 1.0, None);
            let mut x = 12.0;
            if o.art {
                p.art(art, D2D_RECT_F { left: 12.0, top: 12.0, right: 84.0, bottom: 84.0 }, 14.0, t)?;
                x = 100.0;
            }
            let right = w - 60.0;
            p.text(&song.title, 17.0, 650, D2D_RECT_F { left: x, top: 14.0, right, bottom: 40.0 }, white)?;
            p.text(&artist.to_uppercase(), 11.5, 500, D2D_RECT_F { left: x, top: 40.0, right, bottom: 58.0 }, c(t[0] * 0.5 + 0.5, t[1] * 0.5 + 0.5, t[2] * 0.5 + 0.5, 0.85))?;
            p.bars(w - 48.0, h / 2.0 - 6.0, 30.0, levels, 5, 3.5, [t[0] * 0.4 + 0.6, t[1] * 0.4 + 0.6, t[2] * 0.4 + 0.6])?;
            if o.progress {
                p.progress(x, w - 24.0, h - 24.0, 4.0, fraction(song), [t[0] * 0.5 + 0.5, t[1] * 0.5 + 0.5, t[2] * 0.5 + 0.5])?;
            }
        }
        Style::Pill => {
            let body = rr(0.5, 0.5, w - 0.5, h - 0.5, h / 2.0);
            p.rt.FillRoundedRectangle(&body, &p.brush(c(0.05, 0.055, 0.065, 0.9))?);
            p.rt.DrawRoundedRectangle(&body, &p.brush(c(1.0, 1.0, 1.0, 0.11))?, 1.0, None);
            let mut x = 18.0;
            if o.art {
                p.art(art, D2D_RECT_F { left: 7.0, top: 7.0, right: 43.0, bottom: 43.0 }, 18.0, t)?;
                x = 52.0;
            }
            let right = w - 44.0;
            p.text(&song.title, 13.0, 600, D2D_RECT_F { left: x, top: 6.0, right, bottom: 25.0 }, white)?;
            p.text(&artist, 11.0, 400, D2D_RECT_F { left: x, top: 24.0, right, bottom: 41.0 }, dim)?;
            p.bars(w - 34.0, h / 2.0, 18.0, levels, 4, 2.5, t)?;
        }
    }
    Ok(())
}

pub fn render(song: &Song, art: Option<&Art>, o: &Opts, scale: f32, beat: f32) -> Option<Pixels> {
    let (dw, dh) = o.style.size();
    let width = (dw * scale).ceil() as i32;
    let height = (dh * scale).ceil() as i32;
    if width <= 0 || height <= 0 || width > 4096 || height > 4096 {
        return None;
    }
    unsafe {
        let dc = CreateCompatibleDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bitmap.into());
        let result = (|| -> Result<Vec<u8>> {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target: ID2D1DCRenderTarget = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * scale,
                dpiY: 96.0 * scale,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            })?;
            target.BindDC(dc, &RECT { left: 0, top: 0, right: width, bottom: height })?;
            let rt: ID2D1RenderTarget = target.cast()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            rt.BeginDraw();
            rt.Clear(Some(&c(0.0, 0.0, 0.0, 0.0)));
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let painter = Painter { rt: &rt, factory: &factory, dw: &dw };
            let painted = paint(&painter, song, art, o, beat);
            rt.EndDraw(None, None)?;
            painted?;
            let len = (width * height * 4) as usize;
            Ok(std::slice::from_raw_parts(bits as *const u8, len).to_vec())
        })();
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        result.ok().map(|data| Pixels { data, width: width as u32, height: height as u32 })
    }
}

pub fn sample() -> Song {
    Song {
        app: "Spotify".into(),
        title: "Neon Coastline".into(),
        artist: "Violet Static".into(),
        album: String::new(),
        playing: true,
        position: 74.0,
        duration: 212.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_renders_at_its_size() {
        for (style, scale) in [(Style::Notch, 1.0), (Style::Card, 1.5), (Style::Pill, 2.0)] {
            let o = Opts { style, art: true, progress: true, tint: [0.3, 0.5, 1.0] };
            let p = render(&sample(), None, &o, scale, 0.4).unwrap();
            let (w, h) = style.size();
            assert_eq!((p.width, p.height), ((w * scale).ceil() as u32, (h * scale).ceil() as u32));
            let opaque = p.data.chunks_exact(4).filter(|px| px[3] > 200).count();
            let clear = p.data.chunks_exact(4).filter(|px| px[3] == 0).count();
            assert!(opaque > (p.width * p.height / 3) as usize, "{style:?} drew too little");
            if style != Style::Card {
                assert!(clear > 0, "{style:?} has no transparent corners");
            }
        }
    }

    #[test]
    fn bars_move_only_while_playing() {
        assert_ne!(bars(0.1, true), bars(0.6, true));
        assert_eq!(bars(0.1, false), bars(0.6, false));
    }
}
