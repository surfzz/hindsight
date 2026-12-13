//! Draws the input overlay: a compact block of well-rounded keys, the mouse buttons as pills and
//! a wide pad where mouse movement leaves a short fading trail, in the app's theme colours.
//! Flat fills only: no outlines around shapes, no text strokes, shadows or glows.

use hindsight_store::settings::InputKey;
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget, ID2D1StrokeStyle, D2D1_CAP_STYLE_FLAT,
    D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_FAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};

/// One key width on a 1080p frame at 100 %, in pixels.
pub const UNIT: f32 = 56.0;
const GAP: f32 = 6.0;
const KEY_ROUND: f32 = 12.0;
/// Room between the keys and the mouse column.
const SPACING: f32 = 10.0;
/// A pixel of room around everything so the soft edges are not cut.
const EDGE: f32 = 1.0;
/// The mouse column: the buttons as pills on top, the pad below.
const COLUMN: f32 = 4.0 * UNIT - GAP;
const PILL: f32 = UNIT - GAP;
const MIDDLE: f32 = 20.0;
const PAD_MIN: f32 = 2.0 * UNIT - GAP;
const PAD_ROUND: f32 = 16.0;
/// How far inside the pad the trail stays.
pub const PAD_INSET: f32 = 14.0;
const TRAIL: f32 = 5.0;
const KEY_TEXT: f32 = 20.0;
const WORD_TEXT: f32 = 14.0;
const PILL_TEXT: f32 = 16.0;
const DISTANCE_TEXT: f32 = 14.0;
const CPS_TEXT: f32 = 12.0;
/// Where the button's name and its clicks per second sit, as parts of the pill's height.
const NAME_AT: f32 = 0.35;
const CPS_AT: f32 = 0.72;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub surface: [f32; 3],
    pub ink: [f32; 3],
    pub accent: [f32; 3],
    pub accent_ink: [f32; 3],
    /// The mouse trail.
    pub trail: [f32; 3],
    /// How solid an idle key is, so a light theme still reads over a bright game.
    pub idle_alpha: f32,
}

impl Theme {
    pub fn dark(accent: [f32; 3]) -> Self {
        let ink = [0.93, 0.94, 0.96];
        Self { surface: [0.11, 0.115, 0.13], ink, accent, accent_ink: ink_on(accent), trail: ink, idle_alpha: 0.8 }
    }
}

/// White or near black, whichever reads better on a fill. White is kept while it still has a
/// contrast of about 3.9:1 or more, as bold labels this size read well at that; past it, near black
/// reads clearly better. Kept in step with `inkOn` in InputOverlayTab.tsx.
pub fn ink_on(c: [f32; 3]) -> [f32; 3] {
    if luminance(c) > 0.22 {
        [0.07, 0.07, 0.09]
    } else {
        [1.0, 1.0, 1.0]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Rect {
    fn new(l: f32, t: f32, r: f32, b: f32) -> Self {
        Self { l, t, r, b }
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.l, top: self.t, right: self.r, bottom: self.b }
    }
}

/// Where everything sits, in pixels of a 1080p frame at 100 %.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub keys: Vec<Rect>,
    /// Left, middle and right button.
    pub buttons: Option<[Rect; 3]>,
    pub pad: Option<Rect>,
    pub width: f32,
    pub height: f32,
}

impl Layout {
    pub fn new(keys: &[InputKey], mouse: bool, pad: bool) -> Self {
        let min_x = keys.iter().map(|k| k.x).fold(f32::INFINITY, f32::min);
        let min_y = keys.iter().map(|k| k.y).fold(f32::INFINITY, f32::min);
        let mut rects: Vec<Rect> = keys
            .iter()
            .map(|k| {
                let (x, y) = (k.x - min_x, k.y - min_y);
                Rect::new(x * UNIT, y * UNIT, (x + k.w) * UNIT - GAP, (y + 1.0) * UNIT - GAP)
            })
            .collect();
        let block_w = rects.iter().map(|r| r.r).fold(0.0, f32::max);
        let block_h = rects.iter().map(|r| r.b).fold(0.0, f32::max);
        let column_h = match (mouse, pad) {
            (true, true) => PILL + GAP + PAD_MIN,
            (true, false) => PILL,
            (false, true) => PAD_MIN,
            (false, false) => 0.0,
        };
        let tall = block_h.max(column_h);
        // The keys sit on the bottom line, like the bottom row of a keyboard.
        let drop = tall - block_h;
        for r in &mut rects {
            *r = Rect::new(r.l + EDGE, r.t + drop + EDGE, r.r + EDGE, r.b + drop + EDGE);
        }
        let x = if rects.is_empty() { 0.0 } else { block_w + SPACING } + EDGE;
        let buttons = mouse.then(|| {
            let top = if pad { 0.0 } else { tall - PILL } + EDGE;
            let side = (COLUMN - MIDDLE - 2.0 * GAP) / 2.0;
            let row = |l: f32, w: f32| Rect::new(l, top, l + w, top + PILL);
            [row(x, side), row(x + side + GAP, MIDDLE), row(x + side + MIDDLE + 2.0 * GAP, side)]
        });
        let pad = pad.then(|| Rect::new(x, if mouse { PILL + GAP } else { 0.0 } + EDGE, x + COLUMN, tall + EDGE));
        let width = if mouse || pad.is_some() { x - EDGE + COLUMN } else { block_w };
        Self { keys: rects, buttons, pad, width: width.max(0.0) + 2.0 * EDGE, height: tall + 2.0 * EDGE }
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.buttons.is_none() && self.pad.is_none()
    }

    /// The pad's width over its height, inside the room the trail keeps from its edge.
    pub fn aspect(&self) -> f32 {
        self.pad.map_or(1.0, |p| ((p.w() - 2.0 * PAD_INSET) / (p.h() - 2.0 * PAD_INSET).max(1.0)).max(0.1))
    }
}

/// What is held or moving right now. Levels go from 0 (at rest) to 1 (fully lit).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lit {
    pub keys: Vec<f32>,
    pub left: f32,
    pub right: f32,
    pub wheel: f32,
    /// The trail from oldest to newest: x from -aspect to aspect, y from -1 to 1, and how fresh
    /// the point is, from 0 (about to fade) to 1 (just now).
    pub trail: Vec<(f32, f32, f32)>,
    /// The readout in the pad's corner, like "6.21 m".
    pub distance: Option<String>,
    /// Clicks in the last second for the left and right button, shown in their pills.
    pub cps: Option<[u32; 2]>,
}

pub struct Pixels {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub struct Renderer {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    canvas: Option<Canvas>,
    fonts: Fonts,
    line: ID2D1StrokeStyle,
}

struct Fonts {
    key: IDWriteTextFormat,
    word: IDWriteTextFormat,
    pill: IDWriteTextFormat,
    distance: IDWriteTextFormat,
    cps: IDWriteTextFormat,
}

impl Renderer {
    pub fn new() -> Option<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let target = factory
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    usage: D2D1_RENDER_TARGET_USAGE_NONE,
                    minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
                })
                .ok()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let fonts = Fonts {
                key: text_format(&dw, KEY_TEXT, DWRITE_FONT_WEIGHT_BOLD).ok()?,
                word: text_format(&dw, WORD_TEXT, DWRITE_FONT_WEIGHT_BOLD).ok()?,
                pill: text_format(&dw, PILL_TEXT, DWRITE_FONT_WEIGHT_BOLD).ok()?,
                distance: text_format(&dw, DISTANCE_TEXT, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?,
                cps: text_format(&dw, CPS_TEXT, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?,
            };
            fonts.distance.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING).ok()?;
            fonts.distance.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_FAR).ok()?;
            let line = factory
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_FLAT,
                        endCap: D2D1_CAP_STYLE_FLAT,
                        dashCap: D2D1_CAP_STYLE_FLAT,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        miterLimit: 10.0,
                        dashStyle: D2D1_DASH_STYLE_SOLID,
                        dashOffset: 0.0,
                    },
                    None,
                )
                .ok()?;
            Some(Self { factory, dw, target, canvas: None, fonts, line })
        }
    }

    /// Draws the overlay at `scale` times its 1080p size.
    pub fn render(&mut self, layout: &Layout, labels: &[String], lit: &Lit, theme: &Theme, scale: f32) -> Option<Pixels> {
        if layout.is_empty() {
            return None;
        }
        let width = (layout.width * scale).ceil() as i32;
        let height = (layout.height * scale).ceil() as i32;
        if width <= 0 || height <= 0 || width > 4096 || height > 4096 {
            return None;
        }
        if self.canvas.as_ref().is_none_or(|c| c.width != width || c.height != height) {
            self.canvas = None;
            self.canvas = Some(Canvas::new(width, height)?);
        }
        let canvas = self.canvas.as_mut()?;
        unsafe {
            self.target.BindDC(canvas.dc, &RECT { left: 0, top: 0, right: width, bottom: height }).ok()?;
            self.target.SetDpi(96.0 * scale, 96.0 * scale);
            let rt: ID2D1RenderTarget = self.target.cast().ok()?;
            rt.BeginDraw();
            rt.Clear(Some(&color([0.0; 3], 0.0)));
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let p = Paint { rt: &rt, fonts: &self.fonts, line: &self.line, theme, aspect: layout.aspect() };
            let painted = p.all(layout, labels, lit);
            rt.EndDraw(None, None).ok()?;
            painted.ok()?;
        }
        let _ = (&self.dw, &self.factory);
        Some(Pixels { data: canvas.bytes().to_vec(), width: width as u32, height: height as u32 })
    }
}

unsafe fn text_format(dw: &IDWriteFactory, size: f32, weight: DWRITE_FONT_WEIGHT) -> Result<IDWriteTextFormat> {
    let f = dw.CreateTextFormat(
        w!("Segoe UI Variable Text"),
        None,
        weight,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size,
        w!("en-us"),
    )?;
    f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
    f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
    f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
    Ok(f)
}

fn luminance(c: [f32; 3]) -> f32 {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// How far apart two colours are in lightness, from 1 (the same) to 21 (black on white).
fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (x, y) = (luminance(a) + 0.05, luminance(b) + 0.05);
    x.max(y) / x.min(y)
}

/// The label colour on a part lit to `level`: the theme's text or the text for the lit colour,
/// whichever reads better on the fill right now, so a key fading out never has grey on grey.
pub fn label_ink(t: &Theme, level: f32) -> [f32; 3] {
    let fill = mix(t.surface, t.accent, level);
    if contrast(t.ink, fill) >= contrast(t.accent_ink, fill) {
        t.ink
    } else {
        t.accent_ink
    }
}

fn color(c: [f32; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn point(x: f32, y: f32) -> windows_numerics::Vector2 {
    windows_numerics::Vector2 { X: x, Y: y }
}

/// Where a trail point lands in the pad, in pixels.
pub fn trail_point(pad: Rect, aspect: f32, x: f32, y: f32) -> (f32, f32) {
    let half = (pad.h() / 2.0 - PAD_INSET).max(1.0);
    let x = x.clamp(-aspect, aspect);
    let y = y.clamp(-1.0, 1.0);
    (pad.l + pad.w() / 2.0 + x * half, pad.t + pad.h() / 2.0 + y * half)
}

struct Paint<'a> {
    rt: &'a ID2D1RenderTarget,
    fonts: &'a Fonts,
    line: &'a ID2D1StrokeStyle,
    theme: &'a Theme,
    aspect: f32,
}

impl Paint<'_> {
    unsafe fn brush(&self, c: [f32; 3], a: f32) -> Result<ID2D1Brush> {
        self.rt.CreateSolidColorBrush(&color(c, a), None)?.cast()
    }

    /// The fill of a part from rest to lit: the theme surface turning into the accent.
    unsafe fn fill(&self, level: f32) -> Result<ID2D1Brush> {
        let t = self.theme;
        let a = t.idle_alpha + (1.0 - t.idle_alpha) * level.clamp(0.0, 1.0);
        self.brush(mix(t.surface, t.accent, level), a)
    }

    unsafe fn label(&self, text: &str, r: Rect, format: &IDWriteTextFormat, level: f32) -> Result<()> {
        self.text(text, r, format, level, 0.94)
    }

    /// Text on a part, turning from the theme's text colour to one that reads on the lit fill.
    unsafe fn text(&self, text: &str, r: Rect, format: &IDWriteTextFormat, level: f32, alpha: f32) -> Result<()> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let ink = label_ink(self.theme, level);
        let b = self.brush(ink, alpha + (1.0 - alpha) * level.clamp(0.0, 1.0))?;
        self.rt.DrawText(&wide, format, &r.d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        Ok(())
    }

    unsafe fn all(&self, layout: &Layout, labels: &[String], lit: &Lit) -> Result<()> {
        for (i, r) in layout.keys.iter().enumerate() {
            let level = lit.keys.get(i).copied().unwrap_or(0.0);
            let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: KEY_ROUND, radiusY: KEY_ROUND };
            self.rt.FillRoundedRectangle(&shape, &self.fill(level)?);
            if let Some(label) = labels.get(i) {
                let text = label.to_uppercase();
                let format = if text.chars().count() <= 2 { &self.fonts.key } else { &self.fonts.word };
                self.label(&text, *r, format, level)?;
            }
        }
        if let Some([left, middle, right]) = layout.buttons {
            let cps = lit.cps.map(|[l, r]| (format!("{l} CPS"), format!("{r} CPS")));
            let count = |i: usize| cps.as_ref().map(|c| if i == 0 { c.0.as_str() } else { c.1.as_str() });
            for (r, level, name, clicks) in
                [(left, lit.left, "M1", count(0)), (middle, lit.wheel, "", None), (right, lit.right, "M2", count(1))]
            {
                let round = r.w().min(r.h()) / 2.0;
                self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: round, radiusY: round }, &self.fill(level)?);
                if name.is_empty() {
                    continue;
                }
                match clicks {
                    // The name above, the clicks per second below it, both centred.
                    Some(clicks) => {
                        let around = |at: f32, half: f32| Rect::new(r.l, r.t + r.h() * at - half, r.r, r.t + r.h() * at + half);
                        self.label(name, around(NAME_AT, PILL_TEXT), &self.fonts.pill, level)?;
                        self.text(clicks, around(CPS_AT, CPS_TEXT), &self.fonts.cps, level, 0.72)?;
                    }
                    None => self.label(name, r, &self.fonts.pill, level)?,
                }
            }
        }
        if let Some(p) = layout.pad {
            self.pad(p, lit)?;
        }
        Ok(())
    }

    /// A wide pad where the mouse leaves a short trail that thins and fades, and the distance.
    unsafe fn pad(&self, p: Rect, lit: &Lit) -> Result<()> {
        let shape = D2D1_ROUNDED_RECT { rect: p.d2d(), radiusX: PAD_ROUND, radiusY: PAD_ROUND };
        self.rt.FillRoundedRectangle(&shape, &self.fill(0.0)?);
        let (ink, trail) = (self.theme.ink, self.theme.trail);
        if let Some(text) = &lit.distance {
            let room = Rect::new(p.l + PAD_INSET, p.t + PAD_INSET, p.r - PAD_INSET * 0.85, p.b - PAD_INSET * 0.6);
            let wide: Vec<u16> = text.encode_utf16().collect();
            let b = self.brush(ink, 0.62)?;
            self.rt.DrawText(&wide, &self.fonts.distance, &room.d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
        let at = |x: f32, y: f32| trail_point(p, self.aspect, x, y);
        for pair in lit.trail.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let fresh = ((a.2 + b.2) / 2.0).clamp(0.0, 1.0);
            if fresh <= 0.01 {
                continue;
            }
            let (ax, ay) = at(a.0, a.1);
            let (bx, by) = at(b.0, b.1);
            let brush = self.brush(trail, fresh.powf(1.3))?;
            self.rt.DrawLine(point(ax, ay), point(bx, by), &brush, TRAIL * (0.35 + 0.65 * fresh), self.line);
        }
        if let Some(&(x, y, fresh)) = lit.trail.last() {
            if fresh > 0.01 {
                let (hx, hy) = at(x, y);
                let r = TRAIL * 0.62;
                let b = self.brush(trail, fresh.powf(1.3))?;
                self.rt.FillEllipse(&D2D1_ELLIPSE { point: point(hx, hy), radiusX: r, radiusY: r }, &b);
            }
        }
        Ok(())
    }
}

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

// The canvas only lives on the input overlay's own thread.
unsafe impl Send for Canvas {}

impl Canvas {
    fn new(width: i32, height: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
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
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, bitmap.into());
            Some(Self { dc, bitmap, old, bits: bits as *mut u8, width, height })
        }
    }

    fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.bits, (self.width * self.height * 4) as usize) }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: &str, x: f32, y: f32, w: f32) -> InputKey {
        InputKey::new(code, x, y, w)
    }

    fn wasd() -> [InputKey; 4] {
        [k("KeyW", 1.0, 0.0, 1.0), k("KeyA", 0.0, 1.0, 1.0), k("KeyS", 1.0, 1.0, 1.0), k("KeyD", 2.0, 1.0, 1.0)]
    }

    #[test]
    fn the_keys_sit_left_and_the_mouse_column_right() {
        let l = Layout::new(&wasd(), true, true);
        assert_eq!(l.keys.len(), 4);
        let (w, a) = (l.keys[0], l.keys[1]);
        assert!((w.w() - (UNIT - GAP)).abs() < 1e-4);
        assert!((a.t - w.t - UNIT).abs() < 1e-4);
        // Two rows are shorter than the column, so the keys sit on its bottom line.
        let pad = l.pad.unwrap();
        assert!((a.b - pad.b).abs() < 1e-4);
        let [m1, m3, m2] = l.buttons.unwrap();
        assert!(m1.l >= 3.0 * UNIT - GAP + SPACING);
        assert!(m1.w() > 3.0 * m3.w() && (m1.w() - m2.w()).abs() < 1e-4);
        assert!((m1.l - pad.l).abs() < 1e-4 && (m2.r - pad.r).abs() < 1e-4);
        assert!(pad.t > m1.b && pad.w() > pad.h());
        assert!((l.width - (pad.r + EDGE)).abs() < 1e-3);
        assert!((l.height - (PILL + GAP + PAD_MIN + 2.0 * EDGE)).abs() < 1e-3);
    }

    #[test]
    fn without_the_pad_the_buttons_sit_by_the_bottom_row() {
        let l = Layout::new(&wasd(), true, false);
        assert!(l.pad.is_none());
        let [m1, _, _] = l.buttons.unwrap();
        assert!((m1.b - l.keys[1].b).abs() < 1e-4);
        let l = Layout::new(&wasd(), false, true);
        assert!(l.buttons.is_none());
        assert!((l.pad.unwrap().h() - PAD_MIN).abs() < 1e-4);
    }

    #[test]
    fn keys_far_from_the_origin_are_pulled_in() {
        let l = Layout::new(&[k("Space", 3.0, 2.0, 3.0)], false, false);
        assert_eq!(l.keys[0], Rect::new(EDGE, EDGE, 3.0 * UNIT - GAP + EDGE, UNIT - GAP + EDGE));
        assert!(l.buttons.is_none() && l.pad.is_none());
    }

    #[test]
    fn nothing_chosen_draws_nothing() {
        let l = Layout::new(&[], false, false);
        assert!(l.is_empty());
        let l = Layout::new(&[], false, true);
        assert!(!l.is_empty());
        assert!(l.pad.unwrap().l <= EDGE + 0.01);
    }

    #[test]
    fn the_trail_stays_inside_the_pad() {
        let l = Layout::new(&wasd(), true, true);
        let p = l.pad.unwrap();
        let a = l.aspect();
        assert!(a > 1.0);
        let (cx, cy) = trail_point(p, a, 0.0, 0.0);
        assert!((cx - (p.l + p.r) / 2.0).abs() < 1e-3 && (cy - (p.t + p.b) / 2.0).abs() < 1e-3);
        let (x, y) = trail_point(p, a, 99.0, -99.0);
        assert!((x - (p.r - PAD_INSET)).abs() < 1e-3 && (y - (p.t + PAD_INSET)).abs() < 1e-3);
    }

    #[test]
    fn the_label_colour_reads_on_its_fill() {
        assert_eq!(ink_on([1.0, 1.0, 1.0]), [0.07, 0.07, 0.09]);
        assert_eq!(ink_on([0.3, 0.45, 1.0]), [1.0, 1.0, 1.0]);
        // Bright picks like yellow, light green or pink get dark text; deep ones keep white.
        let dark = [0.07, 0.07, 0.09];
        for c in [[1.0, 0.82, 0.25], [0.24, 0.86, 0.52], [1.0, 0.37, 0.69], [0.18, 0.77, 1.0]] {
            assert_eq!(ink_on(c), dark, "{c:?}");
        }
        for c in [[0.48, 0.12, 0.84], [0.9, 0.1, 0.2], [0.0, 0.0, 0.0]] {
            assert_eq!(ink_on(c), [1.0, 1.0, 1.0], "{c:?}");
        }
        // Whichever is picked keeps a clear contrast on any fill.
        for v in 0..=255u32 {
            for c in [[v as f32 / 255.0, 0.0, 0.0], [0.0, v as f32 / 255.0, 0.0], [0.0, 0.0, v as f32 / 255.0], [v as f32 / 255.0; 3]] {
                assert!(contrast(c, ink_on(c)) >= 3.8, "{c:?}");
            }
        }
    }

    #[test]
    fn labels_stay_readable_while_a_key_fades() {
        let light = Theme { surface: [1.0; 3], ink: [0.09, 0.09, 0.11], trail: [0.09, 0.09, 0.11], idle_alpha: 0.88, ..Theme::dark([0.0; 3]) };
        for base in [Theme::dark([0.0; 3]), light] {
            for accent in [[1.0, 0.37, 0.69], [1.0, 0.82, 0.25], [0.3, 0.45, 1.0], [0.48, 0.12, 0.84], [0.96, 0.96, 0.97]] {
                let t = Theme { accent, accent_ink: ink_on(accent), ..base };
                for step in 0..=20 {
                    let level = step as f32 / 20.0;
                    let fill = mix(t.surface, t.accent, level);
                    assert!(contrast(label_ink(&t, level), fill) >= 3.5, "{accent:?} at {level}");
                }
            }
        }
    }

    #[test]
    fn a_frame_is_drawn_at_the_asked_size() {
        let Some(mut r) = Renderer::new() else { return };
        let keys = [k("KeyW", 1.0, 0.0, 1.0), k("KeyA", 0.0, 1.0, 1.0)];
        let l = Layout::new(&keys, true, true);
        let lit = Lit {
            keys: vec![1.0, 0.0],
            left: 1.0,
            trail: vec![(0.0, 0.0, 0.2), (0.4, -0.2, 0.6), (0.8, -0.3, 1.0)],
            distance: Some("6.21 m".into()),
            cps: Some([8, 0]),
            ..Default::default()
        };
        let p = r.render(&l, &["W".into(), "A".into()], &lit, &Theme::dark([0.3, 0.5, 1.0]), 2.0).unwrap();
        assert_eq!(p.width, (l.width * 2.0).ceil() as u32);
        assert_eq!(p.height, (l.height * 2.0).ceil() as u32);
        assert!(p.data.chunks_exact(4).any(|px| px[3] == 255));
        assert!(p.data.chunks_exact(4).any(|px| px[3] == 0));
    }
}
