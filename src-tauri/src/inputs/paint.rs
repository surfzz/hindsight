//! Draws the input overlay: a compact block of well-rounded keys, the mouse buttons as pills and
//! a wide pad where mouse movement leaves a short fading trail, in the app's theme colours.
//! Flat fills only: no outlines around shapes, no text strokes, shadows or glows.

use hindsight_store::settings::InputKey;
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, D2D1_ANTIALIAS_MODE_ALIASED, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget, ID2D1StrokeStyle, D2D1_CAP_STYLE_FLAT,
    D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_FAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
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
/// Proof mode's bar on top with the date and time, and the narrowest it gets.
pub const STAMP: f32 = 34.0;
const STAMP_MIN: f32 = 440.0;
const STAMP_INSET: f32 = 14.0;
const CLOCK_TEXT: f32 = 17.0;
const NOTE_TEXT: f32 = 13.0;
/// How solid keys are while Proof mode hides them.
const MUTED: f32 = 0.4;
/// Proof mode's chips beside the block: their column's width, a chip's height, the room
/// between the block and the column, and the text.
pub const CHIP_W: f32 = 118.0;
const CHIP_H: f32 = 36.0;
const CHIP_MIN: f32 = 56.0;
const CHIP_SPACING: f32 = 16.0;
const CHIP_TEXT: f32 = 15.0;
/// How small a chip starts as it pops in, and how small it gets as it shrinks away.
const CHIP_FROM: f32 = 0.5;
const CHIP_TO: f32 = 0.55;
/// How much a chip already showing swells when its key is pressed again.
const CHIP_BUMP: f32 = 0.06;
/// How strong the burst of colour on a press is, and how far it mixes the accent toward white.
const BURST: f32 = 0.45;
const BURST_LIGHT: f32 = 0.42;
const CHIP_COLS: usize = 2;
const CHIP_PER_COL: usize = 7;
const CHIP_AREA_W: f32 = CHIP_COLS as f32 * CHIP_W + (CHIP_COLS - 1) as f32 * GAP;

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
    /// Proof mode's date and time bar, across the top.
    pub stamp: Option<Rect>,
    /// Proof mode's column of chips, on the side facing into the screen.
    pub side: Option<Side>,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Side {
    pub column: Rect,
    /// The line between the chips' part of the picture and the rest, half way through the room
    /// between them, so either can be drawn again on its own.
    pub split: f32,
    /// The column is left of the block, for the right corners.
    pub left: bool,
    /// Chips stack down from the top, for the top corners, or else up from the bottom.
    pub from_top: bool,
}

/// A part of the picture in pixels: columns `x0..x1` and rows `y0..y1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

/// The parts of a picture that are drawn again on their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Proof mode's date and time bar.
    Stamp,
    /// Proof mode's chips.
    Side,
}

impl Layout {
    pub fn new(keys: &[InputKey], mouse: bool, pad: bool) -> Self {
        Self::with_stamp(keys, mouse, pad, false)
    }

    /// The layout with Proof mode's date and time bar across the top when `stamp` is set. The
    /// keys and mouse move down below it, and the whole gets wide enough for the bar's text.
    pub fn with_stamp(keys: &[InputKey], mouse: bool, pad: bool, stamp: bool) -> Self {
        let mut l = Self::plain(keys, mouse, pad);
        if !stamp {
            return l;
        }
        let down = STAMP + GAP;
        let shift = |r: &mut Rect| *r = Rect::new(r.l, r.t + down, r.r, r.b + down);
        l.keys.iter_mut().for_each(shift);
        if let Some(b) = l.buttons.as_mut() {
            b.iter_mut().for_each(shift);
        }
        if let Some(p) = l.pad.as_mut() {
            shift(p);
        }
        l.width = l.width.max(STAMP_MIN + 2.0 * EDGE);
        l.height += down;
        l.stamp = Some(Rect::new(EDGE, EDGE, l.width - EDGE, EDGE + STAMP));
        l
    }

    fn plain(keys: &[InputKey], mouse: bool, pad: bool) -> Self {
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
        Self { keys: rects, buttons, pad, stamp: None, side: None, width: width.max(0.0) + 2.0 * EDGE, height: tall + 2.0 * EDGE }
    }

    /// Adds Proof mode's column of chips beside everything: right of it with `left` false, as
    /// for the left corners, or left of it, moving the rest over. The picture keeps that room
    /// even with no chips, so nothing moves when one pops up.
    pub fn with_side(mut self, left: bool, from_top: bool) -> Self {
        let room = CHIP_AREA_W + CHIP_SPACING;
        let (column, split) = if left {
            let over = |r: &mut Rect| *r = Rect::new(r.l + room, r.t, r.r + room, r.b);
            self.keys.iter_mut().for_each(over);
            if let Some(b) = self.buttons.as_mut() {
                b.iter_mut().for_each(over);
            }
            for r in [self.pad.as_mut(), self.stamp.as_mut()].into_iter().flatten() {
                over(r);
            }
            (Rect::new(EDGE, EDGE, EDGE + CHIP_AREA_W, self.height - EDGE), EDGE + CHIP_AREA_W + CHIP_SPACING / 2.0)
        } else {
            let l = self.width - EDGE + CHIP_SPACING;
            (Rect::new(l, EDGE, l + CHIP_AREA_W, self.height - EDGE), self.width - EDGE + CHIP_SPACING / 2.0)
        };
        self.width += room;
        self.side = Some(Side { column, split, left, from_top });
        self
    }

    /// The picture's size in pixels at `scale`.
    pub fn pixels(&self, scale: f32) -> (u32, u32) {
        ((self.width * scale).ceil() as u32, (self.height * scale).ceil() as u32)
    }

    /// Where the chips' part of the picture ends or starts, in pixels.
    fn split_at(&self, scale: f32) -> Option<u32> {
        let (w, _) = self.pixels(scale);
        self.side.map(|s| ((s.split * scale).round() as u32).min(w))
    }

    /// The part of the picture `part` covers at `scale`: the chips' columns top to bottom, or
    /// the bar's rows beside them.
    pub fn region(&self, part: Part, scale: f32) -> Option<Region> {
        let (w, h) = self.pixels(scale);
        let split = self.split_at(scale);
        let left = self.side.is_some_and(|s| s.left);
        match part {
            Part::Side => {
                let split = split?;
                Some(if left { Region { x0: 0, y0: 0, x1: split, y1: h } } else { Region { x0: split, y0: 0, x1: w, y1: h } })
            }
            Part::Stamp => {
                self.stamp?;
                let rows = stamp_rows(scale).min(h);
                let (x0, x1) = match split {
                    Some(s) if left => (s, w),
                    Some(s) => (0, s),
                    None => (0, w),
                };
                Some(Region { x0, y0: 0, x1, y1: rows })
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.buttons.is_none() && self.pad.is_none() && self.stamp.is_none()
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
    /// Proof mode's date and time, and a short note beside it, like why keys are hidden.
    pub stamp: Option<Stamp>,
    /// Proof mode hides the keys for now, so they are drawn faint and never lit.
    pub muted: bool,
    /// Proof mode's chips for keys outside the block, oldest first.
    pub chips: Vec<Chip>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stamp {
    pub clock: String,
    pub note: Option<String>,
}

/// A chip beside the block for a key outside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chip {
    pub name: &'static str,
    /// From 0 (at rest) to 1 (fully lit).
    pub level: f32,
    /// From 0 (gone) to 1 (fully in), eased as it is drawn.
    pub show: f32,
    /// Its place in the stack from the corner's edge, 0 first, between two while it slides.
    pub slot: f32,
    /// The burst of colour from its last press, from 1 (just pressed) to 0.
    pub flash: f32,
    /// It was let go a while ago and is shrinking away, so `show` runs down.
    pub leaving: bool,
}

/// A chip's width for its name: wide enough for the text, kept within the column.
pub fn chip_width(name: &str) -> f32 {
    (26.0 + 8.0 * name.chars().count() as f32).clamp(CHIP_MIN, CHIP_W)
}

/// How tall `count` stacked chips are.
#[cfg(test)]
pub fn stack_height(count: usize) -> f32 {
    count as f32 * (CHIP_H + GAP) - GAP
}

/// A springy pop from 0 to 1: one soft overshoot of about 12% near a third of the way, a small
/// settle, then exactly 1.
pub fn spring(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    if p >= 1.0 {
        return 1.0;
    }
    1.0 - (-6.0 * p).exp() * (9.0 * p).cos()
}

/// How a chip looks right now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChipLook {
    /// Its box at full size in its place.
    pub rect: Rect,
    /// How solid it is, 0 to 1.
    pub alpha: f32,
    /// How much it is scaled across and down, around `anchor`, the middle of its block side.
    pub scale: (f32, f32),
    pub anchor: (f32, f32),
    /// The burst of colour from a press, 0 to 1.
    pub burst: f32,
}

/// Where a chip sits in the column and how it looks: it pops out of the block's side with a
/// springy overshoot, bursts with colour on each press, and shrinks back toward the block as it
/// leaves.
pub fn chip_look(side: &Side, chip: &Chip) -> ChipLook {
    let (w, h) = (chip_width(chip.name), CHIP_H);
    let step = CHIP_H + GAP;
    let c = side.column;
    let col = (chip.slot.floor().max(0.0) as usize) / CHIP_PER_COL;
    let row = chip.slot - (col * CHIP_PER_COL) as f32;
    let mid = if side.from_top { c.t + row * step + CHIP_H / 2.0 } else { c.b - row * step - CHIP_H / 2.0 };
    // Extra columns wrap further in, away from the block.
    let shift = col as f32 * (CHIP_W + GAP);
    let (rect, inner) = if side.left {
        let right = c.r - shift;
        (Rect::new(right - w, mid - h / 2.0, right, mid + h / 2.0), right)
    } else {
        let left = c.l + shift;
        (Rect::new(left, mid - h / 2.0, left + w, mid + h / 2.0), left)
    };
    let show = chip.show.clamp(0.0, 1.0);
    let flash = chip.flash.clamp(0.0, 1.0);
    let (mut s, alpha) = if chip.leaving {
        let e = show * show * (3.0 - 2.0 * show);
        (CHIP_TO + (1.0 - CHIP_TO) * e, show.powf(1.5))
    } else {
        (CHIP_FROM + (1.0 - CHIP_FROM) * spring(show), (show * 4.0).min(1.0))
    };
    // Pressed again while fully in: a quick swell. (A new chip's own pop covers its first press.)
    if !chip.leaving && show >= 1.0 && flash > 0.25 {
        s += CHIP_BUMP * (std::f32::consts::PI * (1.0 - flash) / 0.75).sin();
    }
    // A full-width chip never grows past its column, so the picture's edge never cuts it.
    let sx = s.min((CHIP_W / w).max(1.0));
    ChipLook { rect, alpha, scale: (sx, s), anchor: (inner, mid), burst: if chip.leaving { 0.0 } else { flash * flash } }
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
    /// The whole picture's canvas, then a small one for each part drawn on its own.
    canvases: [Option<Canvas>; 3],
    fonts: Fonts,
    line: ID2D1StrokeStyle,
}

struct Fonts {
    key: IDWriteTextFormat,
    word: IDWriteTextFormat,
    pill: IDWriteTextFormat,
    distance: IDWriteTextFormat,
    cps: IDWriteTextFormat,
    clock: IDWriteTextFormat,
    note: IDWriteTextFormat,
    chip: IDWriteTextFormat,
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
                clock: text_format(&dw, CLOCK_TEXT, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?,
                note: text_format(&dw, NOTE_TEXT, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?,
                chip: text_format(&dw, CHIP_TEXT, DWRITE_FONT_WEIGHT_BOLD).ok()?,
            };
            fonts.distance.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING).ok()?;
            fonts.distance.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_FAR).ok()?;
            fonts.clock.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING).ok()?;
            fonts.note.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING).ok()?;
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
            Some(Self { factory, dw, target, canvases: [None, None, None], fonts, line })
        }
    }

    /// Draws the overlay at `scale` times its 1080p size.
    pub fn render(&mut self, layout: &Layout, labels: &[String], lit: &Lit, theme: &Theme, scale: f32) -> Option<Pixels> {
        if layout.is_empty() {
            return None;
        }
        let (w, h) = layout.pixels(scale);
        let whole = Region { x0: 0, y0: 0, x1: w, y1: h };
        let clip = chip_clip(layout, scale);
        self.draw(0, whole, scale, theme, layout.aspect(), clip, |p| unsafe { p.all(layout, labels, lit) })
    }

    /// Only one part of the picture `render` draws, and where it goes in it. Proof mode's clock
    /// changes ten times a second and its chips move while they pop in or out, and drawing just
    /// that part is far cheaper than the whole overlay.
    pub fn render_part(&mut self, layout: &Layout, lit: &Lit, theme: &Theme, scale: f32, part: Part) -> Option<(Pixels, Region)> {
        let at = layout.region(part, scale)?;
        let clip = chip_clip(layout, scale);
        let p = match part {
            Part::Stamp => {
                let bar = layout.stamp?;
                self.draw(1, at, scale, theme, layout.aspect(), clip, |p| unsafe { p.stamp(bar, lit.stamp.as_ref()) })?
            }
            Part::Side => {
                let side = layout.side?;
                self.draw(2, at, scale, theme, layout.aspect(), clip, |p| unsafe { p.chips(&side, &lit.chips) })?
            }
        };
        Some((p, at))
    }

    /// Draws `region` of the picture on canvas `slot`, with what `paint` draws for the whole.
    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, slot: usize, region: Region, scale: f32, theme: &Theme, aspect: f32, clip: Option<Rect>, paint: impl FnOnce(&Paint) -> Result<()>) -> Option<Pixels> {
        let width = region.x1.saturating_sub(region.x0) as i32;
        let height = region.y1.saturating_sub(region.y0) as i32;
        if width <= 0 || height <= 0 || width > 4096 || height > 4096 {
            return None;
        }
        let slot = &mut self.canvases[slot];
        if slot.as_ref().is_none_or(|c| c.width != width || c.height != height) {
            *slot = None;
            *slot = Some(Canvas::new(width, height)?);
        }
        let canvas = slot.as_mut()?;
        unsafe {
            self.target.BindDC(canvas.dc, &RECT { left: 0, top: 0, right: width, bottom: height }).ok()?;
            self.target.SetDpi(96.0 * scale, 96.0 * scale);
            let rt: ID2D1RenderTarget = self.target.cast().ok()?;
            rt.BeginDraw();
            rt.SetTransform(&windows_numerics::Matrix3x2::translation(-(region.x0 as f32) / scale, -(region.y0 as f32) / scale));
            rt.Clear(Some(&color([0.0; 3], 0.0)));
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let p = Paint { rt: &rt, fonts: &self.fonts, line: &self.line, theme, aspect, clip };
            let painted = paint(&p);
            rt.EndDraw(None, None).ok()?;
            painted.ok()?;
        }
        let _ = (&self.dw, &self.factory);
        Some(Pixels { data: canvas.bytes().to_vec(), width: width as u32, height: height as u32 })
    }
}

/// How many rows at the top of the picture hold only the stamp bar: down to half way through
/// the gap below it, so nothing else reaches them.
pub fn stamp_rows(scale: f32) -> u32 {
    ((EDGE + STAMP + GAP / 2.0) * scale).floor() as u32
}

/// The chips' part of the picture in 1080p pixels, on whole pixels at `scale`. Chips are kept
/// inside it as they slide, so it can be drawn again on its own and still match.
fn chip_clip(layout: &Layout, scale: f32) -> Option<Rect> {
    let r = layout.region(Part::Side, scale)?;
    Some(Rect::new(r.x0 as f32 / scale, r.y0 as f32 / scale, r.x1 as f32 / scale, r.y1 as f32 / scale))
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
    /// The chips' part of the picture, which chips never leave.
    clip: Option<Rect>,
}

impl Paint<'_> {
    unsafe fn brush(&self, c: [f32; 3], a: f32) -> Result<ID2D1Brush> {
        self.rt.CreateSolidColorBrush(&color(c, a), None)?.cast()
    }

    /// The fill of a part from rest to lit: the theme surface turning into the accent.
    unsafe fn fill(&self, level: f32) -> Result<ID2D1Brush> {
        self.fill_at(level, 1.0)
    }

    /// The fill, with its alpha times `k`, so hidden keys can be drawn faint.
    unsafe fn fill_at(&self, level: f32, k: f32) -> Result<ID2D1Brush> {
        let t = self.theme;
        let a = t.idle_alpha + (1.0 - t.idle_alpha) * level.clamp(0.0, 1.0);
        self.brush(mix(t.surface, t.accent, level), a * k)
    }

    unsafe fn label(&self, text: &str, r: Rect, format: &IDWriteTextFormat, level: f32) -> Result<()> {
        self.text(text, r, format, level, 0.94)
    }

    /// Text on a part, turning from the theme's text colour to one that reads on the lit fill.
    unsafe fn text(&self, text: &str, r: Rect, format: &IDWriteTextFormat, level: f32, alpha: f32) -> Result<()> {
        self.text_at(text, r, format, level, alpha, 1.0)
    }

    unsafe fn text_at(&self, text: &str, r: Rect, format: &IDWriteTextFormat, level: f32, alpha: f32, k: f32) -> Result<()> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let ink = label_ink(self.theme, level);
        let b = self.brush(ink, (alpha + (1.0 - alpha) * level.clamp(0.0, 1.0)) * k)?;
        self.rt.DrawText(&wide, format, &r.d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        Ok(())
    }

    unsafe fn all(&self, layout: &Layout, labels: &[String], lit: &Lit) -> Result<()> {
        if let Some(bar) = layout.stamp {
            self.stamp(bar, lit.stamp.as_ref())?;
        }
        let k = if lit.muted { MUTED } else { 1.0 };
        for (i, r) in layout.keys.iter().enumerate() {
            let level = if lit.muted { 0.0 } else { lit.keys.get(i).copied().unwrap_or(0.0) };
            let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: KEY_ROUND, radiusY: KEY_ROUND };
            self.rt.FillRoundedRectangle(&shape, &self.fill_at(level, k)?);
            if let Some(label) = labels.get(i) {
                let text = label.to_uppercase();
                let format = if text.chars().count() <= 2 { &self.fonts.key } else { &self.fonts.word };
                self.text_at(&text, *r, format, level, 0.94, k)?;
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
        if let Some(side) = &layout.side {
            self.chips(side, &lit.chips)?;
        }
        Ok(())
    }

    /// Proof mode's chips: flat pills like the mouse buttons that pop out of the block's side,
    /// burst with colour on each press, stay lit while held, then shrink away. Kept inside their
    /// part of the picture.
    unsafe fn chips(&self, side: &Side, chips: &[Chip]) -> Result<()> {
        if chips.is_empty() {
            return Ok(());
        }
        if let Some(c) = self.clip {
            self.rt.PushAxisAlignedClip(&c.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        let drawn = chips.iter().try_for_each(|chip| self.chip(side, chip));
        if self.clip.is_some() {
            self.rt.PopAxisAlignedClip();
        }
        drawn
    }

    unsafe fn chip(&self, side: &Side, chip: &Chip) -> Result<()> {
        let look = chip_look(side, chip);
        if look.alpha <= 0.004 || look.scale.0 <= 0.01 {
            return Ok(());
        }
        let mut base = windows_numerics::Matrix3x2::default();
        self.rt.GetTransform(&mut base);
        let around = windows_numerics::Vector2 { X: look.anchor.0, Y: look.anchor.1 };
        self.rt.SetTransform(&(windows_numerics::Matrix3x2::scale_around(look.scale.0, look.scale.1, around) * base));
        let r = look.rect;
        let round = r.h() / 2.0;
        let drawn = (|| {
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: round, radiusY: round }, &self.fill_at(chip.level, look.alpha)?);
            // The burst: the whole chip flashes a lighter accent, then settles to its lit colour.
            if look.burst > 0.004 {
                let light = mix(self.theme.accent, [1.0, 1.0, 1.0], BURST_LIGHT);
                let b = self.brush(light, BURST * look.burst * look.alpha)?;
                self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: round, radiusY: round }, &b);
            }
            self.text_at(chip.name, r, &self.fonts.chip, chip.level, 0.94, look.alpha)
        })();
        self.rt.SetTransform(&base);
        drawn
    }

    /// Proof mode's bar: the date and time on the left, a short note on the right, flat text on
    /// the same fill as an idle key.
    unsafe fn stamp(&self, bar: Rect, stamp: Option<&Stamp>) -> Result<()> {
        let shape = D2D1_ROUNDED_RECT { rect: bar.d2d(), radiusX: KEY_ROUND, radiusY: KEY_ROUND };
        self.rt.FillRoundedRectangle(&shape, &self.fill(0.0)?);
        let Some(stamp) = stamp else { return Ok(()) };
        let room = Rect::new(bar.l + STAMP_INSET, bar.t, bar.r - STAMP_INSET, bar.b);
        let ink = self.theme.ink;
        let wide: Vec<u16> = stamp.clock.encode_utf16().collect();
        self.rt.DrawText(&wide, &self.fonts.clock, &room.d2d(), &self.brush(ink, 0.94)?, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        if let Some(note) = &stamp.note {
            let wide: Vec<u16> = note.encode_utf16().collect();
            self.rt.DrawText(&wide, &self.fonts.note, &room.d2d(), &self.brush(ink, 0.62)?, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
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
    fn the_proof_stamp_sits_on_top_and_moves_the_rest_down() {
        let plain = Layout::new(&wasd(), true, true);
        let l = Layout::with_stamp(&wasd(), true, true, true);
        let bar = l.stamp.unwrap();
        assert_eq!((bar.l, bar.t, bar.h()), (EDGE, EDGE, STAMP));
        assert!((bar.r - (l.width - EDGE)).abs() < 1e-4);
        assert!(l.width >= plain.width && l.width >= STAMP_MIN);
        let down = STAMP + GAP;
        assert!((l.height - plain.height - down).abs() < 1e-4);
        assert!((l.keys[0].t - plain.keys[0].t - down).abs() < 1e-4);
        assert!((l.pad.unwrap().t - plain.pad.unwrap().t - down).abs() < 1e-4);
        assert!(l.keys.iter().all(|k| k.t >= bar.b + GAP - 1e-4));
        assert_eq!(l.aspect(), plain.aspect());
        assert_eq!(Layout::with_stamp(&wasd(), true, true, false), plain);
        assert!(!Layout::with_stamp(&[], false, false, true).is_empty());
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
        // With the stamp, the bar is drawn on top, and muted keys are fainter than idle ones.
        let l = Layout::with_stamp(&keys, true, true, true);
        let stamp = Some(Stamp { clock: "2026-12-14 21:07:33.4 UTC+1".into(), note: Some("Keys hidden while typing".into()) });
        let idle = Lit { keys: vec![0.0, 0.0], stamp: stamp.clone(), ..Default::default() };
        let theme = Theme::dark([0.3, 0.5, 1.0]);
        let a = r.render(&l, &["W".into(), "A".into()], &idle, &theme, 1.0).unwrap();
        let b = r.render(&l, &["W".into(), "A".into()], &Lit { muted: true, ..idle }, &theme, 1.0).unwrap();
        assert_eq!((a.width, a.height), ((l.width).ceil() as u32, (l.height).ceil() as u32));
        let alpha_at = |p: &Pixels, x: f32, y: f32| p.data[((y as u32 * p.width + x as u32) * 4 + 3) as usize];
        let key = l.keys[0];
        let (kx, ky) = (key.l + 5.0, key.t + key.h() / 2.0);
        assert!(alpha_at(&b, kx, ky) < alpha_at(&a, kx, ky), "{} {}", alpha_at(&b, kx, ky), alpha_at(&a, kx, ky));
        let bar = l.stamp.unwrap();
        assert!(alpha_at(&a, bar.r - 4.0, bar.t + STAMP / 2.0) > 150);
        // Just the bar gives the very same top rows, at any size.
        for scale in [1.0, 1.333, 2.0] {
            let lit = Lit { keys: vec![1.0, 0.0], stamp: stamp.clone(), ..Default::default() };
            let full = r.render(&l, &["W".into(), "A".into()], &lit, &theme, scale).unwrap();
            let (strip, at) = r.render_part(&l, &lit, &theme, scale, Part::Stamp).unwrap();
            assert_eq!((strip.width, strip.height), (full.width, stamp_rows(scale)));
            assert_eq!(at, Region { x0: 0, y0: 0, x1: full.width, y1: stamp_rows(scale) });
            assert!(strip.data == full.data[..strip.data.len()], "at {scale}");
        }
    }

    /// The pixels of `region` in a whole picture.
    fn cut(p: &Pixels, at: Region) -> Vec<u8> {
        let mut out = Vec::new();
        for y in at.y0..at.y1 {
            let row = ((y * p.width + at.x0) * 4) as usize;
            out.extend_from_slice(&p.data[row..row + ((at.x1 - at.x0) * 4) as usize]);
        }
        out
    }

    #[test]
    fn the_chip_column_faces_into_the_screen_and_keeps_its_room() {
        let base = Layout::with_stamp(&wasd(), true, true, true);
        // Left corners: the column goes right of everything, which stays put.
        let l = base.clone().with_side(false, false);
        let side = l.side.unwrap();
        assert_eq!((l.keys.clone(), l.pad, l.stamp), (base.keys.clone(), base.pad, base.stamp));
        assert!((l.width - base.width - CHIP_AREA_W - CHIP_SPACING).abs() < 1e-4 && l.height == base.height);
        assert!(side.column.l > base.pad.unwrap().r && (side.column.r - (l.width - EDGE)).abs() < 1e-4);
        assert!(side.split > base.stamp.unwrap().r && side.split < side.column.l);
        // Right corners: the column goes left, and the rest moves over.
        let l = base.clone().with_side(true, true);
        let side = l.side.unwrap();
        assert_eq!(side.column.l, EDGE);
        assert!(l.keys[0].l > side.column.r && (l.keys[0].l - base.keys[0].l - CHIP_AREA_W - CHIP_SPACING).abs() < 1e-4);
        assert!(l.stamp.unwrap().l > side.split && side.split > side.column.r);
        assert_eq!(l.aspect(), base.aspect());
        // Chips stack from the corner's edge: up from the bottom, or down from the top, and wrap at 7.
        let chip = |slot: f32| Chip { name: "F1", level: 1.0, show: 1.0, slot, flash: 0.0, leaving: false };
        let up = base.clone().with_side(false, false).side.unwrap();
        let rect = |side: &Side, c: &Chip| (chip_look(side, c).rect, chip_look(side, c).alpha);
        let (a, _) = rect(&up, &chip(0.0));
        let (b, _) = rect(&up, &chip(1.0));
        let (col2, _) = rect(&up, &chip(CHIP_PER_COL as f32));
        assert!((a.b - up.column.b).abs() < 1e-4 && b.b < a.t && (a.l - up.column.l).abs() < 1e-4);
        assert!((col2.b - up.column.b).abs() < 1e-4 && col2.l > a.l);
        let (a, k) = rect(&side, &chip(0.0));
        assert!((a.t - side.column.t).abs() < 1e-4 && (a.r - side.column.r).abs() < 1e-4 && k == 1.0);
        // Popping in, it grows out of the block's side, overshoots a little, then settles.
        let look = |c: Chip| chip_look(&up, &c);
        let early = look(Chip { show: 0.05, ..chip(0.0) });
        assert!(early.scale.1 < 0.8 && early.alpha < 1.0 && early.anchor.0 == up.column.l);
        let peak = (1..20).map(|i| look(Chip { show: i as f32 / 20.0, ..chip(0.0) }).scale.1).fold(0.0, f32::max);
        assert!(peak > 1.03 && peak < 1.09, "{peak}");
        assert_eq!(look(chip(0.0)).scale, (1.0, 1.0));
        // A full-width name never grows past its column.
        let wide = Chip { name: "Scroll Lock", show: 0.33, ..chip(0.0) };
        assert!(look(wide).scale.0 * chip_width("Scroll Lock") <= CHIP_W + 1e-3);
        // Leaving, it shrinks toward the block and fades, without a burst.
        let going = look(Chip { show: 0.5, leaving: true, flash: 0.8, ..chip(0.0) });
        assert!(going.scale.1 < 1.0 && going.scale.1 > CHIP_TO && going.alpha < 0.5 && going.burst == 0.0);
        // A press bursts, and pressed again while in it swells a little.
        let pressed = look(Chip { flash: 0.6, ..chip(0.0) });
        assert!(pressed.burst > 0.3 && pressed.scale.1 > 1.0);
        // Every name fits the column, and short ones get a smaller chip.
        assert!(chip_width("F1") < chip_width("Backspace") && chip_width("Scroll Lock") <= CHIP_W);
    }

    #[test]
    fn the_chips_part_drawn_alone_matches_the_whole_picture() {
        let Some(mut r) = Renderer::new() else { return };
        let keys = [k("KeyW", 1.0, 0.0, 1.0), k("KeyA", 0.0, 1.0, 1.0)];
        let labels = ["W".to_string(), "A".to_string()];
        let theme = Theme::dark([0.3, 0.5, 1.0]);
        let stamp = Some(Stamp { clock: "2026-12-14 21:07:33.4 UTC+1".into(), note: None });
        let chips = vec![
            Chip { name: "M4", level: 1.0, show: 1.0, slot: 0.0, flash: 0.7, leaving: false },
            Chip { name: "Backspace", level: 0.3, show: 0.4, slot: 1.0, flash: 0.0, leaving: true },
            Chip { name: "F2", level: 0.0, show: 0.05, slot: 1.6, flash: 0.9, leaving: false },
        ];
        for (left, from_top) in [(false, false), (true, true), (true, false), (false, true)] {
            let l = Layout::with_stamp(&keys, true, true, true).with_side(left, from_top);
            for scale in [1.0, 1.333, 2.0] {
                let lit = Lit { keys: vec![1.0, 0.0], stamp: stamp.clone(), chips: chips.clone(), ..Default::default() };
                let full = r.render(&l, &labels, &lit, &theme, scale).unwrap();
                let (side, at) = r.render_part(&l, &lit, &theme, scale, Part::Side).unwrap();
                assert_eq!((side.width, side.height), (at.x1 - at.x0, full.height));
                assert!(side.data == cut(&full, at), "chips at {scale}, {left} {from_top}");
                assert!(side.data.chunks_exact(4).any(|px| px[3] > 200), "a chip shows");
                let (bar, at) = r.render_part(&l, &lit, &theme, scale, Part::Stamp).unwrap();
                assert!(bar.data == cut(&full, at), "bar at {scale}, {left} {from_top}");
                // The two parts never overlap.
                let s = l.region(Part::Side, scale).unwrap();
                assert!(at.x1 <= s.x0 || at.x0 >= s.x1);
                // With no chips, their part is clear.
                let none = Lit { chips: Vec::new(), ..lit };
                let (side, _) = r.render_part(&l, &none, &theme, scale, Part::Side).unwrap();
                assert!(side.data.iter().all(|b| *b == 0));
            }
        }
    }
}
