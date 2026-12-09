use super::island::{self, lerp, Action, Frame, Part, Pose};
use super::marquee;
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
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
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
    /// How far each piece of the island has opened. Other styles ignore it.
    pub pose: Pose,
    /// Where the island sits in its window.
    pub frame: Frame,
    /// How brightly each island button (previous, play/pause, next) is lit, for hover and press.
    pub glow: [f32; 3],
    /// Each button icon's size: 1 at rest, a touch larger on hover, smaller while pressed.
    pub size: [f32; 3],
    /// Seconds each island line has been in view (closed title, open title, open artist), which
    /// sets how far a line too long for its box has slid.
    pub marquee: [f32; 3],
    /// The island's progress bar under the pointer.
    pub bar: Bar,
}

/// How the island's progress bar answers the pointer. Both ease between 0 and 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bar {
    /// Under the pointer: the bar thickens and shows a thumb.
    pub lit: f32,
    /// Being dragged: the thumb grows and the times brighten.
    pub held: f32,
}

impl Opts {
    pub fn new(style: Style, art: bool, progress: bool, tint: [f32; 3]) -> Self {
        Self { style, art, progress, tint, pose: Pose::CLOSED, frame: Frame::pill(), glow: [0.0; 3], size: [1.0; 3], marquee: [0.0; 3], bar: Bar::default() }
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
    /// Island lines too long for their box. They are left out here and slid in afterwards.
    sliding: [bool; 3],
}

/// The text format every overlay line uses.
unsafe fn format(dw: &IDWriteFactory, size: f32, weight: i32) -> Result<IDWriteTextFormat> {
    let f = dw.CreateTextFormat(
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
    Ok(f)
}

/// How wide a line of text is, in points.
unsafe fn measure(dw: &IDWriteFactory, s: &str, size: f32, weight: i32) -> Result<f32> {
    let wide: Vec<u16> = s.encode_utf16().collect();
    let layout = dw.CreateTextLayout(&wide, &format(dw, size, weight)?, 100_000.0, 1_000.0)?;
    let mut m = Default::default();
    layout.GetMetrics(&mut m)?;
    Ok(m.width)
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
        let f = format(self.dw, size, weight)?;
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

    /// A filled triangle whose corners are rounded off with circular arcs of `radius`, like Apple's filled symbols.
    unsafe fn triangle(&self, corners: [(f32, f32); 3], radius: f32, brush: &ID2D1Brush) -> Result<()> {
        let g = self.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        for (i, (start, end, r, clockwise)) in soft_corners(corners, radius).into_iter().enumerate() {
            if i == 0 {
                s.BeginFigure(v(start.0, start.1), D2D1_FIGURE_BEGIN_FILLED);
            } else {
                s.AddLine(v(start.0, start.1));
            }
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: v(end.0, end.1),
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        s.Close()?;
        self.rt.FillGeometry(&g, brush, None);
        Ok(())
    }

    unsafe fn control(&self, action: Action, playing: bool, (x, y): (f32, f32), alpha: f32) -> Result<()> {
        let b = self.brush(c(1.0, 1.0, 1.0, alpha))?;
        match action {
            Action::Toggle if playing => {
                self.rt.FillRoundedRectangle(&rr(x - 10.0, y - 14.0, x - 3.0, y + 14.0, PAUSE_ROUND), &b);
                self.rt.FillRoundedRectangle(&rr(x + 3.0, y - 14.0, x + 10.0, y + 14.0, PAUSE_ROUND), &b);
            }
            Action::Toggle => self.triangle([(x - 9.0, y - 14.0), (x + 14.0, y), (x - 9.0, y + 14.0)], PLAY_ROUND, &b)?,
            Action::Next => {
                for left in [x - 14.0, x] {
                    self.triangle([(left, y - 9.0), (left + 14.0, y), (left, y + 9.0)], SKIP_ROUND, &b)?;
                }
            }
            Action::Previous => {
                for right in [x + 14.0, x] {
                    self.triangle([(right, y - 9.0), (right - 14.0, y), (right, y + 9.0)], SKIP_ROUND, &b)?;
                }
            }
        }
        Ok(())
    }

    unsafe fn island(&self, song: &Song, art: Option<&Art>, o: &Opts) -> Result<()> {
        let f = &o.frame;
        let pose = if f.screen { o.pose } else { Pose::CLOSED };
        let s = f.shape(pose);
        let radius = lerp(island::SMALL.1 / 2.0, island::RADIUS, pose.tall.clamp(0.0, 1.0));
        let body = rr(s.l + 0.5, s.t + 0.5, s.r - 0.5, s.b - 0.5, radius);
        self.rt.FillRoundedRectangle(&body, &self.brush(c(0.0, 0.0, 0.0, 1.0))?);
        self.rt.DrawRoundedRectangle(&body, &self.brush(c(1.0, 1.0, 1.0, 0.09))?, 1.0, None);
        // The closed title fades out in place as the shape grows down.
        if let (Some(line), false) = (&island_lines(song, o)[0], self.sliding[0]) {
            self.text(&line.text, line.size, line.weight, line.rect, c(0.97, 0.97, 0.98, line.alpha))?;
        }
        // The cover is one object that grows from its small spot into its large one.
        if o.art {
            let (l, t, side, r) = f.cover(pose);
            self.art(art, D2D_RECT_F { left: l, top: t, right: l + side, bottom: t + side }, r, o.tint)?;
        }
        // The rest of the open layout fades in part by part, kept inside the growing shape.
        if pose.reveal <= 0.0 || !f.screen {
            return Ok(());
        }
        let mask: ID2D1Geometry = self.factory.CreateRoundedRectangleGeometry(&body)?.cast()?;
        let drawn = self.faded_in(1.0, body.rect, Some(mask), |me| me.island_open(song, o));
        self.rt.SetTransform(&windows_numerics::Matrix3x2::identity());
        drawn
    }

    /// Draws with an overall opacity, and kept inside `mask` when one is given.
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

    /// The open layout apart from the cover. Each part fades in on its own beat and travels the last
    /// few points with the growing shape; the caller resets the transform afterwards.
    unsafe fn island_open(&self, song: &Song, o: &Opts) -> Result<()> {
        use windows_numerics::Matrix3x2 as M;
        let f = &o.frame;
        let pose = o.pose;
        let (ox, oy) = f.origin();
        let cw = f.open_size().0;
        let inset = island::INSET;
        let shifted = |part: Part| self.rt.SetTransform(&M::translation(0.0, f.lift(pose, part)));

        // Title and artist together, centered on the cover; the title stops short of the equalizer.
        let lines = island_lines(song, o);
        shifted(Part::Text);
        for (i, line) in lines.iter().enumerate().skip(1) {
            if let (Some(line), false) = (line, self.sliding[i]) {
                self.text(&line.text, line.size, line.weight, line.rect, c(0.97, 0.97, 0.98, line.alpha))?;
            }
        }
        let shown = pose.part(Part::Progress);
        if o.progress && shown > 0.0 {
            shifted(Part::Progress);
            let y = oy + island::PROGRESS_Y;
            let (l0, r0) = (ox + inset, ox + cw - inset);
            // Under the pointer the bar thickens and shows a thumb; held, the thumb grows and the times
            // brighten as they follow it. When the player does not allow moving within the song the
            // bar is dimmed, never lights up and has no thumb, like a dimmed button.
            let (lit, held) = if song.can_seek { (o.bar.lit.clamp(0.0, 1.0), o.bar.held.clamp(0.0, 1.0)) } else { (0.0, 0.0) };
            let dim = c(0.97, 0.97, 0.98, (0.55 + 0.4 * held) * shown);
            let row = |left: f32, right: f32| D2D_RECT_F { left, top: y - 9.0, right, bottom: y + 9.0 };
            self.text(&clock(song.position), 11.5, 500, row(l0, l0 + 36.0), dim)?;
            let left_over = format!("-{}", clock((song.duration - song.position).max(0.0)));
            self.text_at(&left_over, 11.5, 500, row(r0 - 50.0, r0), dim, true)?;
            let (l, r, _) = f.bar();
            let half = 2.0 + 1.0 * lit.max(held);
            let (track, fill) = if song.can_seek { (0.22 + 0.06 * lit, 0.8 + 0.2 * lit.max(held)) } else { (0.12, 0.8 * DIMMED * 1.4) };
            self.rt.FillRoundedRectangle(&rr(l, y - half, r, y + half, half), &self.brush(c(1.0, 1.0, 1.0, track * shown))?);
            let end = l + (r - l) * fraction(song).clamp(0.0, 1.0);
            if end > l + 0.5 {
                self.rt.FillRoundedRectangle(&rr(l, y - half, end, y + half, half), &self.brush(c(1.0, 1.0, 1.0, fill * shown))?);
            }
            let thumb = 5.0 * lit.max(held) + 1.5 * held;
            if thumb > 0.05 {
                if held > 0.01 {
                    let r = thumb + 5.0 * held;
                    self.rt.FillEllipse(&D2D1_ELLIPSE { point: v(end, y), radiusX: r, radiusY: r }, &self.brush(c(1.0, 1.0, 1.0, 0.14 * held * shown))?);
                }
                self.rt.FillEllipse(&D2D1_ELLIPSE { point: v(end, y), radiusX: thumb, radiusY: thumb }, &self.brush(c(1.0, 1.0, 1.0, shown))?);
            }
        }
        let shown = pose.part(Part::Buttons);
        if shown > 0.0 {
            let lift = f.lift(pose, Part::Buttons);
            for (i, action) in island::ACTIONS.into_iter().enumerate() {
                let (bx, by) = f.button(action);
                let glow = o.glow[i].clamp(0.0, 1.0);
                self.rt.SetTransform(&M::translation(0.0, lift));
                if glow > 0.002 {
                    let r = 24.0;
                    self.rt.FillEllipse(&D2D1_ELLIPSE { point: v(bx, by), radiusX: r, radiusY: r }, &self.brush(c(1.0, 1.0, 1.0, glow * shown))?);
                }
                // The icon swells a touch on hover and dips while pressed, about its own centre.
                let s = o.size[i].clamp(0.5, 1.5);
                if (s - 1.0).abs() > 0.001 {
                    self.rt.SetTransform(&(M::translation(-bx, -by) * M::scale(s, s) * M::translation(bx, by + lift)));
                }
                // Dimmed when the player has turned this button off, so a press that cannot work is not a surprise.
                let shade = if song.can(action) { 1.0 } else { DIMMED };
                self.control(action, song.playing, (bx, by), shown * shade)?;
            }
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

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// One line of island text: what it says, its box (before `lift`) and how strongly it shows.
struct Line {
    text: String,
    size: f32,
    weight: i32,
    rect: D2D_RECT_F,
    /// How far the line sits below its box while the open layout settles, in points.
    lift: f32,
    alpha: f32,
}

impl Line {
    fn key(&self, scale: f32) -> String {
        let r = self.rect;
        format!("{}|{}|{}|{}|{}|{}", self.text, self.size, self.weight, r.right - r.left, r.bottom - r.top, scale)
    }

    /// How far each edge fades, in points: about two letters, so a letter is dimmed gradually as it
    /// leaves instead of a lone stroke hanging at the edge.
    fn fade(&self) -> f32 {
        self.size * 2.0
    }
}

/// The island lines that slide when too long: the closed title, then the open title and artist.
/// A line not showing in this pose is `None`.
fn island_lines(song: &Song, o: &Opts) -> [Option<Line>; 3] {
    if o.style != Style::Pill {
        return [None, None, None];
    }
    let f = &o.frame;
    let pose = if f.screen { o.pose } else { Pose::CLOSED };
    let p = f.closed();
    let closed = pose.closed_row();
    let title = (closed > 0.0).then(|| {
        let x = p.l + if o.art { 43.0 } else { 18.0 };
        let rect = D2D_RECT_F { left: x, top: p.t, right: p.r - 40.0, bottom: p.b };
        Line { text: song.title.clone(), size: 12.5, weight: 600, rect, lift: 0.0, alpha: closed }
    });
    let shown = if f.screen && pose.reveal > 0.0 { pose.part(Part::Text) } else { 0.0 };
    if shown <= 0.0 {
        return [title, None, None];
    }
    let (ox, oy) = f.origin();
    let cw = f.open_size().0;
    let inset = island::INSET;
    let (_, ct, side) = island::COVER;
    let x = ox + if o.art { island::TEXT_X } else { inset };
    let mid = oy + ct + side / 2.0;
    let lift = f.lift(pose, Part::Text);
    let artist = if song.artist.trim().is_empty() { song.app.clone() } else { song.artist.clone() };
    [
        title,
        Some(Line {
            text: song.title.clone(),
            size: 16.0,
            weight: 700,
            rect: D2D_RECT_F { left: x, top: mid - 21.0, right: ox + cw - inset - 21.0 - 14.0, bottom: mid },
            lift,
            alpha: shown,
        }),
        Some(Line {
            text: artist,
            size: 14.0,
            weight: 400,
            rect: D2D_RECT_F { left: x, top: mid, right: ox + cw - inset, bottom: mid + 20.0 },
            lift,
            alpha: 0.55 * shown,
        }),
    ]
}

/// How many sub-pixel positions a sliding line is drawn at; the slide blends the two nearest.
const PHASES: usize = 4;
/// Where the text starts inside its strip, in points, leaving room for letters that reach left.
const STRIP_LEAD: f32 = 3.0;
/// A strip wider than this many pixels is not slid; the line is cut short with an ellipsis instead.
const STRIP_MAX: usize = 8192;

/// A line measured against its box, and when too long, drawn once at `PHASES` quarter-pixel
/// positions so it can slide smoothly every frame without being laid out again.
struct Strip {
    key: String,
    text: String,
    /// The text's width in points.
    width: f32,
    sliding: bool,
    w: usize,
    h: usize,
    /// The text's coverage, `w * h` each, drawn `i / PHASES` of a pixel further right.
    phases: Vec<Vec<u8>>,
}

/// Lays a sliding line into the frame: its two copies at this moment of the slide, blended
/// between sub-pixel positions, faded at the box's edges and kept inside `clip`.
#[allow(clippy::too_many_arguments)]
fn draw_line(data: &mut [u8], width: usize, height: usize, strip: &Strip, line: &Line, t: f32, scale: f32, clip: (f32, f32, f32, f32)) {
    if line.alpha <= 0.0 || strip.w == 0 || strip.h == 0 {
        return;
    }
    let shift = marquee::offset(t, strip.width);
    let fade = line.fade();
    let left = marquee::left_fade(shift, strip.width, fade);
    let r = line.rect;
    let top = (r.top + line.lift) * scale;
    let ty = top.floor();
    let fy = top - ty;
    let x0 = (r.left * scale).floor().max(clip.0 * scale).max(0.0) as usize;
    let x1 = (r.right * scale).ceil().min(clip.2 * scale).min(width as f32).max(0.0) as usize;
    let y0 = ty.max((clip.1 * scale).floor()).max(0.0) as usize;
    let y1 = (ty + strip.h as f32 + 1.0).min((clip.3 * scale).ceil()).min(height as f32).max(0.0) as usize;
    // Each copy's left edge in whole pixels, the phase just below it and how far toward the next.
    let copies = [0.0, strip.width + marquee::GAP].map(|k| {
        let at = (r.left - STRIP_LEAD - shift + k) * scale;
        let whole = at.floor();
        let phase = (at - whole) * PHASES as f32;
        let p = phase.floor().min((PHASES - 1) as f32);
        (whole as i64, p as usize, phase - p)
    });
    let get = |phase: usize, row: i64, j: i64| -> f32 {
        if row < 0 || row >= strip.h as i64 || j < 0 || j >= strip.w as i64 {
            return 0.0;
        }
        strip.phases[phase][row as usize * strip.w + j as usize] as f32
    };
    let sample = |row: i64, x: i64| -> f32 {
        let mut v = 0.0;
        for (whole, p, w) in copies {
            let j = x - whole;
            // One past the last phase is the first one a whole pixel further right.
            let next = if p + 1 < PHASES { get(p + 1, row, j) } else { get(0, row, j - 1) };
            v += get(p, row, j) * (1.0 - w) + next * w;
        }
        (v / 255.0).min(1.0)
    };
    let color = [0.98 * 255.0, 0.97 * 255.0, 0.97 * 255.0];
    for x in x0..x1 {
        let at = (x as f32 + 0.5) / scale;
        let e = marquee::edge(at - r.left, r.right - at, fade, left) * line.alpha;
        if e <= 0.0 {
            continue;
        }
        for y in y0..y1 {
            let row = y as i64 - ty as i64;
            let cover = (sample(row, x as i64) * (1.0 - fy) + sample(row - 1, x as i64) * fy) * e;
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
    let f = &o.frame;
    let pose = if f.screen { o.pose } else { Pose::CLOSED };
    let s = f.shape(pose);
    let clip = Some((s.l, s.t, s.r, s.b));
    let p = f.closed();
    let (ox, oy) = f.origin();
    let mid = oy + island::COVER.1 + island::COVER.2 / 2.0 + f.lift(pose, Part::Text);
    let x = ox + f.open_size().0 - island::INSET - 21.0;
    let open = if f.screen { pose.part(Part::Text) } else { 0.0 };
    [
        BarSpot { x: p.r - 31.0, cy: (p.t + p.b) / 2.0, height: 16.0, count: 4, width: 2.5, tint: t, alpha: pose.closed_row(), clip },
        BarSpot { x, cy: mid - 10.5, height: 22.0, count: 4, width: 3.0, tint: t, alpha: open, clip },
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
        Style::Pill => p.island(song, art, o)?,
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
    /// The last frame without its moving parts, the key it was drawn for and which lines slide.
    base: Option<(String, [bool; 3], Vec<u8>)>,
    strips: Vec<Strip>,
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
            Some(Self { factory, dw, target, canvas: None, base: None, strips: Vec::new() })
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
        // Lines too long for their box are measured and drawn once, then slid in below.
        let lines = island_lines(song, o);
        let artist = if song.artist.trim().is_empty() { &song.app } else { &song.artist };
        self.strips.retain(|s| s.text == song.title || s.text == *artist);
        let strips = lines.each_ref().map(|line| line.as_ref().and_then(|l| self.strip(l, scale)).filter(|&i| self.strips[i].sliding));
        let sliding = strips.map(|s| s.is_some());
        let canvas = self.canvas.as_mut()?;
        if self.base.as_ref().is_none_or(|(k, s, _)| k != key || *s != sliding) {
            let mut reuse = self.base.take().map(|(_, _, bytes)| bytes);
            unsafe {
                self.target.BindDC(canvas.dc, &RECT { left: 0, top: 0, right: width, bottom: height }).ok()?;
                self.target.SetDpi(96.0 * scale, 96.0 * scale);
                let rt: ID2D1RenderTarget = self.target.cast().ok()?;
                let painter = Painter { rt: &rt, factory: &self.factory, dw: &self.dw, sliding };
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
            self.base = Some((key.to_string(), sliding, base));
        }
        let mut data = self.base.as_ref()?.2.clone();
        if sliding.iter().any(|s| *s) {
            let pose = if o.frame.screen { o.pose } else { Pose::CLOSED };
            let s = o.frame.shape(pose);
            for (i, line) in lines.iter().enumerate() {
                if let (Some(line), Some(k)) = (line, strips[i]) {
                    draw_line(&mut data, width as usize, height as usize, &self.strips[k], line, o.marquee[i], scale, (s.l, s.t, s.r, s.b));
                }
            }
        }
        for spot in bar_spots(o) {
            draw_bars(&mut data, width as usize, height as usize, &spot, levels, scale);
        }
        Some(Pixels { data, width: width as u32, height: height as u32 })
    }
}

impl Renderer {
    /// Whether a line on show is sliding right now, so the overlay has to be redrawn. A line at
    /// rest, or one that fits, needs nothing.
    pub fn scrolling(&self, song: &Song, o: &Opts, scale: f32) -> bool {
        island_lines(song, o).iter().enumerate().any(|(i, line)| {
            line.as_ref().is_some_and(|l| {
                let key = l.key(scale);
                l.alpha > 0.0 && self.strips.iter().any(|s| s.key == key && s.sliding && marquee::gliding(o.marquee[i], s.width))
            })
        })
    }

    /// Finds or makes a line's strip, measuring it and, when it is too long for its box, drawing it.
    fn strip(&mut self, line: &Line, scale: f32) -> Option<usize> {
        let key = line.key(scale);
        if let Some(i) = self.strips.iter().position(|s| s.key == key) {
            return Some(i);
        }
        let width = unsafe { measure(&self.dw, &line.text, line.size, line.weight).ok()? };
        let (w, h) = (((width + 2.0 * STRIP_LEAD) * scale).ceil() as usize + 2, ((line.rect.bottom - line.rect.top) * scale).ceil() as usize);
        let sliding = width > line.rect.right - line.rect.left + 0.5 && w <= STRIP_MAX && h > 0;
        let mut strip = Strip { key, text: line.text.clone(), width, sliding, w: 0, h: 0, phases: Vec::new() };
        if sliding {
            let mut canvas = Canvas::new(w as i32, h as i32)?;
            for i in 0..PHASES {
                unsafe {
                    self.target.BindDC(canvas.dc, &RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }).ok()?;
                    self.target.SetDpi(96.0 * scale, 96.0 * scale);
                    let rt: ID2D1RenderTarget = self.target.cast().ok()?;
                    let painter = Painter { rt: &rt, factory: &self.factory, dw: &self.dw, sliding: [false; 3] };
                    rt.BeginDraw();
                    rt.Clear(Some(&c(0.0, 0.0, 0.0, 0.0)));
                    rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                    let left = STRIP_LEAD + i as f32 / PHASES as f32 / scale;
                    let rect = D2D_RECT_F { left, top: 0.0, right: left + width + 2.0 * STRIP_LEAD + 50.0, bottom: line.rect.bottom - line.rect.top };
                    let drawn = painter.text(&line.text, line.size, line.weight, rect, c(1.0, 1.0, 1.0, 1.0));
                    rt.EndDraw(None, None).ok()?;
                    drawn.ok()?;
                }
                strip.phases.push(canvas.bytes().chunks_exact(4).map(|p| p[3]).collect());
            }
            (strip.w, strip.h) = (w, h);
        }
        self.strips.push(strip);
        Some(self.strips.len() - 1)
    }
}

pub fn render(song: &Song, art: Option<&Art>, o: &Opts, scale: f32, beat: f32) -> Option<Pixels> {
    Renderer::new()?.render("", song, art, o, scale, bars(beat, song.playing))
}

/// How bright a button the player has turned off is drawn.
const DIMMED: f32 = 0.28;

/// How round the corners of the island's control icons are, in island points.
const PLAY_ROUND: f32 = 3.5;
const SKIP_ROUND: f32 = 2.4;
const PAUSE_ROUND: f32 = 2.8;

/// Where each corner's rounding starts and ends on the triangle's edges, with the arc's radius and
/// which way it turns. The rounding never takes more than half of an edge, so tiny shapes stay closed.
fn soft_corners(p: [(f32, f32); 3], radius: f32) -> [((f32, f32), (f32, f32), f32, bool); 3] {
    std::array::from_fn(|i| {
        let (prev, at, next) = (p[(i + 2) % 3], p[i], p[(i + 1) % 3]);
        let to = |q: (f32, f32)| {
            let (dx, dy) = (q.0 - at.0, q.1 - at.1);
            let len = dx.hypot(dy).max(1e-6);
            ((dx / len, dy / len), len)
        };
        let ((ax, ay), la) = to(prev);
        let ((bx, by), lb) = to(next);
        let half = (ax * bx + ay * by).clamp(-1.0, 1.0).acos() / 2.0;
        let reach = (radius / half.tan()).min(la.min(lb) / 2.0);
        let r = reach * half.tan();
        let start = (at.0 + ax * reach, at.1 + ay * reach);
        let end = (at.0 + bx * reach, at.1 + by * reach);
        // On screen (y down) a positive turn from the incoming edge to the outgoing one is clockwise.
        let turn = (at.0 - prev.0) * (next.1 - at.1) - (at.1 - prev.1) * (next.0 - at.0);
        (start, end, r, turn > 0.0)
    })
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
        can_previous: true,
        can_next: true,
        can_seek: true,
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
                let o = Opts { pose: Pose::even(morph), frame, glow: [0.0, 0.0, 0.24], ..Opts::new(Style::Pill, true, progress, [0.3, 0.8, 0.5]) };
                let p = render(&sample(), None, &o, 1.5, 0.4).unwrap();
                sizes.push((p.width, p.height));
                let w = p.width as usize;
                let alpha = |x: f32, y: f32| p.data[(((y * 1.5) as usize) * w + (x * 1.5) as usize) * 4 + 3];
                if morph == 0.0 {
                    assert_eq!(alpha(1.0, 1.0), 0, "the window around a closed island is clear");
                }
                if morph == 1.0 {
                    assert_eq!(alpha(1.0, 1.0), 0, "the room around the open island is clear too");
                    let (cl, ct, side) = island::COVER;
                    let (ox, oy) = frame.origin();
                    assert_eq!(alpha(ox + cl + side / 2.0, oy + ct + side / 2.0), 255, "the open cover is drawn");
                    let (bx, by) = frame.button(Action::Toggle);
                    assert_eq!(alpha(bx, by), 255);
                }
            }
            assert!(sizes.windows(2).all(|s| s[0] == s[1]), "the window never resizes: {sizes:?}");
        }
    }

    #[test]
    fn all_three_buttons_show_and_one_the_player_turned_off_is_dimmed() {
        for progress in [true, false] {
            for scale in [0.8f32, 1.0, 2.0] {
                let frame = Frame { screen: true, progress, align: 0.5, up: false };
                let o = Opts { pose: Pose::OPEN, frame, ..Opts::new(Style::Pill, true, progress, [0.3, 0.8, 0.5]) };
                // The brightest pixel of a button's icon.
                let lit = |song: &Song, a: Action| {
                    let p = render(song, None, &o, scale, 0.4).unwrap();
                    let (bx, by) = frame.button(a);
                    let mut most = 0u8;
                    for y in ((by - 12.0) * scale) as usize..((by + 12.0) * scale) as usize {
                        for x in ((bx - 16.0) * scale) as usize..((bx + 16.0) * scale) as usize {
                            most = most.max(p.data[(y * p.width as usize + x) * 4 + 1]);
                        }
                    }
                    most
                };
                let all = sample();
                for a in island::ACTIONS {
                    assert!(lit(&all, a) > 230, "{a:?} is drawn in full at scale {scale}");
                }
                let no_back = Song { can_previous: false, ..sample() };
                assert!(lit(&no_back, Action::Previous) < 110, "previous is dimmed");
                assert!(lit(&no_back, Action::Next) > 230 && lit(&no_back, Action::Toggle) > 230);
                let no_next = Song { can_next: false, ..sample() };
                assert!(lit(&no_next, Action::Next) < 110 && lit(&no_next, Action::Previous) > 230);
            }
        }
    }

    #[test]
    fn the_control_icons_have_soft_corners() {
        let frame = Frame { screen: true, progress: true, align: 0.5, up: false };
        let o = Opts { pose: Pose::OPEN, frame, ..Opts::new(Style::Pill, true, true, [0.3, 0.8, 0.5]) };
        let scale = 2.0;
        let paused = Song { playing: false, ..sample() };
        let p = render(&paused, None, &o, scale, 0.4).unwrap();
        let green = |x: f32, y: f32| p.data[(((y * scale) as usize) * p.width as usize + (x * scale) as usize) * 4 + 1];
        let (px, py) = frame.button(Action::Toggle);
        let (nx, ny) = frame.button(Action::Next);
        let (bx, by) = frame.button(Action::Previous);
        // A sharp corner would fill these spots just inside each point; a rounded one leaves them dark.
        for (spot, what) in [
            ((px + 13.0, py), "play's tip"),
            ((px - 8.5, py - 13.0), "play's top corner"),
            ((nx + 13.2, ny), "next's tip"),
            ((nx - 13.6, ny - 8.4), "next's back corner"),
            ((bx - 13.2, by), "previous's tip"),
        ] {
            assert!(green(spot.0, spot.1) < 90, "{what} is still sharp");
        }
        // The middle of each icon is still solid, so they keep their size and weight.
        assert!(green(px, py) > 230 && green(nx - 7.0, ny) > 230 && green(bx + 7.0, by) > 230);
        let (corners, radius) = ([(0.0, -9.0), (14.0, 0.0), (0.0, 9.0)], SKIP_ROUND);
        for (start, end, r, clockwise) in soft_corners(corners, radius) {
            assert!(clockwise && (r - radius).abs() < 1e-3, "full round corners turning one way");
            assert!(start != end);
        }
    }

    #[test]
    fn a_reused_renderer_leaves_nothing_of_the_last_frame() {
        let frame = Frame { screen: true, progress: true, align: 0.5, up: false };
        let at = |pose| Opts { pose, frame, ..Opts::new(Style::Pill, true, true, [0.3, 0.8, 0.5]) };
        let mut r = Renderer::new().unwrap();
        r.render("open", &sample(), None, &at(Pose::OPEN), 2.0, bars(0.3, true)).unwrap();
        let reused = r.render("closed", &sample(), None, &at(Pose::CLOSED), 2.0, bars(0.3, true)).unwrap();
        let fresh = render(&sample(), None, &at(Pose::CLOSED), 2.0, 0.3).unwrap();
        assert!(reused.data == fresh.data);
    }

    #[test]
    fn a_button_swells_on_hover_and_dips_when_pressed_about_its_own_centre() {
        let frame = Frame { screen: true, progress: true, align: 0.5, up: false };
        let scale = 2.0;
        let (bx, by) = frame.button(Action::Toggle);
        // How many of the play/pause icon's pixels are lit, and their middle.
        let ink = |size: f32| {
            let o = Opts { pose: Pose::OPEN, frame, size: [1.0, size, 1.0], ..Opts::new(Style::Pill, true, true, [0.3, 0.8, 0.5]) };
            let p = render(&sample(), None, &o, scale, 0.4).unwrap();
            let (mut n, mut sx, mut sy) = (0.0f32, 0.0f32, 0.0f32);
            for y in ((by - 20.0) * scale) as usize..((by + 20.0) * scale) as usize {
                for x in ((bx - 20.0) * scale) as usize..((bx + 20.0) * scale) as usize {
                    if p.data[(y * p.width as usize + x) * 4 + 1] > 128 {
                        n += 1.0;
                        sx += x as f32 / scale;
                        sy += y as f32 / scale;
                    }
                }
            }
            (n, sx / n, sy / n)
        };
        let (rest, rx, ry) = ink(1.0);
        let (hover, hx, hy) = ink(1.06);
        let (press, px, py) = ink(0.86);
        assert!(hover > rest * 1.08 && press < rest * 0.8, "rest {rest}, hover {hover}, press {press}");
        for (x, y) in [(hx, hy), (px, py)] {
            assert!((x - rx).abs() < 0.3 && (y - ry).abs() < 0.3, "the icon stays centred");
        }
    }

    #[test]
    fn while_opening_the_layout_is_drawn_where_it_is_hit() {
        let frame = Frame { screen: true, progress: true, align: 0.5, up: false };
        let pose = Pose { wide: 1.0, tall: 1.0, cover: 1.0, reveal: 0.75 };
        let lift = frame.lift(pose, Part::Buttons);
        assert!(lift.abs() > 0.5, "the buttons are still settling");
        let o = Opts { pose, frame, ..Opts::new(Style::Pill, true, true, [0.3, 0.8, 0.5]) };
        let scale = 2.0;
        let p = render(&sample(), None, &o, scale, 0.4).unwrap();
        let (bx, by) = frame.button(Action::Toggle);
        // The lit rows of the play/pause icon, centred on where a click lands.
        let rows: Vec<f32> = (((by - 20.0) * scale) as usize..((by + 20.0) * scale) as usize)
            .filter(|y| (((bx - 12.0) * scale) as usize..((bx + 12.0) * scale) as usize).any(|x| p.data[(y * p.width as usize + x) * 4 + 1] > 60))
            .map(|y| y as f32 / scale)
            .collect();
        let mid = (rows[0] + rows[rows.len() - 1]) / 2.0;
        assert!((mid - (by + lift)).abs() < 1.0, "drawn at {mid}, aimed at {}", by + lift);
        assert_eq!(frame.hit(bx, by + lift, pose), Some(Action::Toggle));
    }

    fn long() -> Song {
        Song { title: "Up All Night (feat. Nicki Minaj) - Extended Club Mix".into(), artist: "Violet Static and the Long Name Orchestra of the Night".into(), ..sample() }
    }

    /// The brightest pixel in each column of a box, from `l` to `r` points, between `t` and `b`.
    fn columns(p: &Pixels, scale: f32, (l, t, r, b): (f32, f32, f32, f32)) -> Vec<u8> {
        ((l * scale) as usize..(r * scale) as usize)
            .map(|x| ((t * scale) as usize..(b * scale) as usize).map(|y| p.data[(y * p.width as usize + x) * 4 + 1]).max().unwrap_or(0))
            .collect()
    }

    #[test]
    fn a_long_title_rests_readable_then_slides_with_soft_edges() {
        let scale = 2.0;
        let mut r = Renderer::new().unwrap();
        let at = |t: f32| Opts { marquee: [t, 0.0, 0.0], ..Opts::new(Style::Pill, true, true, [0.3, 0.8, 0.5]) };
        let frame = |r: &mut Renderer, song: &Song, t: f32| r.render("k", song, None, &at(t), scale, bars(0.0, false)).unwrap();
        // The closed title's box.
        let bx = (43.0, 8.0, 220.0, 32.0);
        let song = long();
        let rest = frame(&mut r, &song, 0.0);
        assert!(!r.scrolling(&song, &at(1.4), scale), "it rests first");
        assert_eq!(rest.data, frame(&mut r, &song, 1.4).data, "nothing moves while it rests");
        let cols = columns(&rest, scale, bx);
        let n = cols.len();
        assert!(cols[..(8.0 * scale) as usize].iter().any(|v| *v > 230), "the first letter is fully readable at rest");
        assert!(cols[n - 2..].iter().all(|v| *v < 40), "the right edge fades to clear: {:?}", &cols[n - 8..]);
        assert!(cols[n - (40.0 * scale) as usize..n - (20.0 * scale) as usize].iter().any(|v| *v > 230), "only near the edge");
        // Mid-glide it moves, and the left edge fades too.
        let t = marquee::HOLD + 3.0;
        assert!(r.scrolling(&song, &at(t), scale));
        let moving = frame(&mut r, &song, t);
        assert_ne!(moving.data, rest.data);
        let cols = columns(&moving, scale, bx);
        assert!(cols[..2].iter().all(|v| *v < 40), "the left edge fades while it moves: {:?}", &cols[..8]);
        // Sub-pixel steps: an eighth of a pixel of travel already changes the picture, so it glides
        // instead of stepping a pixel at a time.
        let eighth = 1.0 / (8.0 * scale * marquee::SPEED);
        assert_ne!(frame(&mut r, &song, t + eighth).data, moving.data);
        // One loop later it is back at its start without a jump.
        let width = r.strips.iter().find(|s| s.text == song.title && s.sliding).unwrap().width;
        let period = marquee::HOLD + (width + marquee::GAP) / marquee::SPEED + marquee::RAMP;
        let end = frame(&mut r, &song, period - 0.001);
        let worst = end.data.iter().zip(&rest.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst <= 6, "the loop's end matches its start, off by {worst}");
        assert!(!r.scrolling(&song, &at(period + 0.5), scale), "and rests again");
        // A title that fits never moves and needs no redraws.
        let short = sample();
        assert!(!r.scrolling(&short, &at(t), scale));
        assert_eq!(frame(&mut r, &short, 0.0).data, frame(&mut r, &short, t).data);
    }

    #[test]
    fn the_open_title_and_artist_slide_on_their_own_and_other_styles_are_unchanged() {
        let scale = 1.5;
        let frame = Frame { screen: true, progress: true, align: 0.5, up: false };
        let at = |t: f32| Opts { pose: Pose::OPEN, frame, marquee: [0.0, t, t], ..Opts::new(Style::Pill, true, true, [0.3, 0.8, 0.5]) };
        let mut r = Renderer::new().unwrap();
        let song = long();
        let rest = r.render("k", &song, None, &at(0.0), scale, bars(0.0, false)).unwrap();
        let t = marquee::HOLD + 2.0;
        assert!(r.scrolling(&song, &at(t), scale));
        let moving = r.render("k", &song, None, &at(t), scale, bars(0.0, false)).unwrap();
        let (ox, oy) = frame.origin();
        let mid = oy + island::COVER.1 + island::COVER.2 / 2.0;
        let x = ox + island::TEXT_X;
        let title = (x, mid - 21.0, ox + 360.0 - 28.0 - 35.0, mid);
        let artist = (x, mid, ox + 360.0 - 28.0, mid + 20.0);
        for bx in [title, artist] {
            assert_ne!(columns(&rest, scale, bx), columns(&moving, scale, bx), "both lines slide");
        }
        // The closed title is hidden while open, so its clock does not matter.
        assert!(!r.scrolling(&song, &Opts { marquee: [t, 0.0, 0.0], ..at(0.0) }, scale));
        // The notch and card keep their ellipsis and never move.
        for style in [Style::Notch, Style::Card] {
            let o = |t: f32| Opts { marquee: [t, t, t], ..Opts::new(style, true, true, [0.3, 0.8, 0.5]) };
            let mut r = Renderer::new().unwrap();
            let a = r.render("k", &song, None, &o(0.0), scale, bars(0.0, false)).unwrap();
            assert!(!r.scrolling(&song, &o(t), scale));
            assert_eq!(a.data, r.render("k", &song, None, &o(t), scale, bars(0.0, false)).unwrap().data);
        }
    }

    #[test]
    fn sliding_frames_are_cheap() {
        let scale = 1.5;
        let frame = Frame { screen: true, progress: true, align: 0.5, up: false };
        let song = long();
        for pose in [Pose::CLOSED, Pose::OPEN] {
            let o = |t: f32| Opts { pose, frame, marquee: [t, t, t], ..Opts::new(Style::Pill, true, true, [0.3, 0.8, 0.5]) };
            let mut r = Renderer::new().unwrap();
            r.render("k", &song, None, &o(0.0), scale, bars(0.0, false)).unwrap();
            let start = std::time::Instant::now();
            let n = 300;
            for i in 0..n {
                let t = marquee::HOLD + i as f32 / 60.0;
                assert!(r.scrolling(&song, &o(t), scale));
                r.render("k", &song, None, &o(t), scale, bars(0.4, true)).unwrap();
            }
            let per = start.elapsed().as_secs_f64() * 1000.0 / n as f64;
            println!("{pose:?}: {per:.3} ms per sliding frame");
            assert!(per < 2.0, "{per:.3} ms per frame");
        }
    }

    #[test]
    fn the_progress_bar_thickens_with_a_thumb_under_the_pointer_and_dims_when_seeking_is_off() {
        let scale = 2.0;
        let frame = Frame { screen: true, progress: true, align: 0.5, up: false };
        let (l, r, y) = frame.bar();
        let end = l + (r - l) * (74.0 / 212.0);
        let mid = (l + end) / 2.0;
        let px = |p: &Pixels, x: f32, y: f32| p.data[((y * scale) as usize * p.width as usize + (x * scale) as usize) * 4 + 1];
        let draw = |song: &Song, bar: Bar| {
            let o = Opts { pose: Pose::OPEN, frame, bar, ..Opts::new(Style::Pill, true, true, [0.3, 0.8, 0.5]) };
            Renderer::new().unwrap().render("k", song, None, &o, scale, bars(0.0, false)).unwrap()
        };
        let idle = draw(&sample(), Bar::default());
        let hover = draw(&sample(), Bar { lit: 1.0, held: 0.0 });
        let held = draw(&sample(), Bar { lit: 1.0, held: 1.0 });
        let off = draw(&Song { can_seek: false, ..sample() }, Bar { lit: 1.0, held: 1.0 });
        // At rest: a thin bar and no thumb.
        assert!(px(&idle, mid, y) > 150);
        assert!(px(&idle, mid, y + 2.8) < 40);
        assert!(px(&idle, end, y - 4.0) < 40, "no thumb");
        // Under the pointer: thicker, with a thumb at the playing spot.
        assert!(px(&hover, mid, y + 2.8) > 150);
        assert!(px(&hover, end, y - 4.0) > 200, "a thumb");
        assert!(px(&hover, end, y - 5.8) < 60);
        // Held: a larger thumb, and the times brighten.
        assert!(px(&held, end, y - 5.8) > 150);
        let (ox, _) = frame.origin();
        let label = |p: &Pixels| columns(p, scale, (ox + island::INSET, y - 9.0, ox + island::INSET + 30.0, y + 9.0)).into_iter().max().unwrap();
        assert!(label(&held) > label(&hover) + 50, "{} vs {}", label(&held), label(&hover));
        // Seeking turned off by the player: dimmed, never thickens, no thumb, even under the pointer.
        assert!(px(&off, mid, y) < 110 && px(&off, mid, y) > 40, "dimmed but still there: {}", px(&off, mid, y));
        assert!(px(&off, mid, y + 2.8) < 40);
        assert!(px(&off, end, y - 4.0) < 40);
    }

    #[test]
    fn bars_move_only_while_playing() {
        assert_ne!(bars(0.1, true), bars(0.6, true));
        assert_eq!(bars(0.1, false), bars(0.6, false));
    }
}
