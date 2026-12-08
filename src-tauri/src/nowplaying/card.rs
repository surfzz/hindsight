use super::island::{self, lerp, Action, Frame};
use super::media::{Art, Song};
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1Geometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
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
            Style::Pill => island::SMALL,
        }
    }
}

pub struct Opts {
    pub style: Style,
    pub art: bool,
    pub progress: bool,
    pub tint: [f32; 3],
    /// How far the island is open: 0 closed, 1 open. Other styles ignore it.
    pub morph: f32,
    /// Where the island sits in its window.
    pub frame: Frame,
    /// How brightly each island button (previous, play/pause, next) is lit, for hover and press.
    pub glow: [f32; 3],
}

impl Opts {
    pub fn new(style: Style, art: bool, progress: bool, tint: [f32; 3]) -> Self {
        Self { style, art, progress, tint, morph: 0.0, frame: Frame::pill(), glow: [0.0; 3] }
    }

    pub fn size(&self) -> (f32, f32) {
        match self.style {
            Style::Pill => self.frame.canvas(),
            style => style.size(),
        }
    }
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
        self.text_at(s, size, weight, rect, color, false)
    }

    /// Text in `rect`, ending at its right edge when `right` is set.
    unsafe fn text_at(&self, s: &str, size: f32, weight: i32, rect: D2D_RECT_F, color: D2D1_COLOR_F, right: bool) -> Result<()> {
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
        if right {
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
        }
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

    unsafe fn triangle(&self, a: (f32, f32), b: (f32, f32), c: (f32, f32), brush: &ID2D1Brush) -> Result<()> {
        let g = self.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        s.BeginFigure(v(a.0, a.1), D2D1_FIGURE_BEGIN_FILLED);
        s.AddLine(v(b.0, b.1));
        s.AddLine(v(c.0, c.1));
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        s.Close()?;
        self.rt.FillGeometry(&g, brush, None);
        Ok(())
    }

    unsafe fn control(&self, action: Action, playing: bool, (x, y): (f32, f32), alpha: f32) -> Result<()> {
        let b = self.brush(c(1.0, 1.0, 1.0, alpha))?;
        match action {
            Action::Toggle if playing => {
                self.rt.FillRoundedRectangle(&rr(x - 10.0, y - 14.0, x - 3.0, y + 14.0, 2.0), &b);
                self.rt.FillRoundedRectangle(&rr(x + 3.0, y - 14.0, x + 10.0, y + 14.0, 2.0), &b);
            }
            Action::Toggle => self.triangle((x - 9.0, y - 14.0), (x + 14.0, y), (x - 9.0, y + 14.0), &b)?,
            Action::Next => {
                for left in [x - 14.0, x] {
                    self.triangle((left, y - 9.0), (left + 14.0, y), (left, y + 9.0), &b)?;
                }
            }
            Action::Previous => {
                for right in [x + 14.0, x] {
                    self.triangle((right, y - 9.0), (right - 14.0, y), (right, y + 9.0), &b)?;
                }
            }
        }
        Ok(())
    }

    unsafe fn island(&self, song: &Song, artist: &str, art: Option<&Art>, o: &Opts) -> Result<()> {
        let f = &o.frame;
        let m = o.morph.clamp(0.0, 1.0);
        let s = f.shape(m);
        let radius = lerp(island::SMALL.1 / 2.0, island::RADIUS, m);
        let body = rr(s.l + 0.5, s.t + 0.5, s.r - 0.5, s.b - 0.5, radius);
        self.rt.FillRoundedRectangle(&body, &self.brush(c(0.0, 0.0, 0.0, 1.0))?);
        self.rt.DrawRoundedRectangle(&body, &self.brush(c(1.0, 1.0, 1.0, 0.09))?, 1.0, None);
        // The closed row fades out in place as the island opens.
        let closed = island_closed_alpha(m);
        if closed > 0.0 {
            let p = f.closed();
            if o.art {
                let rect = D2D_RECT_F { left: p.l + 7.0, top: p.t + 7.0, right: p.l + 33.0, bottom: p.t + 33.0 };
                self.faded(closed, rect, |me| me.art(art, rect, 8.0, o.tint))?;
            }
            let x = p.l + if o.art { 43.0 } else { 18.0 };
            self.text(&song.title, 12.5, 600, D2D_RECT_F { left: x, top: p.t, right: p.r - 40.0, bottom: p.b }, c(0.97, 0.97, 0.98, closed))?;
        }
        // The open layout fades in at its final spot, revealed by the growing shape.
        let open = island_open_alpha(m);
        if open <= 0.0 {
            return Ok(());
        }
        let mask: ID2D1Geometry = self.factory.CreateRoundedRectangleGeometry(&body)?.cast()?;
        self.faded_in(open, body.rect, Some(mask), |me| me.island_open(song, artist, art, o))
    }

    /// Draws with an overall opacity, for pieces such as the cover that have no color of their own to fade.
    unsafe fn faded(&self, alpha: f32, bounds: D2D_RECT_F, draw: impl FnOnce(&Self) -> Result<()>) -> Result<()> {
        self.faded_in(alpha, bounds, None, draw)
    }

    /// Like `faded`, and also kept inside `mask` when one is given.
    /// Drawing outside `bounds` may be dropped; keeping them tight keeps this fast.
    unsafe fn faded_in(&self, alpha: f32, bounds: D2D_RECT_F, mask: Option<ID2D1Geometry>, draw: impl FnOnce(&Self) -> Result<()>) -> Result<()> {
        if alpha >= 0.999 && mask.is_none() {
            return draw(self);
        }
        let layer = self.rt.CreateLayer(None)?;
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F { left: bounds.left - 1.0, top: bounds.top - 1.0, right: bounds.right + 1.0, bottom: bounds.bottom + 1.0 },
            maskTransform: windows_numerics::Matrix3x2::identity(),
            opacity: alpha.min(1.0),
            geometricMask: std::mem::ManuallyDrop::new(mask),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            ..Default::default()
        };
        self.rt.PushLayer(&params, &layer);
        let drawn = draw(self);
        self.rt.PopLayer();
        let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
        drawn
    }

    unsafe fn island_open(&self, song: &Song, artist: &str, art: Option<&Art>, o: &Opts) -> Result<()> {
        let open = 1.0;
        let f = &o.frame;
        let (cw, _) = f.canvas();
        let inset = island::INSET;
        let (cl, ct, side) = island::COVER;
        let x = if o.art {
            let rect = D2D_RECT_F { left: cl, top: ct, right: cl + side, bottom: ct + side };
            self.faded(open, rect, |me| me.art(art, rect, 12.0, o.tint))?;
            island::TEXT_X
        } else {
            inset
        };
        // Title and artist together, centered on the cover; the title stops short of the equalizer.
        let mid = ct + side / 2.0;
        let right = cw - inset - 21.0 - 14.0;
        self.text(&song.title, 16.0, 700, D2D_RECT_F { left: x, top: mid - 21.0, right, bottom: mid }, c(0.97, 0.97, 0.98, open))?;
        self.text(artist, 14.0, 400, D2D_RECT_F { left: x, top: mid, right: cw - inset, bottom: mid + 20.0 }, c(0.97, 0.97, 0.98, 0.55 * open))?;
        if o.progress {
            let y = island::PROGRESS_Y;
            let dim = c(0.97, 0.97, 0.98, 0.55 * open);
            let row = |left: f32, right: f32| D2D_RECT_F { left, top: y - 9.0, right, bottom: y + 9.0 };
            self.text(&clock(song.position), 11.5, 500, row(inset, inset + 36.0), dim)?;
            let left_over = format!("-{}", clock((song.duration - song.position).max(0.0)));
            self.text_at(&left_over, 11.5, 500, row(cw - inset - 50.0, cw - inset), dim, true)?;
            let (l, r) = (inset + 36.0, cw - inset - 38.0);
            self.rt.FillRoundedRectangle(&rr(l, y - 2.0, r, y + 2.0, 2.0), &self.brush(c(1.0, 1.0, 1.0, 0.22 * open))?);
            let end = l + (r - l) * fraction(song).clamp(0.0, 1.0);
            if end > l + 0.5 {
                self.rt.FillRoundedRectangle(&rr(l, y - 2.0, end, y + 2.0, 2.0), &self.brush(c(1.0, 1.0, 1.0, 0.8 * open))?);
            }
        }
        for (i, action) in island::ACTIONS.into_iter().enumerate() {
            let (bx, by) = f.button(action);
            let glow = o.glow[i].clamp(0.0, 1.0);
            if glow > 0.002 {
                let r = 24.0;
                self.rt.FillEllipse(&D2D1_ELLIPSE { point: v(bx, by), radiusX: r, radiusY: r }, &self.brush(c(1.0, 1.0, 1.0, glow * open))?);
            }
            self.control(action, song.playing, (bx, by), open)?;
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

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The closed row fades out over the first part of the opening while the open layout fades in,
/// overlapping so there is never a blank moment or a sudden pop.
fn island_closed_alpha(m: f32) -> f32 {
    1.0 - smoothstep(m / 0.45)
}

fn island_open_alpha(m: f32) -> f32 {
    smoothstep((m - 0.15) / 0.75)
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

struct BarSpot {
    x: f32,
    cy: f32,
    height: f32,
    count: usize,
    width: f32,
    tint: [f32; 3],
    alpha: f32,
    /// Bars are only drawn inside this area (left, top, right, bottom).
    clip: Option<(f32, f32, f32, f32)>,
}

/// Where the equalizer goes. The island has two, its closed and its open one, crossfading.
fn bar_spots(o: &Opts) -> Vec<BarSpot> {
    if o.style != Style::Pill {
        return vec![bar_spot(o)];
    }
    let t = o.tint;
    let m = o.morph.clamp(0.0, 1.0);
    let s = o.frame.shape(m);
    let clip = Some((s.l, s.t, s.r, s.b));
    let p = o.frame.closed();
    let mid = island::COVER.1 + island::COVER.2 / 2.0;
    let x = o.frame.canvas().0 - island::INSET - 21.0;
    [
        BarSpot { x: p.r - 31.0, cy: (p.t + p.b) / 2.0, height: 16.0, count: 4, width: 2.5, tint: t, alpha: island_closed_alpha(m), clip },
        BarSpot { x, cy: mid - 10.5, height: 22.0, count: 4, width: 3.0, tint: t, alpha: island_open_alpha(m), clip },
    ]
    .into_iter()
    .filter(|b| b.alpha > 0.0)
    .collect()
}

fn bar_spot(o: &Opts) -> BarSpot {
    let (w, h) = o.size();
    let t = o.tint;
    match o.style {
        Style::Notch => BarSpot { x: w - 18.0 - 36.0, cy: 28.0, height: 20.0, count: 4, width: 3.0, tint: t, alpha: 1.0, clip: None },
        Style::Card => BarSpot {
            x: w - 48.0,
            cy: h / 2.0 - 6.0,
            height: 30.0,
            count: 5,
            width: 3.5,
            tint: [t[0] * 0.4 + 0.6, t[1] * 0.4 + 0.6, t[2] * 0.4 + 0.6],
            alpha: 1.0,
            clip: None,
        },
        Style::Pill => {
            let p = o.frame.closed();
            BarSpot { x: p.r - 31.0, cy: (p.t + p.b) / 2.0, height: 16.0, count: 4, width: 2.5, tint: t, alpha: 1.0, clip: None }
        }
    }
}

pub fn bar_count(style: Style) -> usize {
    bar_spot(&Opts::new(style, false, false, [0.0; 3])).count
}

fn draw_bars(data: &mut [u8], width: usize, height: usize, spot: &BarSpot, levels: [f32; 5], scale: f32) {
    if spot.alpha <= 0.0 {
        return;
    }
    let t = spot.tint;
    let color = [t[2] * 255.0, t[1] * 255.0, t[0] * 255.0];
    let (cl, ct, cr, cb) = spot.clip.map_or((0.0, 0.0, width as f32, height as f32), |(l, t, r, b)| (l * scale, t * scale, r * scale, b * scale));
    let (cl, ct) = (cl.max(0.0) as usize, ct.max(0.0) as usize);
    let (cr, cb) = ((cr.max(0.0) as usize).min(width), (cb.max(0.0) as usize).min(height));
    let r = spot.width * scale / 2.0;
    let cy = spot.cy * scale;
    for (i, l) in levels.iter().take(spot.count).enumerate() {
        let h = (spot.height * l).max(spot.width) * scale;
        let cx = (spot.x + i as f32 * spot.width * 2.0) * scale + r;
        let half = (h / 2.0 - r).max(0.0);
        let x0 = ((cx - r - 1.0).floor().max(0.0) as usize).max(cl);
        let x1 = ((cx + r + 1.0).ceil().max(0.0) as usize).min(cr);
        let y0 = ((cy - h / 2.0 - 1.0).floor().max(0.0) as usize).max(ct);
        let y1 = ((cy + h / 2.0 + 1.0).ceil().max(0.0) as usize).min(cb);
        for y in y0..y1 {
            let dy = ((y as f32 + 0.5 - cy).abs() - half).max(0.0);
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - cx;
                let cover = (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) * spot.alpha;
                if cover <= 0.0 {
                    continue;
                }
                let k = (y * width + x) * 4;
                let keep = 1.0 - cover;
                for (c, value) in color.iter().enumerate() {
                    data[k + c] = (value * cover + data[k + c] as f32 * keep).round() as u8;
                }
                data[k + 3] = (255.0 * cover + data[k + 3] as f32 * keep).round() as u8;
            }
        }
    }
}

unsafe fn paint(p: &Painter, song: &Song, art: Option<&Art>, o: &Opts) -> Result<()> {
    let (w, h) = o.style.size();
    let t = o.tint;
    let white = c(0.97, 0.97, 0.98, 1.0);
    let dim = c(0.97, 0.97, 0.98, 0.62);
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
            if o.progress {
                p.progress(x, w - 24.0, h - 24.0, 4.0, fraction(song), [t[0] * 0.5 + 0.5, t[1] * 0.5 + 0.5, t[2] * 0.5 + 0.5])?;
            }
        }
        Style::Pill => p.island(song, &artist, art, o)?,
    }
    Ok(())
}

pub(super) struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl Canvas {
    pub(super) fn new(width: i32, height: i32) -> Option<Self> {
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
            Some(Self { dc, bitmap, old, bits: bits as *mut u8, width, height })
        }
    }

    pub(super) fn dc(&self) -> HDC {
        self.dc
    }

    pub(super) fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub(super) fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.width * self.height * 4) as usize) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub struct Renderer {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    canvas: Option<Canvas>,
    base: Option<(String, Vec<u8>)>,
}

impl Renderer {
    pub fn new() -> Option<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let target = factory
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    usage: D2D1_RENDER_TARGET_USAGE_NONE,
                    minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
                })
                .ok()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            Some(Self { factory, dw, target, canvas: None, base: None })
        }
    }

    pub fn render(&mut self, key: &str, song: &Song, art: Option<&Art>, o: &Opts, scale: f32, levels: [f32; 5]) -> Option<Pixels> {
        let (dw, dh) = o.size();
        let width = (dw * scale).ceil() as i32;
        let height = (dh * scale).ceil() as i32;
        if width <= 0 || height <= 0 || width > 4096 || height > 4096 {
            return None;
        }
        if self.canvas.as_ref().is_none_or(|c| c.width != width || c.height != height) {
            self.canvas = None;
            self.base = None;
            self.canvas = Some(Canvas::new(width, height)?);
        }
        let canvas = self.canvas.as_mut()?;
        if self.base.as_ref().is_none_or(|(k, _)| k != key) {
            let mut reuse = self.base.take().map(|(_, bytes)| bytes);
            unsafe {
                self.target.BindDC(canvas.dc, &RECT { left: 0, top: 0, right: width, bottom: height }).ok()?;
                self.target.SetDpi(96.0 * scale, 96.0 * scale);
                let rt: ID2D1RenderTarget = self.target.cast().ok()?;
                let painter = Painter { rt: &rt, factory: &self.factory, dw: &self.dw };
                rt.BeginDraw();
                rt.Clear(Some(&c(0.0, 0.0, 0.0, 0.0)));
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let painted = paint(&painter, song, art, o);
                rt.EndDraw(None, None).ok()?;
                painted.ok()?;
            }
            let bytes = canvas.bytes();
            let base = match reuse.take() {
                Some(mut v) if v.len() == bytes.len() => {
                    v.copy_from_slice(bytes);
                    v
                }
                _ => bytes.to_vec(),
            };
            self.base = Some((key.to_string(), base));
        }
        let mut data = self.base.as_ref()?.1.clone();
        for spot in bar_spots(o) {
            draw_bars(&mut data, width as usize, height as usize, &spot, levels, scale);
        }
        Some(Pixels { data, width: width as u32, height: height as u32 })
    }
}

pub fn render(song: &Song, art: Option<&Art>, o: &Opts, scale: f32, beat: f32) -> Option<Pixels> {
    Renderer::new()?.render("", song, art, o, scale, bars(beat, song.playing))
}

pub fn sample() -> Song {
    Song {
        app: "Spotify".into(),
        source: String::new(),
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
            let o = Opts::new(style, true, true, [0.3, 0.5, 1.0]);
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
    fn cached_frames_match_full_renders_and_are_fast() {
        for style in [Style::Notch, Style::Card, Style::Pill] {
            let o = Opts::new(style, true, true, [0.6, 0.4, 0.9]);
            let song = sample();
            let mut r = Renderer::new().unwrap();
            r.render("k", &song, None, &o, 1.5, bars(0.0, true)).unwrap();
            let t = std::time::Instant::now();
            let mut last = None;
            for i in 1..=120 {
                last = r.render("k", &song, None, &o, 1.5, bars(i as f32 / 60.0, true));
            }
            let per = t.elapsed().as_secs_f64() * 1000.0 / 120.0;
            let cached = last.unwrap();
            let full = render(&song, None, &o, 1.5, 2.0).unwrap();
            assert_eq!(cached.data, full.data, "{style:?}");
            let quiet = r.render("k", &song, None, &o, 1.5, [0.2; 5]).unwrap();
            let loud = r.render("k", &song, None, &o, 1.5, [1.0; 5]).unwrap();
            let changed = quiet.data.iter().zip(&loud.data).filter(|(a, b)| a != b).count();
            assert!(changed > 100, "{style:?} bars changed only {changed} bytes");
            println!("{style:?}: {per:.3} ms per frame");
            assert!(per < 4.0, "{style:?} took {per:.3} ms per frame");
        }
    }

    #[test]
    fn the_island_keeps_its_window_and_opens_into_its_layout() {
        for (up, progress) in [(false, true), (true, true), (false, false)] {
            let frame = Frame { screen: true, progress, align: 0.5, up };
            let mut sizes = Vec::new();
            for morph in [0.0, 0.3, 0.7, 1.0] {
                let o = Opts { morph, frame, glow: [0.0, 0.0, 0.24], ..Opts::new(Style::Pill, true, progress, [0.3, 0.8, 0.5]) };
                let p = render(&sample(), None, &o, 1.5, 0.4).unwrap();
                sizes.push((p.width, p.height));
                let w = p.width as usize;
                let alpha = |x: f32, y: f32| p.data[(((y * 1.5) as usize) * w + (x * 1.5) as usize) * 4 + 3];
                if morph == 0.0 {
                    assert_eq!(alpha(1.0, 1.0), 0, "the window around a closed island is clear");
                }
                if morph == 1.0 {
                    let (cl, ct, side) = island::COVER;
                    assert_eq!(alpha(cl + side / 2.0, ct + side / 2.0), 255, "the open cover is drawn");
                    let (bx, by) = frame.button(Action::Toggle);
                    assert_eq!(alpha(bx, by), 255);
                }
            }
            assert!(sizes.windows(2).all(|s| s[0] == s[1]), "the window never resizes: {sizes:?}");
        }
    }

    #[test]
    fn a_reused_renderer_leaves_nothing_of_the_last_frame() {
        let frame = Frame { screen: true, progress: true, align: 0.5, up: false };
        let at = |morph| Opts { morph, frame, ..Opts::new(Style::Pill, true, true, [0.3, 0.8, 0.5]) };
        let mut r = Renderer::new().unwrap();
        r.render("open", &sample(), None, &at(1.0), 2.0, bars(0.3, true)).unwrap();
        let reused = r.render("closed", &sample(), None, &at(0.0), 2.0, bars(0.3, true)).unwrap();
        let fresh = render(&sample(), None, &at(0.0), 2.0, 0.3).unwrap();
        assert!(reused.data == fresh.data);
    }

    #[test]
    fn bars_move_only_while_playing() {
        assert_ne!(bars(0.1, true), bars(0.6, true));
        assert_eq!(bars(0.1, false), bars(0.6, false));
    }
}
