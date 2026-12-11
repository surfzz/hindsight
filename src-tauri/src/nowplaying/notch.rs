//! The notch: a black tab hanging from the top edge of the screen, joined to the edge by two soft
//! concave ears, as if it were part of the display.
//!
//! Hovered on screen it grows out of that edge: it widens and drops down together on one soft
//! curve (`Feel::Ease`, 280 ms) without ever passing its goal, while the cover grows from its small
//! spot into its large one and the title, progress row and buttons fade in one after another. Its
//! top edge never leaves the screen edge. Closing runs the other way in 240 ms after a short grace.
//! The window keeps the open size the whole time, so nothing resizes or jitters.

use super::card::{c, fraction, rr, v, BarSpot, Line, Opts, Painter, LINES};
use super::island::{self, lerp, Action, Part, Pose, Rect};
use super::media::{Art, Song};
use windows::core::{Interface, Result};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_RECT_F, D2D_SIZE_F};
use windows::Win32::Graphics::Direct2D::{ID2D1Geometry, ID2D1PathGeometry, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE};

/// The closed notch's body, without its ears.
pub const CLOSED: (f32, f32) = (300.0, 50.0);
/// The open notch's width.
pub const OPEN_W: f32 = 380.0;
/// The concave ear joining each side to the screen edge.
pub const EAR: f32 = 12.0;
/// Clear room under the notch for its soft shadow.
pub const SHADOW: f32 = 10.0;
/// The bottom corners' radius, closed and open.
const ROUND: (f32, f32) = (17.0, 30.0);

/// Closed layout: the cover's left, top and side, where the text starts with and without a cover,
/// and the room kept free on the right for the equalizer.
const SMALL_COVER: (f32, f32, f32) = (10.0, 8.0, 34.0);
const SMALL_TEXT: (f32, f32) = (54.0, 18.0);
const SMALL_RIGHT: f32 = 46.0;
const SMALL_BAR_Y: f32 = 44.5;

/// Open layout: side inset, the cover's left, top and side, where text starts beside the cover,
/// the progress row's middle and the buttons' middle with and without it.
pub const INSET: f32 = 24.0;
pub const COVER: (f32, f32, f32) = (24.0, 18.0, 62.0);
pub const TEXT_X: f32 = 100.0;
pub const PROGRESS_Y: f32 = 106.0;
const BUTTONS_Y: (f32, f32) = (148.0, 118.0);
const BUTTON_GAP: f32 = 66.0;
const TIME_LEFT: f32 = 36.0;
const TIME_RIGHT: f32 = 38.0;

/// Where the notch sits in its window. It shares the island's placement: on screen or not, with a
/// progress bar or not, and which way it widens. It always hangs from the top, so `up` is ignored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    f: island::Frame,
}

impl Frame {
    pub fn new(f: island::Frame) -> Self {
        Self { f }
    }

    pub fn open_size(&self) -> (f32, f32) {
        (OPEN_W, if self.f.progress { 184.0 } else { 154.0 })
    }

    /// The window: the open notch with its ears and the room for its shadow, or off screen just the
    /// closed one.
    pub fn canvas(&self) -> (f32, f32) {
        let (w, h) = if self.f.screen { self.open_size() } else { CLOSED };
        (w + 2.0 * EAR, h + SHADOW)
    }

    /// The open notch's top left corner; the open layout is measured from here.
    pub fn origin(&self) -> (f32, f32) {
        (EAR, 0.0)
    }

    /// The black body in a pose, without its ears. Its top is always the screen edge.
    pub fn shape(&self, pose: Pose) -> Rect {
        if !self.f.screen {
            return Rect { l: EAR, t: 0.0, r: EAR + CLOSED.0, b: CLOSED.1 };
        }
        let (ow, oh) = self.open_size();
        let w = lerp(CLOSED.0, ow, pose.wide.clamp(0.0, 1.0));
        let h = lerp(CLOSED.1, oh, pose.tall.clamp(0.0, 1.0));
        let l = EAR + (ow - w) * self.f.align.clamp(0.0, 1.0);
        Rect { l, t: 0.0, r: l + w, b: h }
    }

    /// The closed body, which keeps its spot while the notch opens.
    pub fn closed(&self) -> Rect {
        self.shape(Pose::CLOSED)
    }

    /// The whole closed notch with its ears: what is placed against the screen edge.
    pub fn spot(&self) -> Rect {
        let c = self.closed();
        Rect { l: c.l - EAR, t: 0.0, r: c.r + EAR, b: c.b }
    }

    /// How round the bottom corners are in a pose.
    pub fn radius(&self, pose: Pose) -> f32 {
        let k = if self.f.screen { pose.tall.clamp(0.0, 1.0) } else { 0.0 };
        lerp(ROUND.0, ROUND.1, k)
    }

    /// The cover's left, top, side and corner radius: one object growing from the closed notch's
    /// small spot into the open layout's large one.
    pub fn cover(&self, pose: Pose) -> (f32, f32, f32, f32) {
        let p = self.closed();
        let (ox, oy) = self.origin();
        let k = if self.f.screen { pose.cover.clamp(0.0, 1.0) } else { 0.0 };
        let (sl, st, ss) = SMALL_COVER;
        let (l, t, side) = COVER;
        (lerp(p.l + sl, ox + l, k), lerp(p.t + st, oy + t, k), lerp(ss, side, k), lerp(9.0, 14.0, k))
    }

    /// Where a part of the open layout sits from its final spot while it fades in: a little higher,
    /// so it comes down with the growing notch.
    pub fn lift(&self, pose: Pose, part: Part) -> f32 {
        island::settle(pose, part, false)
    }

    /// A button's centre once the notch is open.
    pub fn button(&self, action: Action) -> (f32, f32) {
        let (ox, oy) = self.origin();
        let mid = ox + OPEN_W / 2.0;
        let x = match action {
            Action::Previous => mid - BUTTON_GAP,
            Action::Toggle => mid,
            Action::Next => mid + BUTTON_GAP,
        };
        (x, oy + if self.f.progress { BUTTONS_Y.0 } else { BUTTONS_Y.1 })
    }

    /// The progress bar's left and right ends and its middle, once the notch is open.
    pub fn bar(&self) -> (f32, f32, f32) {
        let (ox, oy) = self.origin();
        (ox + INSET + TIME_LEFT, ox + OPEN_W - INSET - TIME_RIGHT, oy + PROGRESS_Y)
    }

    /// How far along the bar a point is, from 0 to 1, wherever the pointer is while dragging.
    pub fn along(&self, x: f32) -> f32 {
        let (l, r, _) = self.bar();
        ((x - l) / (r - l)).clamp(0.0, 1.0)
    }

    /// Where on the progress bar a point lands, measured where the bar is drawn in this pose.
    pub fn seek_at(&self, x: f32, y: f32, pose: Pose) -> Option<f32> {
        if !self.f.screen || !self.f.progress || pose.part(Part::Progress) < 0.3 || !self.shape(pose).contains(x, y) {
            return None;
        }
        let (l, r, mid) = self.bar();
        island::bar_at((l, r, mid + self.lift(pose, Part::Progress)), x, y)
    }

    /// The button under a point, measured where the buttons are drawn in this pose.
    pub fn hit(&self, x: f32, y: f32, pose: Pose) -> Option<Action> {
        if !self.f.screen || pose.part(Part::Buttons) < 0.3 || !self.shape(pose).contains(x, y) {
            return None;
        }
        island::button_at(x, y - self.lift(pose, Part::Buttons), |a| self.button(a))
    }

    /// The middle of the open title and artist, beside the cover.
    fn text_mid(&self) -> f32 {
        self.origin().1 + COVER.1 + COVER.2 / 2.0
    }
}

/// The notch's sliding lines: the closed title, the open title and artist, and the closed artist.
pub(super) fn lines(song: &Song, o: &Opts) -> [Option<Line>; LINES] {
    let n = Frame::new(o.frame);
    let pose = o.shown_pose();
    let p = n.closed();
    let closed = pose.closed_row();
    let artist = if song.artist.trim().is_empty() { song.app.clone() } else { song.artist.clone() };
    let x = p.l + if o.art { SMALL_TEXT.0 } else { SMALL_TEXT.1 };
    let right = p.r - SMALL_RIGHT;
    let small = |text: &str, size: f32, weight: i32, top: f32, bottom: f32, alpha: f32| Line {
        text: text.to_string(),
        size,
        weight,
        rect: D2D_RECT_F { left: x, top: p.t + top, right, bottom: p.t + bottom },
        lift: 0.0,
        alpha,
    };
    let title = (closed > 0.0).then(|| small(&song.title, 13.5, 600, 6.0, 25.0, closed));
    let by = (closed > 0.0).then(|| small(&artist, 11.5, 400, 24.0, 41.0, 0.6 * closed));
    let shown = if o.frame.screen && pose.reveal > 0.0 { pose.part(Part::Text) } else { 0.0 };
    if shown <= 0.0 {
        return [title, None, None, by];
    }
    let (ox, _) = n.origin();
    let x = ox + if o.art { TEXT_X } else { INSET };
    let mid = n.text_mid();
    let lift = n.lift(pose, Part::Text);
    [
        title,
        Some(Line {
            text: song.title.clone(),
            size: 16.0,
            weight: 700,
            rect: D2D_RECT_F { left: x, top: mid - 21.0, right: ox + OPEN_W - INSET - 21.0 - 14.0, bottom: mid },
            lift,
            alpha: shown,
        }),
        Some(Line { text: artist, size: 14.0, weight: 400, rect: D2D_RECT_F { left: x, top: mid, right: ox + OPEN_W - INSET, bottom: mid + 20.0 }, lift, alpha: 0.6 * shown }),
        by,
    ]
}

/// The notch's two equalizers, closed and open, crossfading as it opens.
pub(super) fn spots(o: &Opts) -> Vec<BarSpot> {
    let n = Frame::new(o.frame);
    let pose = o.shown_pose();
    let s = n.shape(pose);
    let clip = Some((s.l, s.t, s.r, s.b));
    let p = n.closed();
    let (ox, _) = n.origin();
    let open = if o.frame.screen { pose.part(Part::Text) } else { 0.0 };
    let mid = n.text_mid() + n.lift(pose, Part::Text);
    [
        BarSpot { x: p.r - 34.0, cy: p.t + 23.5, height: 16.0, count: 4, width: 2.5, tint: o.tint, alpha: pose.closed_row(), clip },
        BarSpot { x: ox + OPEN_W - INSET - 21.0, cy: mid - 10.5, height: 22.0, count: 4, width: 3.0, tint: o.tint, alpha: open, clip },
    ]
    .into_iter()
    .filter(|b| b.alpha > 0.0)
    .collect()
}

impl Painter<'_> {
    /// The notch's outline: the body from `l` to `r` and down to `b`, with rounded bottom corners
    /// and an ear on each side flaring out into the screen edge. Closed for filling; open (just the
    /// sides and bottom, never the screen edge) for the rim.
    unsafe fn notch_path(&self, (l, r, b): (f32, f32, f32), radius: f32, closed: bool) -> Result<ID2D1PathGeometry> {
        let g = self.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        let arc = |to: (f32, f32), r: f32, clockwise: bool| D2D1_ARC_SEGMENT {
            point: v(to.0, to.1),
            size: D2D_SIZE_F { width: r, height: r },
            rotationAngle: 0.0,
            sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        let radius = radius.min((b - EAR).max(0.0)).min((r - l) / 2.0);
        s.BeginFigure(v(l - EAR, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        s.AddArc(&arc((l, EAR), EAR, true));
        s.AddLine(v(l, b - radius));
        s.AddArc(&arc((l + radius, b), radius, false));
        s.AddLine(v(r - radius, b));
        s.AddArc(&arc((r, b - radius), radius, false));
        s.AddLine(v(r, EAR));
        s.AddArc(&arc((r + EAR, 0.0), EAR, true));
        s.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        s.Close()?;
        Ok(g)
    }

    pub(super) unsafe fn notch(&self, song: &Song, art: Option<&Art>, o: &Opts) -> Result<()> {
        let n = Frame::new(o.frame);
        let pose = o.shown_pose();
        let s = n.shape(pose);
        let radius = n.radius(pose);
        // A soft shadow under the body, so it reads on dark games as well as bright ones.
        for (k, a) in [(9.0f32, 0.035f32), (6.0, 0.05), (3.5, 0.07), (1.5, 0.1)] {
            let spread = k * 0.6;
            self.rt.FillRoundedRectangle(&rr(s.l + 6.0 - spread, s.t, s.r - 6.0 + spread, s.b + k, radius + spread), &self.brush(c(0.0, 0.0, 0.0, a))?);
        }
        let body = self.notch_path((s.l, s.r, s.b), radius, true)?;
        self.rt.FillGeometry(&body, &self.brush(c(0.0, 0.0, 0.0, 1.0))?, None);
        // A faint rim down the sides and along the bottom; the edge it hangs from has none.
        let rim = self.notch_path((s.l + 0.5, s.r - 0.5, s.b - 0.5), radius - 0.5, false)?;
        self.rt.DrawGeometry(&rim, &self.brush(c(1.0, 1.0, 1.0, 0.1))?, 1.0, None);

        let lines = lines(song, o);
        for i in [0, 3] {
            if let (Some(line), false) = (&lines[i], self.sliding[i]) {
                self.text(&line.text, line.size, line.weight, line.rect, c(0.97, 0.97, 0.98, line.alpha))?;
            }
        }
        // The closed notch's thin progress line, in the song's color, fading out as it opens.
        let closed = pose.closed_row();
        if o.progress && closed > 0.0 {
            let p = n.closed();
            let (l, r, y) = (p.l + if o.art { SMALL_TEXT.0 } else { SMALL_TEXT.1 }, p.r - 16.0, p.t + SMALL_BAR_Y);
            let half = 1.25;
            self.rt.FillRoundedRectangle(&rr(l, y - half, r, y + half, half), &self.brush(c(1.0, 1.0, 1.0, 0.18 * closed))?);
            let end = l + (r - l) * fraction(song).clamp(0.0, 1.0);
            if end > l + 0.5 {
                let t = o.tint;
                // Lifted toward white, so a dark song color still shows on black.
                let lift = |x: f32| x * 0.75 + 0.25;
                self.rt.FillRoundedRectangle(&rr(l, y - half, end, y + half, half), &self.brush(c(lift(t[0]), lift(t[1]), lift(t[2]), closed))?);
            }
        }
        // The cover is one object that grows from its small spot into its large one.
        if o.art {
            let (l, t, side, r) = n.cover(pose);
            self.art(art, D2D_RECT_F { left: l, top: t, right: l + side, bottom: t + side }, r, o.tint)?;
        }
        if pose.reveal <= 0.0 || !o.frame.screen {
            return Ok(());
        }
        let mask: ID2D1Geometry = body.cast()?;
        let bounds = D2D_RECT_F { left: s.l, top: s.t, right: s.r, bottom: s.b };
        let drawn = self.faded_in(1.0, bounds, Some(mask), |me| me.notch_open(song, o, &lines));
        self.rt.SetTransform(&windows_numerics::Matrix3x2::identity());
        drawn
    }

    /// The open layout apart from the cover. Each part fades in on its own beat and comes down the
    /// last few points with the growing notch; the caller resets the transform afterwards.
    unsafe fn notch_open(&self, song: &Song, o: &Opts, lines: &[Option<Line>; LINES]) -> Result<()> {
        use windows_numerics::Matrix3x2 as M;
        let n = Frame::new(o.frame);
        let pose = o.pose;
        let (ox, _) = n.origin();
        self.rt.SetTransform(&M::translation(0.0, n.lift(pose, Part::Text)));
        for i in [1, 2] {
            if let (Some(line), false) = (&lines[i], self.sliding[i]) {
                self.text(&line.text, line.size, line.weight, line.rect, c(0.97, 0.97, 0.98, line.alpha))?;
            }
        }
        let shown = pose.part(Part::Progress);
        if o.progress && shown > 0.0 {
            self.rt.SetTransform(&M::translation(0.0, n.lift(pose, Part::Progress)));
            self.seek_row(song, o.bar, n.bar(), (ox + INSET, ox + OPEN_W - INSET), shown)?;
        }
        let shown = pose.part(Part::Buttons);
        if shown > 0.0 {
            self.buttons(song, o, |a| n.button(a), n.lift(pose, Part::Buttons), shown, 1.0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nowplaying::card::{self, bars, sample, Bar, Pixels, Renderer, Style};
    use crate::nowplaying::marquee;

    fn frames() -> Vec<Frame> {
        let mut all = Vec::new();
        for progress in [true, false] {
            for align in [0.0, 0.5, 1.0] {
                all.push(Frame::new(island::Frame { screen: true, progress, align, up: false }));
            }
        }
        all
    }

    fn on_screen(progress: bool) -> island::Frame {
        island::Frame { screen: true, progress, align: 0.5, up: false }
    }

    fn opts(pose: Pose, progress: bool) -> Opts {
        Opts { pose, frame: on_screen(progress), ..Opts::new(Style::Notch, true, progress, [0.3, 0.8, 0.5]) }
    }

    fn draw(song: &Song, o: &Opts, scale: f32) -> Pixels {
        Renderer::new().unwrap().render("k", song, None, o, scale, bars(0.0, false)).unwrap()
    }

    fn at(p: &Pixels, scale: f32, x: f32, y: f32, channel: usize) -> u8 {
        p.data[(((y * scale) as usize) * p.width as usize + (x * scale) as usize) * 4 + channel]
    }

    #[test]
    fn it_hangs_from_the_top_edge_and_only_grows_down_and_out() {
        for f in frames() {
            let (cw, ch) = f.canvas();
            let closed = f.closed();
            assert_eq!((closed.r - closed.l, closed.b - closed.t), CLOSED);
            for i in 0..=20 {
                let s = f.shape(Pose::even(i as f32 / 20.0));
                assert_eq!(s.t, 0.0, "the top stays on the screen edge");
                assert!(s.l - EAR >= -1e-3 && s.r + EAR <= cw + 1e-3 && s.b + SHADOW <= ch + 1e-3, "{s:?} in {cw}x{ch}");
                assert!(s.l <= closed.l && s.r >= closed.r && s.b >= closed.b, "it only grows");
            }
            let spot = f.spot();
            assert_eq!((spot.t, spot.r - spot.l), (0.0, CLOSED.0 + 2.0 * EAR), "the ears are part of what is placed");
            let (l, t, side, _) = f.cover(Pose::CLOSED);
            assert!(l > closed.l && t + side < closed.b, "the small cover sits in the closed notch");
            let (l, t, side, _) = f.cover(Pose::OPEN);
            assert_eq!((l, t, side), (EAR + COVER.0, COVER.1, COVER.2));
        }
        let off = Frame::new(island::Frame::pill());
        assert_eq!(off.canvas(), (CLOSED.0 + 2.0 * EAR, CLOSED.1 + SHADOW));
        assert_eq!(off.shape(Pose::OPEN), off.closed(), "off screen it never opens");
    }

    #[test]
    fn buttons_and_the_bar_are_hit_only_where_drawn_and_only_when_open() {
        for f in frames() {
            for a in island::ACTIONS {
                let (x, y) = f.button(a);
                assert_eq!(f.hit(x, y, Pose::OPEN), Some(a));
                assert_eq!(f.hit(x, y, Pose::CLOSED), None, "a closed notch has no buttons");
                let open = f.shape(Pose::OPEN);
                assert!(open.contains(x, y + 24.0), "{a:?}'s whole hit area is on the notch");
                // While settling it is hit where it is drawn.
                let pose = Pose { reveal: 0.62, ..Pose::OPEN };
                let lift = f.lift(pose, Part::Buttons);
                assert!(lift < -1.0);
                assert_eq!(f.hit(x, y + lift, pose), Some(a));
            }
            assert_eq!(f.hit(EAR + COVER.0 + 30.0, COVER.1 + 30.0, Pose::OPEN), None, "the cover is not a button");
            if f.f.progress {
                let (l, r, y) = f.bar();
                assert_eq!(f.seek_at(l, y, Pose::OPEN), Some(0.0));
                assert_eq!(f.seek_at(r, y, Pose::OPEN), Some(1.0));
                assert!(f.seek_at((l + r) / 2.0, y + 8.5, Pose::OPEN).is_some());
                assert_eq!(f.seek_at((l + r) / 2.0, y, Pose::CLOSED), None);
                for a in island::ACTIONS {
                    let (bx, by) = f.button(a);
                    assert!(by - 24.0 > y + 9.0, "{a:?} sits clear of the bar");
                    assert_eq!(f.seek_at(bx, by, Pose::OPEN), None);
                }
                assert_eq!(f.along(l - 300.0), 0.0);
                assert_eq!(f.along(r + 300.0), 1.0);
            } else {
                assert_eq!(f.seek_at(f.bar().0 + 20.0, f.bar().2, Pose::OPEN), None);
            }
        }
    }

    #[test]
    fn the_closed_notch_joins_the_screen_edge_with_soft_ears() {
        for scale in [1.0f32, 2.0] {
            let p = card::render(&sample(), None, &Opts::new(Style::Notch, true, true, [0.3, 0.8, 0.5]), scale, 0.4).unwrap();
            let (w, h) = Style::Notch.size();
            assert_eq!((p.width, p.height), ((w * scale).ceil() as u32, (h * scale).ceil() as u32));
            let alpha = |x: f32, y: f32| at(&p, scale, x, y, 3);
            // The ear fills the corner between the screen edge and the body's side, curving in.
            assert!(alpha(EAR - 3.0, 1.0) > 200, "the ear meets the screen edge");
            assert!(alpha(2.0, EAR / 2.0) < 30, "and curves away below it");
            assert!(alpha(EAR + 2.0, 30.0) > 250, "the body is solid");
            assert!(alpha(2.0, CLOSED.1 - 2.0) < 30, "clear beside the body");
            assert!(alpha(w / 2.0, CLOSED.1 + 2.0) > 5 && alpha(w / 2.0, CLOSED.1 + 2.0) < 120, "a soft shadow underneath");
            // Bright title text on black.
            let lit = (60..200).map(|x| at(&p, scale, EAR + x as f32, 15.0, 1)).max().unwrap();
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
                    let (bx, by) = f.button(a);
                    let mut most = 0u8;
                    for y in ((by - 12.0) * scale) as usize..((by + 12.0) * scale) as usize {
                        for x in ((bx - 16.0) * scale) as usize..((bx + 16.0) * scale) as usize {
                            most = most.max(p.data[(y * p.width as usize + x) * 4 + 1]);
                        }
                    }
                    most
                };
                for a in island::ACTIONS {
                    assert!(lit(&sample(), a) > 230, "{a:?} at scale {scale}");
                }
                let no_back = Song { can_previous: false, ..sample() };
                assert!(lit(&no_back, Action::Previous) < 110 && lit(&no_back, Action::Toggle) > 230);
                let no_next = Song { can_next: false, ..sample() };
                assert!(lit(&no_next, Action::Next) < 110 && lit(&no_next, Action::Previous) > 230);
            }
        }
    }

    #[test]
    fn its_bar_thickens_and_shows_a_thumb_under_the_pointer() {
        let scale = 2.0;
        let f = Frame::new(on_screen(true));
        let (l, r, y) = f.bar();
        let end = l + (r - l) * (74.0 / 212.0);
        let mid = (l + end) / 2.0;
        let with = |song: &Song, bar: Bar| draw(song, &Opts { bar, ..opts(Pose::OPEN, true) }, scale);
        let idle = with(&sample(), Bar::default());
        let hover = with(&sample(), Bar { lit: 1.0, held: 0.0 });
        let off = with(&Song { can_seek: false, ..sample() }, Bar { lit: 1.0, held: 1.0 });
        assert!(at(&idle, scale, mid, y, 1) > 150 && at(&idle, scale, end, y - 4.0, 1) < 40);
        assert!(at(&hover, scale, mid, y + 2.8, 1) > 150 && at(&hover, scale, end, y - 4.0, 1) > 200, "thicker with a thumb");
        let dim = at(&off, scale, mid, y, 1);
        assert!(dim < 110 && dim > 40 && at(&off, scale, end, y - 4.0, 1) < 40, "dimmed with no thumb: {dim}");
    }

    #[test]
    fn the_window_never_resizes_and_its_corners_stay_clear() {
        for progress in [true, false] {
            let mut sizes = Vec::new();
            for m in [0.0, 0.3, 0.7, 1.0] {
                let p = draw(&sample(), &opts(Pose::even(m), progress), 1.5);
                sizes.push((p.width, p.height));
                let h = p.height as f32 / 1.5;
                assert_eq!(at(&p, 1.5, 1.0, h - 1.0, 3), 0, "the bottom corner of the window is clear");
                if m == 1.0 {
                    let (bx, by) = Frame::new(on_screen(progress)).button(Action::Toggle);
                    assert_eq!(at(&p, 1.5, bx, by, 3), 255);
                }
            }
            assert!(sizes.windows(2).all(|s| s[0] == s[1]), "{sizes:?}");
        }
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
            let moving = r.render("k", &song, None, &o(t), scale, bars(0.0, false)).unwrap();
            assert_ne!(rest.data, moving.data);
            // The right edge of the title's box fades to clear instead of cutting a letter.
            let line = &lines(&song, &o(0.0))[if pose == Pose::OPEN { 1 } else { 0 }].as_ref().map(|l| l.rect).unwrap();
            let edge = ((line.top + 4.0) as usize..(line.bottom - 4.0) as usize).map(|y| at(&rest, scale, line.right - 0.6, y as f32, 1)).max().unwrap();
            assert!(edge < 60, "{pose:?}: {edge}");
        }
        // Both closed lines slide, each in its own slot.
        let l = lines(&song, &opts(Pose::CLOSED, true));
        assert!(l[0].is_some() && l[3].is_some() && l[1].is_none() && l[2].is_none());
    }

    /// Writes the frames used to review the design to the folder in `HS_SHOTS`.
    #[test]
    #[ignore]
    fn dump_frames() {
        use std::time::{Duration, Instant};
        let Ok(dir) = std::env::var("HS_SHOTS") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, p: &Pixels| std::fs::write(dir.join(format!("{name}.png")), crate::nowplaying::straight_png(p)).unwrap();
        let long = Song { title: "Up All Night (feat. Nicki Minaj) - Extended Club Mix".into(), artist: "Violet Static and the Long Name Orchestra".into(), ..sample() };
        for scale in [1.0f32, 2.0] {
            let s = scale as u32;
            save(&format!("x{s}-preview"), &card::render(&sample(), None, &Opts::new(Style::Notch, true, true, [0.3, 0.8, 0.5]), scale, 0.9).unwrap());
            // Opening and closing as the overlay loop drives it, one frame every 70 ms.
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
            save(&format!("x{s}-open"), &draw(&sample(), &open, scale));
            save(&format!("x{s}-open-noprogress"), &draw(&sample(), &opts(Pose::OPEN, false), scale));
            save(&format!("x{s}-hover-play"), &draw(&sample(), &Opts { glow: [0.0, 0.12, 0.0], size: [1.0, 1.06, 1.0], ..open }, scale));
            save(&format!("x{s}-press-next"), &draw(&sample(), &Opts { glow: [0.0, 0.0, 0.14], size: [1.0, 1.0, 0.86], ..open }, scale));
            save(&format!("x{s}-drag-bar"), &draw(&Song { position: 150.0, ..sample() }, &Opts { bar: Bar { lit: 1.0, held: 1.0 }, ..open }, scale));
            save(&format!("x{s}-dimmed-prev"), &draw(&Song { can_previous: false, can_seek: false, ..sample() }, &open, scale));
            let t = marquee::HOLD + 1.5;
            save(&format!("x{s}-long-closed"), &draw(&long, &Opts { marquee: [t; LINES], ..opts(Pose::CLOSED, true) }, scale));
            save(&format!("x{s}-long-open"), &draw(&long, &Opts { marquee: [t; LINES], ..open }, scale));
            save(&format!("x{s}-left"), &draw(&sample(), &Opts { frame: island::Frame { align: 0.0, ..on_screen(true) }, ..opts(Pose::even(0.5), true) }, scale));
        }
    }
}
