//! Shape and hit testing of the glass card: a frosted card that unfolds on hover.
//!
//! Like the island, the window on screen keeps the open size the whole time and the card grows
//! inside it, so the window never resizes. The closed card shows the cover, title, artist, the
//! equalizer and a slim progress line. Hovering unfolds it, away from the screen edge it sits
//! against: the cover grows, the text glides along with it, and below it, on the same single pane of
//! glass, the seekable progress bar with its times and the previous, play/pause and next buttons
//! fade in. The motion
//! is the shared soft ease with no overshoot (`island::Motion` with its ease feel).
//!
//! Placement comes from the island's [`island::Frame`] (on screen or not, progress bar, which way
//! to grow); only the geometry here is the card's own.

use super::card::{c, clock, fraction, rr, v, BarSpot, Line, Opts, Painter, LINES};
use super::island::{self, lerp, smoothstep, Action, Part, Pose, Rect, ACTIONS};
use super::media::{Art, Song};
use windows::core::{Interface, Result};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F,D2D1_GRADIENT_STOP, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1Geometry, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ELLIPSE, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
};

/// The closed card and the open one, without the clear room around it.
pub const CLOSED: (f32, f32) = (352.0, 88.0);
pub const WIDE: f32 = 376.0;
/// Clear room on every side (Card: Kyrie: no shadow is drawn there any more; kept so the card keeps its place on screen).
pub const PAD: f32 = 14.0;
/// Corner radius, closed and open.
const RADIUS: (f32, f32) = (22.0, 26.0);
/// The cover's inset from the card's top left corner and its side, closed and open. Open, the
/// inset is the card's one padding, kept on every side.
const COVER: ((f32, f32), (f32, f32)) = ((12.0, 64.0), (16.0, 72.0));
/// Room between the cover and the text, closed and open.
const TEXT_GAP: (f32, f32) = (14.0, 16.0);
/// The title's and artist's widths. They keep them as the card opens, so a sliding line is not
/// laid out again while it glides along with the cover.
pub const TITLE_W: f32 = 200.0;
pub const ARTIST_W: f32 = 246.0;
/// The equalizer's distance from the card's right edge, closed and open, and its width (five
/// bars). Open, it keeps clear of the larger corner.
pub const EQ_RIGHT: (f32, f32) = (18.0, 22.0);
pub const EQ_W: f32 = 31.5;
/// The lower part of the open card that holds the progress bar and the buttons. It is not drawn
/// as a pane of its own (the card is one surface); it is where the backdrop behind them is
/// measured, and what they are kept inside.
const SHELF_INSET: f32 = 8.0;
const SHELF_TOP: f32 = 96.0;
/// The open progress bar's middle, from the card's top, and its ends' inset from the card's sides
/// (the card's padding). The times sit under the bar's two ends.
const PROGRESS_Y: f32 = 110.0;
const ROW_INSET: f32 = 20.0;
const TIME_BELOW: f32 = 14.0;
const TIME_SIZE: f32 = 12.0;
/// The buttons' middle from the card's top, with and without the progress bar, how far apart they
/// are, and how near a press must land.
const BUTTONS_Y: (f32, f32) = (156.0, 122.0);
const BUTTON_GAP: f32 = 72.0;
const BUTTON_REACH: f32 = 20.0;
/// The button icons, a little smaller than the island's.
pub const ICON: f32 = 0.92;
/// How strongly a button the player has turned off shows: clearly fainter, still easy to see.
const OFF: f32 = 0.45;
const SEEK_REACH: f32 = 9.0;
const SEEK_SPILL: f32 = 6.0;
/// How far the lower parts travel with the unfolding card as they fade in.
const SETTLE: f32 = 5.0;

/// The glass card's geometry for one placement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame(pub island::Frame);

impl Frame {
    pub fn new(f: island::Frame) -> Self {
        Self(f)
    }

    /// The open card's size, without the shadow room.
    pub fn open_size(&self) -> (f32, f32) {
        (WIDE, if self.0.progress { 188.0 } else { 152.0 })
    }

    /// The window: the card at its largest plus the room for its shadow. Off screen (clips and
    /// the settings preview) the card never opens, so that is the closed card.
    pub fn canvas(&self) -> (f32, f32) {
        let (w, h) = if self.0.screen { self.open_size() } else { CLOSED };
        (w + 2.0 * PAD, h + 2.0 * PAD)
    }

    /// How far the card has opened, for its corners. Off screen it is always closed.
    fn morph(&self, pose: Pose) -> f32 {
        if self.0.screen {
            pose.tall.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// How far the cover and text have travelled. Off screen they stay put.
    fn travel(&self, pose: Pose) -> f32 {
        if self.0.screen {
            pose.cover.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The card in a given pose. It grows away from the edge it sits against: down from the top,
    /// up from the bottom, and sideways from where it is aligned.
    pub fn shape(&self, pose: Pose) -> Rect {
        let f = self.0;
        let (cw, ch) = self.canvas();
        if !f.screen {
            return Rect { l: PAD, t: PAD, r: cw - PAD, b: ch - PAD };
        }
        let (ow, oh) = self.open_size();
        let w = lerp(CLOSED.0, ow, pose.wide.clamp(0.0, 1.0));
        let h = lerp(CLOSED.1, oh, pose.tall.clamp(0.0, 1.0));
        let l = PAD + (ow - w) * f.align.clamp(0.0, 1.0);
        let t = if f.up { PAD + oh - h } else { PAD };
        Rect { l, t, r: l + w, b: t + h }
    }

    /// The closed card, which keeps its spot while the card opens.
    #[cfg(test)]
    pub fn closed(&self) -> Rect {
        self.shape(Pose::CLOSED)
    }

    /// The corner radius in a given pose.
    pub fn radius(&self, pose: Pose) -> f32 {
        lerp(RADIUS.0, RADIUS.1, self.morph(pose))
    }

    /// The cover's left, top, side and corner radius: one object growing from its closed size
    /// into its open one.
    pub fn cover(&self, pose: Pose) -> (f32, f32, f32, f32) {
        let s = self.shape(pose);
        let k = self.travel(pose);
        let ((i0, s0), (i1, s1)) = COVER;
        let inset = lerp(i0, i1, k);
        (s.l + inset, s.t + inset, lerp(s0, s1, k), lerp(14.0, 16.0, k))
    }

    /// The text's left edge and the middle of the title-and-artist block. The text glides with
    /// the cover; closed, it sits a little higher to leave room for the slim progress line.
    pub fn text_at(&self, pose: Pose, art: bool) -> (f32, f32) {
        let s = self.shape(pose);
        let k = self.travel(pose);
        let (l, t, side, _) = self.cover(pose);
        let x = if art { l + side + lerp(TEXT_GAP.0, TEXT_GAP.1, k) } else { s.l + lerp(18.0, 20.0, k) };
        let raise = if self.0.progress { 6.0 * (1.0 - k) } else { 0.0 };
        (x, t + side / 2.0 - raise)
    }

    /// The closed card's slim progress line: its left and right ends and its middle.
    pub fn slim_bar(&self, pose: Pose, art: bool) -> (f32, f32, f32) {
        let s = self.shape(pose);
        let (x, mid) = self.text_at(pose, art);
        (x, s.r - EQ_RIGHT.0, mid + 28.0)
    }

    /// The equalizer's left edge and middle: beside the title.
    pub fn eq_at(&self, pose: Pose, art: bool) -> (f32, f32) {
        let s = self.shape(pose);
        let right = lerp(EQ_RIGHT.0, EQ_RIGHT.1, self.travel(pose));
        (s.r - right - EQ_W, self.text_at(pose, art).1 - 10.0)
    }

    /// How much the closed card's own part (the slim progress line) still shows: gone by the
    /// time the card is half open.
    pub fn closed_row(&self, pose: Pose) -> f32 {
        1.0 - smoothstep(self.morph(pose) / 0.5)
    }

    /// How far a part of the shelf has faded in. Off screen there is no shelf.
    pub fn part(&self, pose: Pose, part: Part) -> f32 {
        if !self.0.screen || pose.reveal <= 0.0 {
            return 0.0;
        }
        pose.part(part)
    }

    /// How strongly the lower part shows: it arrives with the first of its parts.
    pub fn shelf_alpha(&self, pose: Pose) -> f32 {
        self.part(pose, if self.0.progress { Part::Progress } else { Part::Buttons })
    }

    /// The lower part in a given pose, kept inside the card while it grows.
    pub fn shelf(&self, pose: Pose) -> Rect {
        let s = self.shape(pose);
        Rect { l: s.l + SHELF_INSET, t: s.t + SHELF_TOP, r: s.r - SHELF_INSET, b: (s.b - SHELF_INSET).max(s.t + SHELF_TOP) }
    }

    /// How far a lower part sits from its final spot while it fades in: toward the cover,
    /// so it travels with the unfolding card and settles as the card lands.
    pub fn lift(&self, pose: Pose, p: Part) -> f32 {
        (1.0 - self.part(pose, p)) * SETTLE * if self.0.up { 1.0 } else { -1.0 }
    }

    /// A button's centre in a given pose, before its lift.
    pub fn button(&self, pose: Pose, action: Action) -> (f32, f32) {
        let s = self.shape(pose);
        let mid = (s.l + s.r) / 2.0;
        let x = match action {
            Action::Previous => mid - BUTTON_GAP,
            Action::Toggle => mid,
            Action::Next => mid + BUTTON_GAP,
        };
        (x, s.t + if self.0.progress { BUTTONS_Y.0 } else { BUTTONS_Y.1 })
    }

    /// The progress bar's left and right ends and its middle, before its lift: across the card,
    /// inside its padding.
    pub fn bar(&self, pose: Pose) -> (f32, f32, f32) {
        let s = self.shape(pose);
        (s.l + ROW_INSET, s.r - ROW_INSET, s.t + PROGRESS_Y)
    }

    /// Where the times sit: under the bar's left and right ends, and their middle, before the lift.
    pub fn times(&self, pose: Pose) -> (f32, f32, f32) {
        let (l, r, y) = self.bar(pose);
        (l, r, y + TIME_BELOW)
    }

    /// How far along the open bar a point is, from 0 at its left end to 1 at its right. While
    /// dragging this follows the pointer anywhere, even off the card.
    pub fn along(&self, x: f32) -> f32 {
        let (l, r, _) = self.bar(Pose::OPEN);
        ((x - l) / (r - l)).clamp(0.0, 1.0)
    }

    /// Where on the progress bar a point lands, measured against where the bar is drawn in this
    /// pose, once it is visible enough to aim at.
    pub fn seek_at(&self, x: f32, y: f32, pose: Pose) -> Option<f32> {
        if !self.0.screen || !self.0.progress || self.part(pose, Part::Progress) < 0.3 || !self.shape(pose).contains(x, y) {
            return None;
        }
        let (l, r, mid) = self.bar(pose);
        let mid = mid + self.lift(pose, Part::Progress);
        if (y - mid).abs() > SEEK_REACH || x < l - SEEK_SPILL || x > r + SEEK_SPILL {
            return None;
        }
        Some(((x - l) / (r - l)).clamp(0.0, 1.0))
    }

    /// The button under a point, measured against where the buttons are drawn in this pose, once
    /// they are visible enough to aim at.
    pub fn hit(&self, x: f32, y: f32, pose: Pose) -> Option<Action> {
        if !self.0.screen || self.part(pose, Part::Buttons) < 0.3 || !self.shape(pose).contains(x, y) {
            return None;
        }
        let lift = self.lift(pose, Part::Buttons);
        ACTIONS.into_iter().find(|a| {
            let (cx, cy) = self.button(pose, *a);
            (x - cx).hypot(y - cy - lift) <= BUTTON_REACH
        })
    }
}

/// The pose the card is drawn in: off screen it is always closed.
fn pose_of(o: &Opts) -> Pose {
    if o.frame.screen {
        o.pose
    } else {
        Pose::CLOSED
    }
}

fn artist_of(song: &Song) -> String {
    if song.artist.trim().is_empty() {
        song.app.clone()
    } else {
        song.artist.clone()
    }
}

/// The card's two lines, title then artist; they slide on their own when too long. The other
/// slots are unused. Both lines stay in view as the card opens and travel with the cover,
/// keeping their widths so a sliding line is never laid out again.
pub(super) fn lines(song: &Song, o: &Opts) -> [Option<Line>; LINES] {
    let g = Frame::new(o.frame);
    let (x, mid) = g.text_at(pose_of(o), o.art);
    [
        Some(Line {
            text: song.title.clone(),
            size: 16.0,
            weight: 650,
            rect: D2D_RECT_F { left: x, top: mid - 22.0, right: x + TITLE_W, bottom: mid },
            lift: 0.0,
            alpha: 1.0,
        }),
        Some(Line {
            text: artist_of(song),
            size: 13.0,
            weight: 500,
            rect: D2D_RECT_F { left: x, top: mid + 2.0, right: x + ARTIST_W, bottom: mid + 20.0 },
            lift: 0.0,
            alpha: ARTIST_ALPHA,
        }),
        None,
        None,
    ]
}

/// How strongly the artist shows against the title: a touch dimmer, still clear on the glass.
const ARTIST_ALPHA: f32 = 0.86;
/// How strongly the times under the progress bar show, and how far they brighten while dragging.
const TIME_ALPHA: f32 = 0.78;

/// The default see-through setting (the Settings slider's 70%).
pub const CLEAR: f32 = 0.7;
/// The opacity of the body's tint at the slider's ends: densest at 0, clearest at 1. Card: Kyrie:
/// kept light so the glass reads as glass even at 0 (the user asked for more see-through); over a
/// bright backdrop the readability layer below deepens it only as far as the text needs.
const BODY: (f32, f32) = (0.6, 0.04);
/// The body's tint, as a share of the cover's colour, at its top left and bottom right: a soft
/// pane of the cover's own colour, never grey.
const BODY_TINT: (f32, f32) = (0.24, 0.12);
/// A faint wash of light at the top of the glass, gone by the middle, so it reads as glass.
const FROST: f32 = 0.04;
/// How strongly the cover's colour glows onto the glass around it.
const SPILL: f32 = 0.07;
/// The text and icons carry no outline or shadow of their own: plain white on the glass. What
/// keeps them readable is the glass itself, which deepens smoothly, in a deep shade of the
/// cover's colour, as far as the backdrop measured behind it needs for 4.5:1 text and 3:1 icons,
/// and not at all over a dark one.
/// Headroom over the contrast asked for, for the body's gradient and the cover's glow.
const MARGIN: f32 = 1.16;
/// How far a sliding line may glide past its box's left edge into the room before it, in points,
/// fading out there, so its first letter is never cut off as the glide starts.
pub const SLIDE_LEAD: f32 = 8.0;

/// Relative luminance (WCAG) of a grey with this sRGB value, both 0 to 1.
fn lum(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// The sRGB value of a grey with this relative luminance.
fn grey(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
}

/// The cover's colour made clean: a little more saturated and at full brightness, so the glass
/// takes its hue instead of a muddy grey. A grey cover gives a neutral, graphite glass.
fn vivid(t: [f32; 3]) -> [f32; 3] {
    let m = (t[0] + t[1] + t[2]) / 3.0;
    let c = t.map(|v| (m + (v - m) * 1.4).clamp(0.0, 1.0));
    let top = c[0].max(c[1]).max(c[2]);
    if top < 0.02 { [1.0; 3] } else { c.map(|v| v / top) }
}

/// The cover's clean colour, toned down when it is a very bright hue (green, yellow), so every
/// colour gives the glass about the same depth.
fn hue(t: [f32; 3]) -> [f32; 3] {
    let c = vivid(t);
    let even = (0.25 / lum3(c).max(1e-3)).powf(1.0 / 2.2).min(1.0);
    c.map(|v| v * even)
}

/// The body's tint at a share `k` of the cover's colour.
fn shade(t: [f32; 3], k: f32) -> [f32; 3] {
    hue(t).map(|v| v * k + 0.02)
}

/// The deep shade the glass darkens with over a bright backdrop: the cover's colour, very dark.
fn ink(t: [f32; 3]) -> [f32; 3] {
    shade(t, 0.12)
}

/// The glass's own light and coverage where the text sits, before it deepens for the backdrop:
/// premultiplied colour and alpha, with the frost and the cover's glow at full strength so the
/// estimate errs bright. In the lower part, under the bar and buttons, the frost is gone and the
/// cover's glow has faded to under three quarters (the radial glow, 50 to 80 points down).
fn pane(o: &Opts, lower: bool) -> ([f32; 3], f32) {
    let t = o.tint;
    let over = |(c, a): ([f32; 3], f32), v: [f32; 3], k: f32| ([0, 1, 2].map(|i| v[i] * k + c[i] * (1.0 - k)), k + a * (1.0 - k));
    let a = body_alpha(o.glass);
    let mut p = (shade(t, BODY_TINT.0).map(|v| v * a), a);
    if !lower {
        p = over(p, light(t), FROST);
    }
    p = over(p, hue(t), SPILL * if lower { 0.75 } else { 1.0 });
    p
}

/// Relative luminance of an sRGB colour.
fn lum3(c: [f32; 3]) -> f32 {
    0.2126 * lum(c[0]) + 0.7152 * lum(c[1]) + 0.0722 * lum(c[2])
}

/// How deep a layer of `ink` over the glass at a spot of `pane`, over a backdrop of luminance
/// `back`, must be for light marks at `alpha` to keep `target` contrast: 0 when they already do.
fn need(pane: ([f32; 3], f32), ink: [f32; 3], back: f32, alpha: f32, target: f32) -> f32 {
    let b = grey(back);
    let behind = pane.0.map(|c| c + (1.0 - pane.1) * b);
    let ratio = |s: f32| {
        let under: [f32; 3] = [0, 1, 2].map(|i| s * ink[i] + (1.0 - s) * behind[i]);
        (lum3(under.map(|c| alpha + (1.0 - alpha) * c)) + 0.05) / (lum3(under) + 0.05)
    };
    if ratio(0.0) >= target * MARGIN {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if ratio(mid) >= target * MARGIN { hi = mid } else { lo = mid }
    }
    hi
}

/// How deep the body darkens, from 0 to 1, behind the title and artist and behind the lower part
/// (the times at 4.5:1 and the buttons at 3:1, as the lower part fades in). Over a dark backdrop
/// both stay 0 and the glass is as clear as the slider sets it; over a bright one the glass
/// deepens just enough, in the cover's colour, so the backdrop still shows through, only darker.
/// The two meet in a smooth fade between the text and the bar, never an edge.
pub fn dims(o: &Opts) -> [f32; 2] {
    let (p, q) = (pane(o, false), pane(o, true));
    let k = ink(o.tint);
    let [top, low] = o.backdrop;
    let text = need(p, k, top, 1.0, 4.5).max(need(p, k, top, ARTIST_ALPHA, 4.5));
    let shown = Frame::new(o.frame).shelf_alpha(pose_of(o));
    let lower = if shown > 0.0 { need(q, k, low, TIME_ALPHA, 4.5).max(need(q, k, low, 1.0, 3.0)) * shown } else { 0.0 };
    [text, text.max(lower)]
}

/// The deepest the body darkens anywhere.
pub fn dim(o: &Opts) -> f32 {
    dims(o)[1]
}

/// Where the fade between the two depths starts and ends, from the card's top: below the open
/// text and above the bar.
const FADE: (f32, f32) = (72.0, 100.0);

/// Where the card's text and its lower part sit in its window, in points, open or closed, for
/// measuring what is behind them.
pub fn regions(o: &Opts) -> [D2D_RECT_F; 2] {
    let g = Frame::new(o.frame);
    let mut text = D2D_RECT_F { left: f32::MAX, top: f32::MAX, right: f32::MIN, bottom: f32::MIN };
    for pose in [Pose::CLOSED, Pose::OPEN] {
        let s = g.shape(pose);
        let (x, mid) = g.text_at(pose, o.art);
        text.left = text.left.min(x - SLIDE_LEAD);
        text.top = text.top.min(mid - 26.0);
        text.right = text.right.max(s.r - 8.0);
        text.bottom = text.bottom.max((mid + 30.0).min(s.b));
    }
    let sh = g.shelf(Pose::OPEN);
    [text, D2D_RECT_F { left: sh.l, top: sh.t, right: sh.r, bottom: sh.b }]
}

/// The opacity of the body's tint for a see-through setting.
pub fn body_alpha(glass: f32) -> f32 {
    lerp(BODY.0, BODY.1, glass.clamp(0.0, 1.0))
}

/// The cover's colour lifted toward white, for the equalizer, the slim progress line and the
/// glass's light, so it reads on the tinted glass.
fn light(t: [f32; 3]) -> [f32; 3] {
    vivid(t).map(|v| v * 0.45 + 0.55)
}

/// The card's equalizer: five rounded bars beside the title, in the card's light tint.
pub(super) fn bar_spots(o: &Opts) -> Vec<BarSpot> {
    let g = Frame::new(o.frame);
    let pose = pose_of(o);
    let (x, cy) = g.eq_at(pose, o.art);
    let s = g.shape(pose);
    vec![BarSpot { x, cy, height: 22.0, count: 5, width: 3.5, tint: light(o.tint), alpha: 1.0, clip: Some((s.l, s.t, s.r, s.b)) }]
}

/// A linear gradient brush between two colours.
unsafe fn ramp(p: &Painter, from: (f32, f32), to: (f32, f32), a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> Result<ID2D1Brush> {
    let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: a }, D2D1_GRADIENT_STOP { position: 1.0, color: b }];
    let coll = p.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    p.rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v(from.0, from.1), endPoint: v(to.0, to.1) }, None, &coll)?.cast()
}

/// Draws the glass card, with no drop shadow: one frosted pane in the cover's colour, the cover, text, the
/// slim progress line while closed, and the progress bar, times and buttons while open.
pub(super) unsafe fn paint(p: &Painter, song: &Song, art: Option<&Art>, o: &Opts) -> Result<()> {
    let g = Frame::new(o.frame);
    let pose = pose_of(o);
    let t = o.tint;
    let s = g.shape(pose);
    let radius = g.radius(pose);
    let body = rr(s.l, s.t, s.r, s.b, radius);
    let rt = p.rt;

    // Card: Kyrie. No drop shadow around the card (the user asked for none): the room around it
    // stays clear, so the card keeps its place in the window.

    // The body: one see-through pane in the cover's colour, a touch deeper toward the bottom
    // right. Whatever is behind it (the desktop, the game) shows through; how much is the
    // user's setting.
    let a = body_alpha(o.glass);
    let (hi, lo) = (shade(t, BODY_TINT.0), shade(t, BODY_TINT.1));
    rt.FillRoundedRectangle(&body, &ramp(p, (s.l, s.t), (s.r, s.b), c(hi[0], hi[1], hi[2], a), c(lo[0], lo[1], lo[2], a))?);

    // Light from the cover glowing onto the glass around it.
    let (cl, ct, side, cr) = g.cover(pose);
    let (gx, gy) = (cl + side / 2.0, ct + side / 2.0);
    let vv = hue(t);
    let glow = [
        D2D1_GRADIENT_STOP { position: 0.0, color: c(vv[0], vv[1], vv[2], SPILL) },
        D2D1_GRADIENT_STOP { position: 1.0, color: c(vv[0], vv[1], vv[2], 0.0) },
    ];
    let coll = rt.CreateGradientStopCollection(&glow, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    let reach = (s.b - s.t).max(88.0) * 1.5;
    let spill: ID2D1Brush = rt
        .CreateRadialGradientBrush(
            &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: v(gx, gy), gradientOriginOffset: v(0.0, 0.0), radiusX: reach, radiusY: reach * 0.8 },
            None,
            &coll,
        )?
        .cast()?;
    rt.FillRoundedRectangle(&body, &spill);

    // Frost: a faint wash of light at the top, gone by the middle.
    let lt = light(t);
    let mid = s.t + 72.0;
    rt.FillRoundedRectangle(&body, &ramp(p, (s.l, s.t), (s.l, mid), c(lt[0], lt[1], lt[2], FROST), c(lt[0], lt[1], lt[2], 0.0))?);

    // The glass deepens over a bright backdrop, as far as the text needs, in a deep shade of the
    // cover's colour, never with an outline.
    let [top, low] = dims(o);
    if low > 0.0 {
        let k = ink(t);
        let brush = if low - top < 0.005 {
            p.brush(c(k[0], k[1], k[2], low))?
        } else {
            ramp(p, (s.l, s.t + FADE.0), (s.l, s.t + FADE.1), c(k[0], k[1], k[2], top), c(k[0], k[1], k[2], low))?
        };
        rt.FillRoundedRectangle(&body, &brush);
    }

    // Edges: a faint dark hairline outside so the card holds its shape on bright scenes, and a calm
    // lit rim inside, brightest along the top.
    rt.DrawRoundedRectangle(&rr(s.l - 0.5, s.t - 0.5, s.r + 0.5, s.b + 0.5, radius + 0.5), &p.brush(c(0.0, 0.0, 0.0, 0.2))?, 1.0, None);
    let edge = ramp(p, (s.l, s.t), (s.l, s.t + 44.0), c(1.0, 1.0, 1.0, 0.32), c(1.0, 1.0, 1.0, 0.08))?;
    rt.DrawRoundedRectangle(&rr(s.l + 0.5, s.t + 0.5, s.r - 0.5, s.b - 0.5, radius - 0.5), &edge, 1.0, None);

    // Everything else stays inside the card while it grows.
    let mask: ID2D1Geometry = p.factory.CreateRoundedRectangleGeometry(&body)?.cast()?;
    let drawn = p.faded_in(1.0, body.rect, Some(mask), |me| inside(me, &g, pose, song, art, o, (cl, ct, side, cr)));
    rt.SetTransform(&windows_numerics::Matrix3x2::identity());
    drawn
}

/// The card's contents: cover, text, the slim progress line, and the open card's progress bar,
/// times and buttons, all on the one pane.
unsafe fn inside(p: &Painter, g: &Frame, pose: Pose, song: &Song, art: Option<&Art>, o: &Opts, (cl, ct, side, cr): (f32, f32, f32, f32)) -> Result<()> {
    use windows_numerics::Matrix3x2 as M;
    let t = o.tint;
    let slim = g.closed_row(pose);
    if o.art {
        // The cover, flat on the glass: no drop shadow.
        p.art(art, D2D_RECT_F { left: cl, top: ct, right: cl + side, bottom: ct + side }, cr, t)?;
    }
    // The title and artist, plain on the glass. Sliding lines are laid in later.
    for (i, line) in lines(song, o).iter().enumerate() {
        if let (Some(line), false) = (line, p.sliding[i]) {
            p.text(&line.text, line.size, line.weight, line.rect, c(0.97, 0.97, 0.98, line.alpha))?;
        }
    }
    // The slim progress line of the closed card, gone by the time it is half open.
    if o.progress && slim > 0.0 {
        let (l, r, y) = g.slim_bar(pose, o.art);
        let tl = light(t);
        p.rt.FillRoundedRectangle(&rr(l, y - 2.0, r, y + 2.0, 2.0), &p.brush(c(1.0, 1.0, 1.0, 0.26 * slim))?);
        let end = l + (r - l) * fraction(song).clamp(0.0, 1.0);
        if end > l + 1.0 {
            p.rt.FillRoundedRectangle(&rr(l, y - 2.0, end, y + 2.0, 2.0), &p.brush(c(tl[0], tl[1], tl[2], slim))?);
        }
    }
    if g.shelf_alpha(pose) <= 0.0 {
        return Ok(());
    }
    if o.progress {
        let shown = g.part(pose, Part::Progress);
        if shown > 0.0 {
            p.rt.SetTransform(&M::translation(0.0, g.lift(pose, Part::Progress)));
            progress(p, g, pose, song, o, shown)?;
            p.rt.SetTransform(&M::identity());
        }
    }
    let shown = g.part(pose, Part::Buttons);
    if shown > 0.0 {
        buttons(p, g, pose, song, o, shown)?;
        p.rt.SetTransform(&M::identity());
    }
    Ok(())
}

/// The open card's progress bar: a clear rounded bar across the card with a small knob at the
/// spot played, and the times under its two ends. Under the pointer the bar thickens and the knob
/// grows; held, the knob grows a little more inside a soft ring and the times brighten. When the
/// player does not allow moving within the song the bar is dimmed and has no knob. Drawn with the
/// current transform.
unsafe fn progress(p: &Painter, g: &Frame, pose: Pose, song: &Song, o: &Opts, shown: f32) -> Result<()> {
    let (l, r, y) = g.bar(pose);
    let (lit, held) = if song.can_seek { (o.bar.lit.clamp(0.0, 1.0), o.bar.held.clamp(0.0, 1.0)) } else { (0.0, 0.0) };
    let half = 2.5 + 1.0 * lit.max(held);
    let (track, fill) = if song.can_seek { (0.24 + 0.06 * lit, 0.92 + 0.08 * lit.max(held)) } else { (0.14, 0.4) };
    p.rt.FillRoundedRectangle(&rr(l, y - half, r, y + half, half), &p.brush(c(1.0, 1.0, 1.0, track * shown))?);
    let end = l + (r - l) * fraction(song).clamp(0.0, 1.0);
    if end > l + 0.5 {
        p.rt.FillRoundedRectangle(&rr(l, y - half, end.max(l + 2.0 * half), y + half, half), &p.brush(c(1.0, 1.0, 1.0, fill * shown))?);
    }
    if song.can_seek {
        let knob = 5.0 + 1.5 * lit.max(held) + 1.0 * held;
        if held > 0.01 {
            let ring = knob + 5.0 * held;
            p.rt.FillEllipse(&D2D1_ELLIPSE { point: v(end, y), radiusX: ring, radiusY: ring }, &p.brush(c(1.0, 1.0, 1.0, 0.16 * held * shown))?);
        }
        p.rt.FillEllipse(&D2D1_ELLIPSE { point: v(end, y), radiusX: knob, radiusY: knob }, &p.brush(c(1.0, 1.0, 1.0, shown))?);
    }
    let (tl, tr, ty) = g.times(pose);
    let ink = c(0.97, 0.97, 0.98, (TIME_ALPHA + (1.0 - TIME_ALPHA) * held) * shown);
    let row = |left: f32, right: f32| D2D_RECT_F { left, top: ty - 8.0, right, bottom: ty + 8.0 };
    p.text(&clock(song.position), TIME_SIZE, 600, row(tl, tl + 60.0), ink)?;
    let left_over = format!("-{}", clock((song.duration - song.position).max(0.0)));
    p.text_at(&left_over, TIME_SIZE, 600, row(tr - 60.0, tr), ink, true)
}

/// Previous, play/pause and next, evenly spaced across the card's middle. Each lights up on hover
/// and swells a touch, dips while pressed, and shows clearly fainter when the player has turned it
/// off. Leaves a transform set; the caller resets it.
unsafe fn buttons(p: &Painter, g: &Frame, pose: Pose, song: &Song, o: &Opts, shown: f32) -> Result<()> {
    use windows_numerics::Matrix3x2 as M;
    let lift = g.lift(pose, Part::Buttons);
    for (i, action) in ACTIONS.into_iter().enumerate() {
        let (bx, by) = g.button(pose, action);
        let glow = o.glow[i].clamp(0.0, 1.0);
        p.rt.SetTransform(&M::translation(0.0, lift));
        if glow > 0.002 {
            let r = 24.0 * ICON;
            p.rt.FillEllipse(&D2D1_ELLIPSE { point: v(bx, by), radiusX: r, radiusY: r }, &p.brush(c(1.0, 1.0, 1.0, glow * shown))?);
        }
        let s = o.size[i].clamp(0.5, 1.5) * ICON;
        p.rt.SetTransform(&(M::translation(-bx, -by) * M::scale(s, s) * M::translation(bx, by + lift)));
        let shade = if song.can(action) { 1.0 } else { OFF };
        p.control(action, song.playing, (bx, by), shown * shade)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nowplaying::card::{self, bars, sample, Bar, Pixels, Renderer, Style};
    use crate::nowplaying::marquee;

    fn on_screen(progress: bool) -> island::Frame {
        island::Frame { screen: true, progress, align: 0.5, up: false }
    }

    fn opts(pose: Pose, progress: bool) -> Opts {
        Opts { pose, frame: on_screen(progress), ..Opts::new(Style::Card, true, progress, [0.3, 0.8, 0.5]) }
    }

    fn draw(song: &Song, o: &Opts, scale: f32) -> Pixels {
        Renderer::new().unwrap().render("k", song, None, o, scale, bars(0.0, false)).unwrap()
    }

    fn at(p: &Pixels, scale: f32, x: f32, y: f32, channel: usize) -> u8 {
        p.data[(((y * scale) as usize) * p.width as usize + (x * scale) as usize) * 4 + channel]
    }

    #[test]
    fn the_closed_card_is_see_through_glass_with_no_drop_shadow_and_clear_corners() {
        for scale in [1.0f32, 2.0] {
            let p = card::render(&sample(), None, &Opts::new(Style::Card, true, true, [0.3, 0.8, 0.5]), scale, 0.4).unwrap();
            let (w, h) = Style::Card.size();
            assert_eq!((w, h), (CLOSED.0 + 2.0 * PAD, CLOSED.1 + 2.0 * PAD));
            assert_eq!((p.width, p.height), ((w * scale).ceil() as u32, (h * scale).ceil() as u32));
            let alpha = |x: f32, y: f32| at(&p, scale, x, y, 3);
            assert_eq!(alpha(1.0, 1.0), 0, "the window's corner is clear");
            assert!(alpha(PAD + 2.0, PAD + 2.0) < 120, "the card's corner is round");
            let middle = alpha(w / 2.0, h / 2.0);
            assert!(middle > 60 && middle < 250, "the glass is there but not solid: {middle}");
            let below = alpha(w / 2.0, PAD + CLOSED.1 + 4.0);
            assert_eq!(below, 0, "no drop shadow underneath: {below}");
            assert_eq!(alpha(PAD - 4.0, h / 2.0), 0, "no drop shadow beside it");
            // The title reads bright on the glass.
            let (x, mid) = Frame::new(island::Frame::pill()).text_at(Pose::CLOSED, true);
            let lit = (0..120).map(|i| at(&p, scale, x + i as f32, mid - 12.0, 1)).max().unwrap();
            assert!(lit > 220, "the title reads: {lit}");
        }
    }

    #[test]
    fn opened_it_shows_all_three_buttons_and_dims_one_the_player_turned_off() {
        for progress in [true, false] {
            for scale in [1.0f32, 2.0] {
                let f = Frame::new(on_screen(progress));
                let o = opts(Pose::OPEN, progress);
                let lit = |song: &Song, a: Action| {
                    let p = draw(song, &o, scale);
                    let (bx, by) = f.button(Pose::OPEN, a);
                    let mut most = 0u8;
                    for y in ((by - 10.0) * scale) as usize..((by + 10.0) * scale) as usize {
                        for x in ((bx - 13.0) * scale) as usize..((bx + 13.0) * scale) as usize {
                            most = most.max(p.data[(y * p.width as usize + x) * 4 + 1]);
                        }
                    }
                    most
                };
                for a in ACTIONS {
                    assert!(lit(&sample(), a) > 230, "{a:?} at scale {scale}");
                }
                // Dimmed means clearly fainter than its neighbours, over the tinted glass.
                let no_back = Song { can_previous: false, ..sample() };
                let dim = lit(&no_back, Action::Previous);
                assert!(dim < 185 && lit(&no_back, Action::Toggle) > 230, "previous dimmed: {dim}");
                let no_next = Song { can_next: false, ..sample() };
                let dim = lit(&no_next, Action::Next);
                assert!(dim < 185 && lit(&no_next, Action::Previous) > 230, "next dimmed: {dim}");
            }
        }
    }

    #[test]
    fn the_window_never_resizes_while_the_card_opens() {
        for progress in [true, false] {
            let mut sizes = Vec::new();
            for m in [0.0, 0.3, 0.7, 1.0] {
                let p = draw(&sample(), &opts(Pose::even(m), progress), 1.5);
                sizes.push((p.width, p.height));
                assert_eq!(at(&p, 1.5, 1.0, 1.0, 3), 0, "the window's corner is clear");
            }
            assert!(sizes.windows(2).all(|s| s[0] == s[1]), "{sizes:?}");
        }
    }

    #[test]
    fn its_bar_has_a_knob_that_grows_under_the_pointer_and_dims_when_seeking_is_off() {
        let scale = 2.0;
        let f = Frame::new(on_screen(true));
        let (l, r, y) = f.bar(Pose::OPEN);
        let end = l + (r - l) * card::fraction(&sample());
        let mid = (l + end) / 2.0;
        let with = |song: &Song, bar: Bar| draw(song, &Opts { bar, ..opts(Pose::OPEN, true) }, scale);
        let idle = with(&sample(), Bar::default());
        let hover = with(&sample(), Bar { lit: 1.0, held: 0.0 });
        let off = with(&Song { can_seek: false, ..sample() }, Bar { lit: 1.0, held: 1.0 });
        let full = at(&idle, scale, mid, y, 1);
        let (knob, above) = (at(&idle, scale, end, y - 4.0, 1), at(&idle, scale, end, y - 7.0, 1));
        assert!(full > 200 && knob > 230 && above < 160, "idle: fill {full}, a small knob {knob}, glass above it {above}");
        let (thick, grown) = (at(&hover, scale, mid, y + 3.2, 1), at(&hover, scale, end, y - 6.0, 1));
        assert!(thick > 180 && grown > 230, "thicker with a larger knob: {thick}, {grown}");
        let dim = at(&off, scale, mid, y, 1);
        assert!(dim < full - 40 && at(&off, scale, end, y - 4.0, 1) < 160, "dimmed with no knob: {dim}");
    }

    #[test]
    fn long_titles_slide_closed_and_open_with_soft_edges() {
        let scale = 2.0;
        let song = Song { title: "Up All Night (feat. Nicki Minaj) - Extended Club Mix".into(), artist: "Violet Static and the Long Name Orchestra of the Night".into(), ..sample() };
        let t = marquee::HOLD + 2.0;
        for pose in [Pose::CLOSED, Pose::OPEN] {
            let o = |m: f32| Opts { marquee: [m; LINES], ..opts(pose, true) };
            let mut r = Renderer::new().unwrap();
            let rest = r.render("k", &song, None, &o(0.0), scale, bars(0.0, false)).unwrap();
            assert!(!r.scrolling(&song, &o(0.0), scale), "it rests first");
            assert!(r.scrolling(&song, &o(t), scale), "{pose:?} slides");
            assert_ne!(rest.data, r.render("k", &song, None, &o(t), scale, bars(0.0, false)).unwrap().data);
            let line = lines(&song, &o(0.0))[0].as_ref().map(|l| l.rect).unwrap();
            let edge = ((line.top + 4.0) as usize..(line.bottom - 4.0) as usize).map(|y| at(&rest, scale, line.right - 0.6, y as f32, 1)).max().unwrap();
            assert!(edge < 90, "{pose:?}: the right edge fades: {edge}");
        }
    }

    /// The clearest spot of the card's body: the lowest opacity inside the card, away from its rim.
    fn clearest(p: &Pixels, scale: f32, s: Rect) -> f32 {
        let mut least = 255u8;
        let mut y = s.t + 8.0;
        while y < s.b - 8.0 {
            let mut x = s.l + 8.0;
            while x < s.r - 8.0 {
                least = least.min(at(p, scale, x, y, 3));
                x += 1.0;
            }
            y += 1.0;
        }
        least as f32 / 255.0
    }

    #[test]
    fn the_body_is_clearly_see_through_and_the_setting_makes_it_clearer() {
        for pose in [Pose::CLOSED, Pose::OPEN] {
            let s = Frame::new(on_screen(true)).shape(pose);
            // Over a dark backdrop, where the glass does not deepen for the text.
            let clear = |glass: f32| clearest(&draw(&sample(), &Opts { glass, backdrop: [0.0; 2], ..opts(pose, true) }, 1.0), 1.0, s);
            let (solid, default, clearest) = (clear(0.0), clear(CLEAR), clear(1.0));
            eprintln!("HS_BODY {pose:?}: {solid:.2} {default:.2} {clearest:.2}");
            // Card: Kyrie. Glass, not a solid pill: even the densest setting lets most of a dark
            // backdrop through, and the default is a light veil.
            assert!((0.15..=0.32).contains(&default), "{pose:?}: the default body is a light veil: {default}");
            assert!(solid > default + 0.2 && default > clearest + 0.1, "{pose:?}: {solid} > {default} > {clearest}");
            assert!((0.5..=0.7).contains(&solid), "{pose:?}: the densest setting is still glass: {solid}");
            assert!(clearest <= 0.12, "{pose:?}: the clearest setting is nearly clear: {clearest}");
        }
    }

    /// How bright a pixel looks, from 0 to 1 (WCAG relative luminance).
    fn luminance(p: [f32; 3]) -> f32 {
        let lin = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(p[0]) + 0.7152 * lin(p[1]) + 0.0722 * lin(p[2])
    }

    /// The weakest contrast of light text or icons drawn at `alpha` against the backdrop right
    /// around their shapes (within 1.5 points), in a box of `seen`, a frame laid over a backdrop.
    /// The shapes are found in `dark`, the same frame over black: pixels at least `found` bright.
    /// Gives the ratio and how many pixels around the shapes were measured.
    fn around(dark: &Pixels, seen: &Pixels, scale: f32, (l, t, r, b): (f32, f32, f32, f32), alpha: f32, found: u8) -> (f32, usize) {
        let w = dark.width as i64;
        let h = dark.height as i64;
        let px = |p: &Pixels, x: i64, y: i64| -> [f32; 3] {
            let k = ((y * w + x) * 4) as usize;
            [p.data[k + 2], p.data[k + 1], p.data[k]].map(|c| c as f32 / 255.0)
        };
        let bright = |x: i64, y: i64| -> u8 {
            let k = ((y * w + x) * 4) as usize;
            dark.data[k].max(dark.data[k + 1]).max(dark.data[k + 2])
        };
        let reach = (1.5 * scale).ceil() as i64;
        let (x0, y0) = (((l * scale) as i64).max(reach), ((t * scale) as i64).max(reach));
        let (x1, y1) = (((r * scale) as i64).min(w - reach), ((b * scale) as i64).min(h - reach));
        let (mut worst, mut n) = (f32::MAX, 0);
        // Plain backdrop only: not a shape, not a shape's soft edge. Over a dense, lit pane the
        // backdrop itself is brighter, so the cut follows the box's typical (median) brightness.
        let mut levels: Vec<u8> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| bright(x, y)).collect();
        levels.sort_unstable();
        let lit = levels.get(levels.len() / 2).map_or(56, |&m| m.saturating_add(24).clamp(56, 140));
        for (pass, plain) in [56, lit].into_iter().enumerate() {
        if pass == 1 && (n > 40 || lit == 56) {
            break;
        }
        (worst, n) = (f32::MAX, 0);
        for y in y0..y1 {
            for x in x0..x1 {
                if bright(x, y) > plain {
                    continue;
                }
                let near = (-reach..=reach).any(|dy| (-reach..=reach).any(|dx| dx * dx + dy * dy <= reach * reach && bright(x + dx, y + dy) >= found));
                if !near {
                    continue;
                }
                let back = px(seen, x, y);
                let fore = back.map(|c| alpha + (1.0 - alpha) * c);
                let ratio = (luminance(fore) + 0.05) / (luminance(back) + 0.05);
                worst = worst.min(ratio);
                n += 1;
            }
        }
        }
        (worst, n)
    }

    #[test]
    fn text_and_icons_keep_their_contrast_over_any_backdrop_at_any_setting() {
        let scale = 2.0;
        let f = Frame::new(on_screen(true));
        let long = Song { title: "Up All Night (feat. Nicki Minaj) - Extended Club Mix".into(), artist: "Violet Static and the Long Name Orchestra of the Night".into(), ..sample() };
        let slide = marquee::HOLD + 2.0;
        let mut misses: Vec<String> = Vec::new();
        let mut lows = std::collections::BTreeMap::<&str, f32>::new();
        let mut check = |ok: bool, what: String| if !ok { misses.push(what) };
        let mut low = |name: &'static str, v: f32| { let e = lows.entry(name).or_insert(f32::MAX); *e = e.min(v); };
        for tint in [[0.55, 0.3, 0.62], [0.3, 0.8, 0.5], [0.95, 0.9, 0.3]] {
            for glass in [0.0, CLEAR, 1.0] {
                for pose in [Pose::CLOSED, Pose::OPEN] {
                    // The short sample drawn at rest, and a long one sliding (its letters laid in
                    // separately, with their own shadow); only the middle of a sliding line, away
                    // from its faded ends, is measured.
                    for (song, sliding) in [(sample(), false), (long.clone(), true)] {
                        for kind in SCENES {
                            // Drawn for the backdrop as the app measures it behind the card.
                            let base = Opts { tint, glass, marquee: [if sliding { slide } else { 0.0 }; LINES], ..opts(pose, true) };
                            let o = Opts { backdrop: measured(&base, kind, scale), ..base };
                            let mut r = Renderer::new().unwrap();
                            let p = r.render("k", &song, None, &o, scale, bars(0.0, false)).unwrap();
                            let dark = over_scene(&p, "black");
                            let ls = lines(&song, &o);
                            let boxes = |i: usize| {
                                let rc = ls[i].as_ref().unwrap().rect;
                                let cut = if sliding { ls[i].as_ref().unwrap().size * 2.2 } else { 0.0 };
                                (rc.left + cut, rc.top, rc.right - cut, rc.bottom)
                            };
                            let seen = over_scene(&p, kind);
                            let at = format!("{kind}, glass {glass}, tint {tint:?}, {pose:?}, sliding {sliding}");
                            let (title, n) = around(&dark, &seen, scale, boxes(0), 1.0, 150);
                            low("title", title);
                            check(n > 40 && title >= 4.5, format!("{at}: title {title:.2} over {n} pixels"));
                            let (artist, n) = around(&dark, &seen, scale, boxes(1), ARTIST_ALPHA, 115);
                            low("artist", artist);
                            check(n > 40 && artist >= 4.5, format!("{at}: artist {artist:.2} over {n} pixels"));
                            if pose == Pose::OPEN && !sliding {
                                let (l0, r0, y) = f.times(pose);
                                for label in [(l0 - 2.0, y - 9.0, l0 + 34.0, y + 9.0), (r0 - 40.0, y - 9.0, r0 + 2.0, y + 9.0)] {
                                    let (time, n) = around(&dark, &seen, scale, label, TIME_ALPHA, 110);
                                    low("time", time);
                                    check(n > 20 && time >= 4.5, format!("{at}: time {time:.2} over {n} pixels"));
                                }
                                for a in ACTIONS {
                                    let (bx, by) = f.button(pose, a);
                                    let (icon, n) = around(&dark, &seen, scale, (bx - 14.0, by - 11.0, bx + 14.0, by + 11.0), 1.0, 150);
                                    low("icon", icon);
                                    check(n > 20 && icon >= 3.0, format!("{at}: {a:?} {icon:.2} over {n} pixels"));
                                }
                            }
                        }
                    }
                }
            }
        }
        eprintln!("worst contrast: {lows:.2?}");
        assert!(misses.is_empty(), "{} misses:\n{}", misses.len(), misses.join("\n"));
    }

    /// The backdrops the card is reviewed over: plain white, plain black, mid grey, a dark textured
    /// desktop, a busy, bright daytime game and a dark code editor with light rulers and text.
    const SCENES: [&str; 6] = ["white", "black", "grey", "desk", "game", "editor"];

    /// The backdrop brightness the app would measure behind the card's text and shelf over a scene.
    fn measured(o: &Opts, kind: &str, scale: f32) -> [f32; 2] {
        let (w, h) = Frame::new(o.frame).canvas();
        let clear = Pixels { data: vec![0; ((w * scale).ceil() * (h * scale).ceil() * 4.0) as usize], width: (w * scale).ceil() as u32, height: (h * scale).ceil() as u32 };
        let back = over_scene(&clear, kind);
        let px = |v: f32| (v * scale).round() as i32;
        let areas = regions(o).map(|r| windows::Win32::Foundation::RECT { left: px(r.left), top: px(r.top), right: px(r.right), bottom: px(r.bottom) });
        let seen = crate::nowplaying::backdrop::brightness_of(&back.data, back.width as usize, &areas);
        [0, 1].map(|i| crate::nowplaying::backdrop::settle(0.0, seen[i]))
    }

    #[test]
    fn over_a_dark_backdrop_the_glass_stays_as_clear_as_the_slider_sets_it() {
        for glass in [0.0, CLEAR, 1.0] {
            if std::env::var("HS_DBG").is_ok() {
                for back in [0.0f32, 0.05, 0.1, 0.2, 0.3, 0.45, 0.6, 0.8, 1.0] {
                    let o = Opts { backdrop: [back; 2], glass, ..opts(Pose::OPEN, true) };
                    eprintln!("DBG glass {glass} back {back}: body {:.2} dim {:.2}", body_alpha(glass), dim(&o));
                }
                continue;
            }
            for kind in ["black", "desk", "editor"] {
                let base = Opts { glass, ..opts(Pose::OPEN, true) };
                let o = Opts { backdrop: measured(&base, kind, 2.0), ..base };
                // Behind the text a touch at most: on the nearly solid lowest setting it cannot be
                // seen. (Under the bar the editor's bright ruler may deepen the lower part only.)
                let [top, low] = dims(&o);
                assert!(top <= 0.12, "{kind}, glass {glass}: dims {top} behind the text for {:?}", o.backdrop);
                assert!(kind == "editor" || low <= 0.12, "{kind}, glass {glass}: dims {low} below for {:?}", o.backdrop);
            }
            let white = Opts { glass, ..opts(Pose::OPEN, true) };
            assert!(glass == 0.0 || dim(&white) > 0.2, "over white the glass deepens: {}", dim(&white));
        }
        // Over a bright backdrop the slider still sets how much of it shows through.
        let at = |glass: f32| { let o = Opts { glass, backdrop: [0.6; 2], ..opts(Pose::OPEN, true) }; 1.0 - (1.0 - body_alpha(glass)) * (1.0 - dim(&o)) };
        assert!(at(0.0) > at(1.0) + 0.05, "{} > {}", at(0.0), at(1.0));
    }

    /// The darkest backdrop right around the shapes in a box, and the darkest plain glass away
    /// from them, over white: with no outline, the glass by the letters is no darker.
    fn ring_and_plain(p: &Pixels, scale: f32, (l, t, r, b): (f32, f32, f32, f32)) -> (f32, f32) {
        let (seen, dark) = (over_scene(p, "white"), over_scene(p, "black"));
        let w = p.width as i64;
        let bright = |x: i64, y: i64| { let k = ((y * w + x) * 4) as usize; dark.data[k].max(dark.data[k + 1]).max(dark.data[k + 2]) };
        let lum = |x: i64, y: i64| { let k = ((y * w + x) * 4) as usize; luminance([seen.data[k + 2], seen.data[k + 1], seen.data[k]].map(|c| c as f32 / 255.0)) };
        let reach = (1.5 * scale).ceil() as i64;
        let (mut ring, mut plain) = (f32::MAX, f32::MAX);
        for y in (t * scale) as i64..(b * scale) as i64 {
            for x in (l * scale) as i64..(r * scale) as i64 {
                if bright(x, y) > 56 {
                    continue;
                }
                let near = (-reach..=reach).any(|dy| (-reach..=reach).any(|dx| bright(x + dx, y + dy) >= 150));
                let far = !(-3 * reach..=3 * reach).any(|dy| (-3 * reach..=3 * reach).any(|dx| bright(x + dx, y + dy) >= 150));
                if near { ring = ring.min(lum(x, y)) } else if far { plain = plain.min(lum(x, y)) }
            }
        }
        (ring, plain)
    }

    #[test]
    fn the_text_has_no_outline_at_any_setting() {
        let scale = 2.0;
        for glass in [0.0, CLEAR, 1.0] {
            for back in [0.05f32, 1.0] {
                let o = Opts { glass, backdrop: [back; 2], ..opts(Pose::CLOSED, true) };
                let p = draw(&sample(), &o, scale);
                let (x, mid) = Frame::new(o.frame).text_at(Pose::CLOSED, true);
                let (ring, plain) = ring_and_plain(&p, scale, (x - 6.0, mid - 22.0, x + 120.0, mid + 22.0));
                assert!(ring >= plain * 0.97, "glass {glass}, backdrop {back}: by the letters {ring:.3}, plain glass {plain:.3}");
            }
        }
    }

    /// The backdrop's colour at a pixel, from 0 to 1.
    fn scene(kind: &str, x: usize, y: usize, w: usize, h: usize) -> [f32; 3] {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        match kind {
            "white" => [1.0; 3],
            "black" => [0.0; 3],
            "grey" => [0.5; 3],
            "desk" => {
                // Dark stone with speckles and soft streaks.
                let n = ((x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663)) % 1000) as f32 / 1000.0;
                let streak = ((x as f32 * 0.11 + y as f32 * 0.07).sin() * 0.5 + 0.5) * 0.05;
                let g = 0.09 + streak + if n > 0.93 { 0.12 } else { n * 0.04 };
                [g, g * 0.97, g * 0.95]
            }
            "editor" => {
                // A dark editor: a darker toolbar, a ruler of light ticks and numbers, and lines
                // of light grey code.
                // As in the user's screenshot: the card sits on the toolbar, with its icons off to
                // the left, and the ruler's ticks and numbers run just under it.
                let base = if y < 200 { 0.17 } else { 0.12 };
                let icon = y >= 40 && y < 70 && x < 60 && (x + y) % 4 < 2;
                let ruler = (225..250).contains(&y) && (x % 62 < 2 || (y >= 231 && y < 243 && x % 62 > 6 && x % 62 < 26 && (x / 3 + y) % 3 == 0));
                let g = if ruler || icon { 0.78 } else { base };
                [g; 3]
            }
            _ => {
                // Sky to sunlit grass with bright stripes and a white cloud band.
                let stripe = if ((x / 23 + y / 31) % 5) == 0 { 0.18 } else { 0.0 };
                let cloud = if (v - 0.3).abs() < 0.08 && u > 0.35 { 0.4 } else { 0.0 };
                [0.55 + 0.4 * u + stripe + cloud, 0.75 - 0.2 * v + stripe + cloud, 0.95 - 0.6 * v + stripe + cloud].map(|c: f32| c.clamp(0.0, 1.0))
            }
        }
    }

    /// Lays a frame over a backdrop, for review.
    fn over_scene(p: &Pixels, kind: &str) -> Pixels {
        let (w, h) = (p.width as usize, p.height as usize);
        let mut data = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let bg = scene(kind, x, y, w, h).map(|c| c * 255.0);
                let k = (y * w + x) * 4;
                let a = p.data[k + 3] as f32 / 255.0;
                // BGRA, premultiplied.
                for (i, c) in [bg[2], bg[1], bg[0]].into_iter().enumerate() {
                    data[k + i] = (p.data[k + i] as f32 + c * (1.0 - a)).round().min(255.0) as u8;
                }
                data[k + 3] = 255;
            }
        }
        Pixels { data, width: p.width, height: p.height }
    }

    /// Writes the frames used to review the design to the folder in `HS_SHOTS`.
    #[test]
    #[ignore]
    fn dump_frames() {
        use std::time::{Duration, Instant};
        let Ok(dir) = std::env::var("HS_SHOTS") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, p: &Pixels| {
            std::fs::write(dir.join(format!("{name}.png")), crate::nowplaying::straight_png(p)).unwrap();
            std::fs::write(dir.join(format!("{name}-scene.png")), crate::nowplaying::straight_png(&over_scene(p, "game"))).unwrap();
        };
        let long = Song { title: "Up All Night (feat. Nicki Minaj) - Extended Club Mix".into(), artist: "Violet Static and the Long Name Orchestra".into(), ..sample() };
        for scale in [1.0f32, 2.0] {
            let s = scale as u32;
            save(&format!("x{s}-preview"), &card::render(&sample(), None, &Opts::new(Style::Card, true, true, [0.3, 0.8, 0.5]), scale, 0.9).unwrap());
            let mut m = island::Motion::default();
            m.feel = island::Feel::Ease;
            let start = Instant::now();
            let mut ms = 0u64;
            for (i, hover) in [true, true, true, true, true, false, false, false, false, false, false, false].into_iter().enumerate() {
                if i > 0 {
                    for _ in 0..14 {
                        ms += 5;
                        m.step(hover, start + Duration::from_millis(ms), 0.005);
                    }
                }
                save(&format!("x{s}-motion-{i:02}-{ms}ms"), &draw(&sample(), &opts(m.pose, true), scale));
            }
            let open = opts(Pose::OPEN, true);
            save(&format!("x{s}-closed"), &draw(&sample(), &opts(Pose::CLOSED, true), scale));
            save(&format!("x{s}-open"), &draw(&sample(), &open, scale));
            save(&format!("x{s}-open-noprogress"), &draw(&sample(), &opts(Pose::OPEN, false), scale));
            save(&format!("x{s}-hover-play"), &draw(&sample(), &Opts { glow: [0.0, 0.12, 0.0], size: [1.0, 1.06, 1.0], ..open }, scale));
            save(&format!("x{s}-press-next"), &draw(&sample(), &Opts { glow: [0.0, 0.0, 0.14], size: [1.0, 1.0, 0.86], ..open }, scale));
            save(&format!("x{s}-drag-bar"), &draw(&Song { position: 150.0, ..sample() }, &Opts { bar: Bar { lit: 1.0, held: 1.0 }, ..open }, scale));
            save(&format!("x{s}-dimmed-prev"), &draw(&Song { can_previous: false, can_seek: false, ..sample() }, &open, scale));
            let t = marquee::HOLD + 1.5;
            save(&format!("x{s}-long-closed"), &draw(&long, &Opts { marquee: [t; LINES], ..opts(Pose::CLOSED, true) }, scale));
            save(&format!("x{s}-long-open"), &draw(&long, &Opts { marquee: [t; LINES], ..open }, scale));
            save(&format!("x{s}-bottom-right"), &draw(&sample(), &Opts { frame: island::Frame { align: 1.0, up: true, ..on_screen(true) }, ..opts(Pose::even(0.5), true) }, scale));
        }
    }

    /// Writes the card closed and open over each backdrop to the folder in `HS_SHOTS`, in the
    /// user's purple and in green, for comparing how see-through it is.
    #[test]
    #[ignore]
    fn dump_scenes() {
        let Ok(dir) = std::env::var("HS_SHOTS") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let scale = 2.0;
        for (tint_name, tint) in [("purple", [0.55, 0.3, 0.62]), ("green", [0.3, 0.8, 0.5])] {
            for (pose_name, pose) in [("closed", Pose::CLOSED), ("open", Pose::OPEN)] {
                let o = Opts { tint, ..opts(pose, true) };
                let p = draw(&sample(), &o, scale);
                for kind in SCENES {
                    std::fs::write(dir.join(format!("{tint_name}-{pose_name}-{kind}.png")), crate::nowplaying::straight_png(&over_scene(&p, kind))).unwrap();
                }
                // The card alone, at each end of the slider and the default, to lay over any picture.
                for glass in [0u32, 70, 100] {
                    let p = draw(&sample(), &Opts { glass: glass as f32 / 100.0, ..Opts { tint, ..opts(pose, true) } }, scale);
                    std::fs::write(dir.join(format!("raw-{tint_name}-{pose_name}-{glass}.png")), crate::nowplaying::straight_png(&p)).unwrap();
                }
            }
        }
    }

    /// Writes the card alone, closed and open at slider 0, 70 and 100, as drawn over the picture
    /// in `HS_BACK` (raw BGRA at the 2x frame's size), with the shadow it measures from that
    /// picture, to `HS_SHOTS`; `name` is `HS_NAME`. Also writes the measured brightness.
    #[test]
    #[ignore]
    fn dump_on_backdrop() {
        let (Ok(dir), Ok(back), Ok(name)) = (std::env::var("HS_SHOTS"), std::env::var("HS_BACK"), std::env::var("HS_NAME")) else { return };
        let dir = std::path::PathBuf::from(dir);
        let back = std::fs::read(back).unwrap();
        let scale = 2.0;
        // HS_TINT="r,g,b" picks the cover's colour; the user's purple otherwise.
        let tint = std::env::var("HS_TINT").ok().and_then(|t| { let v: Vec<f32> = t.split(',').filter_map(|x| x.trim().parse().ok()).collect(); (v.len() == 3).then(|| [v[0], v[1], v[2]]) }).unwrap_or([0.55, 0.3, 0.62]);
        let mut notes = String::new();
        for glass in [0u32, 70, 100] {
            for (pose_name, pose) in [("closed", Pose::CLOSED), ("open", Pose::OPEN)] {
                let base = Opts { tint, glass: glass as f32 / 100.0, ..opts(pose, true) };
                let (w, _) = Frame::new(base.frame).canvas();
                let width = (w * scale).ceil() as usize;
                let px = |v: f32| (v * scale).round() as i32;
                let areas = regions(&base).map(|r| windows::Win32::Foundation::RECT { left: px(r.left), top: px(r.top), right: px(r.right), bottom: px(r.bottom) });
                let seen = crate::nowplaying::backdrop::brightness_of(&back, width, &areas);
                let o = Opts { backdrop: [0, 1].map(|i| crate::nowplaying::backdrop::settle(0.0, seen[i])), ..base };
                notes += &format!("{pose_name} {glass}: backdrop {:?} body {:.2} dim behind the text {:.2}, below {:.2}\n", o.backdrop, body_alpha(o.glass), dims(&o)[0], dims(&o)[1]);
                let p = draw(&sample(), &o, scale);
                // The contrast over this very picture, measured as the contrast test does.
                let mut seen = p.data.clone();
                for (k, px) in seen.chunks_mut(4).enumerate() {
                    let a = px[3] as f32 / 255.0;
                    for i in 0..3 {
                        px[i] = (px[i] as f32 + back[k * 4 + i] as f32 * (1.0 - a)).round().min(255.0) as u8;
                    }
                    px[3] = 255;
                }
                let seen = Pixels { data: seen, width: p.width, height: p.height };
                let dark = over_scene(&p, "black");
                let ls = lines(&sample(), &o);
                let rect = |i: usize| { let r = ls[i].as_ref().unwrap().rect; (r.left, r.top, r.right, r.bottom) };
                let mut found = vec![("title", around(&dark, &seen, scale, rect(0), 1.0, 150)), ("artist", around(&dark, &seen, scale, rect(1), ARTIST_ALPHA, 115))];
                if pose == Pose::OPEN {
                    let f = Frame::new(o.frame);
                    let (l0, r0, y) = f.times(pose);
                    found.push(("time", around(&dark, &seen, scale, (l0 - 2.0, y - 9.0, l0 + 34.0, y + 9.0), TIME_ALPHA, 110)));
                    found.push(("time left", around(&dark, &seen, scale, (r0 - 40.0, y - 9.0, r0 + 2.0, y + 9.0), TIME_ALPHA, 110)));
                    for a in ACTIONS {
                        let (bx, by) = f.button(pose, a);
                        found.push(("icon", around(&dark, &seen, scale, (bx - 14.0, by - 11.0, bx + 14.0, by + 11.0), 1.0, 150)));
                    }
                }
                notes += &format!("    contrast: {}\n", found.iter().map(|(k, (v, n))| format!("{k} {v:.2} ({n} px)")).collect::<Vec<_>>().join(", "));
                std::fs::write(dir.join(format!("{name}-{pose_name}-{glass}.png")), crate::nowplaying::straight_png(&p)).unwrap();
            }
        }
        std::fs::write(dir.join(format!("{name}-measured.txt")), notes).unwrap();
    }

    /// Writes the user's long title at screen scales, at rest and sliding, to `HS_SHOTS`.
    #[test]
    #[ignore]
    fn dump_title() {
        let Ok(dir) = std::env::var("HS_SHOTS") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = Song { title: "Hold On, We're Going Home".into(), artist: "Drake & Majid Jordan".into(), ..sample() };
        for scale in [1.0f32, 1.25, 1.5] {
            for t in [0.0f32, marquee::HOLD + 0.3, marquee::HOLD + 1.0, marquee::HOLD + 3.0] {
                let p = draw(&song, &Opts { marquee: [t; LINES], ..opts(Pose::CLOSED, true) }, scale);
                std::fs::write(dir.join(format!("title-{scale}-{t:.1}.png")), crate::nowplaying::straight_png(&over_scene(&p, "grey"))).unwrap();
            }
        }
    }

    fn frames() -> Vec<Frame> {
        let mut all = Vec::new();
        for progress in [true, false] {
            for up in [true, false] {
                for align in [0.0, 0.5, 1.0] {
                    all.push(Frame::new(island::Frame { screen: true, progress, align, up }));
                }
            }
        }
        all
    }

    #[test]
    fn the_card_grows_inside_its_window_and_the_closed_card_never_moves() {
        for f in frames() {
            let (cw, ch) = f.canvas();
            let (ow, oh) = f.open_size();
            assert_eq!((cw, ch), (ow + 2.0 * PAD, oh + 2.0 * PAD));
            let c = f.closed();
            assert_eq!((c.r - c.l, c.b - c.t), CLOSED);
            for i in 0..=20 {
                let s = f.shape(Pose::even(i as f32 / 20.0));
                assert!(s.l >= PAD - 1e-3 && s.t >= PAD - 1e-3 && s.r <= cw - PAD + 1e-3 && s.b <= ch - PAD + 1e-3, "{s:?}");
                assert!(s.l <= c.l + 1e-3 && s.r >= c.r - 1e-3 && s.t <= c.t + 1e-3 && s.b >= c.b - 1e-3, "it only grows");
            }
            assert_eq!(f.shape(Pose::OPEN), Rect { l: PAD, t: PAD, r: PAD + ow, b: PAD + oh });
        }
        let off = Frame::new(island::Frame::pill());
        assert_eq!(off.canvas(), (CLOSED.0 + 2.0 * PAD, CLOSED.1 + 2.0 * PAD));
        assert_eq!(off.shape(Pose::OPEN), off.closed(), "off screen it never opens");
        assert_eq!(off.cover(Pose::OPEN), off.cover(Pose::CLOSED));
    }

    #[test]
    fn everything_fits_inside_the_card_with_even_room() {
        for f in frames() {
            for pose in [Pose::CLOSED, Pose::OPEN] {
                let s = f.shape(pose);
                let (l, t, side, _) = f.cover(pose);
                assert!(l >= s.l && t >= s.t && l + side <= s.r && t + side <= s.b);
                let (x, mid) = f.text_at(pose, true);
                assert!(x + TITLE_W <= f.eq_at(pose, true).0 - 8.0, "the title stops short of the equalizer");
                assert!(x + ARTIST_W <= s.r - 10.0 && mid + 20.0 <= s.b);
            }
            let (l, r, y) = f.slim_bar(Pose::CLOSED, true);
            let c = f.closed();
            assert!(l > c.l && r < c.r && y + 2.0 < c.b - 6.0, "the slim line sits inside the closed card");
            let sh = f.shelf(Pose::OPEN);
            let (_, ct, side, _) = f.cover(Pose::OPEN);
            assert!(sh.t > ct + side, "the lower part starts below the cover");
            // One padding on every side of the open card: the cover's inset, and the room left
            // below the buttons and beside the bar.
            let s = f.shape(Pose::OPEN);
            let (cl, _, _, _) = f.cover(Pose::OPEN);
            assert_eq!((cl - s.l, ct - s.t), (COVER.1 .0, COVER.1 .0));
            let below = s.b - (f.button(Pose::OPEN, Action::Toggle).1 + 14.0 * ICON);
            assert!((below - COVER.1 .0).abs() <= 4.0, "room below the buttons {below}");
            for a in ACTIONS {
                let (x, y) = f.button(Pose::OPEN, a);
                assert!(sh.contains(x - BUTTON_REACH, y - BUTTON_REACH) && sh.contains(x + BUTTON_REACH, y + BUTTON_REACH - 1.0), "{a:?} in {sh:?}");
            }
            if f.0.progress {
                let (l, r, y) = f.bar(Pose::OPEN);
                assert!(sh.l < l && r < sh.r && sh.t < y - SEEK_REACH);
                let (_, _, ty) = f.times(Pose::OPEN);
                for a in ACTIONS {
                    assert!(f.button(Pose::OPEN, a).1 - 14.0 * ICON > ty + 8.0, "the times sit clear of the buttons");
                }
                for a in ACTIONS {
                    assert!(f.button(Pose::OPEN, a).1 - BUTTON_REACH > y + SEEK_REACH, "the bar's band and the buttons never overlap");
                }
            }
        }
    }

    #[test]
    fn buttons_and_bar_are_hit_where_they_are_drawn_and_only_when_shown() {
        for f in frames() {
            for a in ACTIONS {
                let (x, y) = f.button(Pose::OPEN, a);
                assert_eq!(f.hit(x, y, Pose::OPEN), Some(a));
                assert_eq!(f.hit(x, y, Pose::CLOSED), None);
            }
            let settling = Pose { reveal: 0.62, ..Pose::OPEN };
            let lift = f.lift(settling, Part::Buttons);
            assert!(lift.abs() > 1.0);
            let (x, y) = f.button(settling, Action::Toggle);
            assert_eq!(f.hit(x, y + lift, settling), Some(Action::Toggle));
            assert_eq!(f.hit(x, y, Pose { reveal: 0.3, ..Pose::OPEN }), None, "not yet visible enough to aim at");
            let (l, t, side, _) = f.cover(Pose::OPEN);
            assert_eq!(f.hit(l + side / 2.0, t + side / 2.0, Pose::OPEN), None, "the cover is not a button");
            let (l, r, y) = f.bar(Pose::OPEN);
            if f.0.progress {
                assert_eq!(f.seek_at(l, y, Pose::OPEN), Some(0.0));
                assert_eq!(f.seek_at(r, y, Pose::OPEN), Some(1.0));
                assert!((f.seek_at((l + r) / 2.0, y + 8.5, Pose::OPEN).unwrap() - 0.5).abs() < 1e-4);
                assert_eq!(f.seek_at((l + r) / 2.0, y + 10.0, Pose::OPEN), None);
                assert_eq!(f.seek_at(l - 20.0, y, Pose::OPEN), None, "the time label is not the bar");
                assert_eq!(f.seek_at((l + r) / 2.0, y, Pose::CLOSED), None);
                assert_eq!((f.along(l - 300.0), f.along(r + 300.0)), (0.0, 1.0));
            } else {
                assert_eq!(f.seek_at((l + r) / 2.0, y, Pose::OPEN), None);
            }
        }
        let off = Frame::new(island::Frame::pill());
        let (x, y) = off.button(Pose::OPEN, Action::Toggle);
        assert_eq!(off.hit(x, y, Pose::OPEN), None, "a card in a clip has no buttons");
    }
}
