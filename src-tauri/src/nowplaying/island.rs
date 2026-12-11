//! Shape, motion and hit testing of the island: the pill that opens on hover.
//!
//! On screen the window keeps the open size the whole time and the black shape grows inside it,
//! so the window never resizes or jitters.
//!
//! Opening: the pill widens at once, which is the acknowledgement that the pointer arrived; its
//! height follows a moment later. Both land with one tiny overshoot (about 1.5%, two pixels) and
//! never swing back. The cover grows from its small spot into its large one as one object. The
//! title, progress row and buttons fade in one after another and settle into place with the shape.
//! Closing is quicker and plainer: everything shrinks together on a soft curve with no overshoot,
//! and the open layout fades out first. Either way it can turn around midway without a jump.

use std::time::{Duration, Instant};

pub const SMALL: (f32, f32) = (260.0, 40.0);
pub const WIDE: f32 = 360.0;
/// Open layout: side inset, corner radius, and the cover's left, top and side.
pub const INSET: f32 = 28.0;
pub const RADIUS: f32 = 44.0;
pub const COVER: (f32, f32, f32) = (28.0, 25.0, 58.0);
/// Where the title and artist start when there is a cover.
pub const TEXT_X: f32 = 108.0;
pub const PROGRESS_Y: f32 = 118.0;
/// Clear room around the open island inside its window, so the landing overshoot is never cut off.
pub const PAD: f32 = 3.0;

/// How long the cursor may be gone before the island closes, so a slip off the edge is forgiven.
const CLOSE_AFTER: Duration = Duration::from_millis(220);
/// Opening: the height starts this long after the width.
const HEIGHT_LAG: f32 = 0.03;
/// Where the opening curve is within 0.2% of its goal and stops.
const LAND: f32 = 0.31;
const COVER_TIME: f32 = 0.28;
/// The open layout's fade-in runs this long in all, each part starting a little after the last.
const REVEAL_TIME: f32 = 0.33;
/// Closing takes this long. The open layout's fade runs back over `FADE_OUT`, so the buttons are gone
/// in about 65 ms and the title in about 80 ms, before the closed row comes back.
const CLOSE_TIME: f32 = 0.20;
const FADE_OUT: f32 = 0.10;
/// How far each part of the open layout travels with the growing shape as it fades in.
const SETTLE: f32 = 5.0;
const BUTTON_GAP: f32 = 71.0;
const BUTTON_REACH: f32 = 24.0;
/// The progress bar's invisible hit band reaches this far above and below the bar, so the thin bar
/// is easy to catch: 18 points in all.
const SEEK_REACH: f32 = 9.0;
/// And this far past its ends, so the very start and end can be aimed at.
const SEEK_SPILL: f32 = 6.0;
/// Room the time labels take at either end of the progress row.
const TIME_LEFT: f32 = 36.0;
const TIME_RIGHT: f32 = 38.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Previous,
    Toggle,
    Next,
}

pub const ACTIONS: [Action; 3] = [Action::Previous, Action::Toggle, Action::Next];

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The parts of the open layout, in the order they fade in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Title, artist and the large equalizer.
    Text,
    Progress,
    Buttons,
}

impl Part {
    /// When this part starts fading in, as a share of `REVEAL_TIME`. 0.09 of it is about 30 ms.
    fn start(self) -> f32 {
        match self {
            Part::Text => 0.18,
            Part::Progress => 0.27,
            Part::Buttons => 0.36,
        }
    }
}

/// How long each part's fade takes, as a share of `REVEAL_TIME`.
const PART_FADE: f32 = 0.5;

/// How far each piece of the island has come: 0 closed, 1 open.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pose {
    /// The black shape's width and height. They pass 1 by a hair while the island lands.
    pub wide: f32,
    pub tall: f32,
    /// The cover, on its way from its small spot to its large one. Never passes 1.
    pub cover: f32,
    /// Time along the open layout's fade-in, from which each part takes its own share.
    pub reveal: f32,
}

impl Pose {
    pub const CLOSED: Pose = Pose { wide: 0.0, tall: 0.0, cover: 0.0, reveal: 0.0 };
    pub const OPEN: Pose = Pose { wide: 1.0, tall: 1.0, cover: 1.0, reveal: 1.0 };

    /// The same amount for every piece, for previews and tests.
    pub fn even(m: f32) -> Pose {
        Pose { wide: m, tall: m, cover: m, reveal: m }
    }

    /// How far one part of the open layout has faded in.
    pub fn part(&self, part: Part) -> f32 {
        smoothstep((self.reveal - part.start()) / PART_FADE)
    }

    /// How much of the closed row (its title and small equalizer) still shows: it fades as the shape grows
    /// down, and only comes back once the open title has mostly gone, so two titles never stack.
    pub fn closed_row(&self) -> f32 {
        (1.0 - smoothstep(self.tall / 0.45)) * (1.0 - self.part(Part::Text))
    }
}

/// The opening curve: a quick start and a soft landing that passes the goal once by about 1.5% and
/// settles without swinging back. A well-damped spring, stopped at `LAND` where it is within 0.2%.
pub fn spring(t: f32) -> f32 {
    const DAMPING: f32 = 0.8;
    const RATE: f32 = 26.0;
    const PUSH: f32 = 4.0;
    if t <= 0.0 {
        return 0.0;
    }
    if t >= LAND {
        return 1.0;
    }
    let wd = RATE * (1.0 - DAMPING * DAMPING).sqrt();
    let b = (DAMPING * RATE - PUSH) / wd;
    1.0 - (-DAMPING * RATE * t).exp() * ((wd * t).cos() + b * (wd * t).sin())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
}

/// Where the island sits inside its window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The open-size window on screen. Without it the canvas is just the closed pill (clips, preview).
    pub screen: bool,
    pub progress: bool,
    /// 0 grows to the right, 0.5 from the middle, 1 to the left.
    pub align: f32,
    /// Grows upward, for an island near the bottom of the screen.
    pub up: bool,
}

impl Frame {
    /// Just the closed pill.
    pub fn pill() -> Self {
        Self { screen: false, progress: false, align: 0.5, up: false }
    }

    /// The window: the open island plus a little clear room around it.
    pub fn canvas(&self) -> (f32, f32) {
        if !self.screen {
            return SMALL;
        }
        let (w, h) = self.open_size();
        (w + 2.0 * PAD, h + 2.0 * PAD)
    }

    pub fn open_size(&self) -> (f32, f32) {
        (WIDE, if self.progress { 195.0 } else { 157.0 })
    }

    /// The open island's top left corner in the window; the open layout is measured from here.
    pub fn origin(&self) -> (f32, f32) {
        if self.screen {
            (PAD, PAD)
        } else {
            (0.0, 0.0)
        }
    }

    /// The black shape in a given pose.
    pub fn shape(&self, pose: Pose) -> Rect {
        if !self.screen {
            return Rect { l: 0.0, t: 0.0, r: SMALL.0, b: SMALL.1 };
        }
        let (ow, oh) = self.open_size();
        let (cw, ch) = self.canvas();
        let w = lerp(SMALL.0, ow, pose.wide.max(0.0)).min(cw);
        let h = lerp(SMALL.1, oh, pose.tall.max(0.0)).min(ch);
        let l = (PAD + (ow - w) * self.align).clamp(0.0, cw - w);
        let t = (if self.up { PAD + oh - h } else { PAD }).clamp(0.0, ch - h);
        Rect { l, t, r: l + w, b: t + h }
    }

    /// The closed pill, which keeps its spot while the island opens.
    pub fn closed(&self) -> Rect {
        self.shape(Pose::CLOSED)
    }

    /// The cover's left, top, side and corner radius: one object on its way from the closed pill's
    /// small spot to the open layout's large one.
    pub fn cover(&self, pose: Pose) -> (f32, f32, f32, f32) {
        let p = self.closed();
        let (ox, oy) = self.origin();
        let k = if self.screen { pose.cover.clamp(0.0, 1.0) } else { 0.0 };
        let (l, t, side) = COVER;
        (lerp(p.l + 7.0, ox + l, k), lerp(p.t + 7.0, oy + t, k), lerp(26.0, side, k), lerp(8.0, 12.0, k))
    }

    /// Where a part of the open layout sits from its final spot while it fades in: toward the closed
    /// pill, so it travels with the growing shape and settles as the shape lands.
    pub fn lift(&self, pose: Pose, part: Part) -> f32 {
        settle(pose, part, self.up)
    }

    /// A button's centre once the island is open.
    pub fn button(&self, action: Action) -> (f32, f32) {
        let (ox, oy) = self.origin();
        let mid = ox + self.open_size().0 / 2.0;
        let x = match action {
            Action::Previous => mid - BUTTON_GAP,
            Action::Toggle => mid,
            Action::Next => mid + BUTTON_GAP,
        };
        (x, oy + if self.progress { 159.0 } else { 121.0 })
    }

    /// The progress bar's left and right ends and its middle, once the island is open.
    pub fn bar(&self) -> (f32, f32, f32) {
        let (ox, oy) = self.origin();
        (ox + INSET + TIME_LEFT, ox + self.open_size().0 - INSET - TIME_RIGHT, oy + PROGRESS_Y)
    }

    /// How far along the bar a point is, from 0 at its left end to 1 at its right. While dragging
    /// this follows the pointer anywhere, even off the island.
    pub fn along(&self, x: f32) -> f32 {
        let (l, r, _) = self.bar();
        ((x - l) / (r - l)).clamp(0.0, 1.0)
    }

    /// Where on the progress bar a point lands, measured against where the bar is drawn in this
    /// pose, once it is visible enough to aim at.
    pub fn seek_at(&self, x: f32, y: f32, pose: Pose) -> Option<f32> {
        if !self.screen || !self.progress || pose.part(Part::Progress) < 0.3 || !self.shape(pose).contains(x, y) {
            return None;
        }
        let (l, r, mid) = self.bar();
        bar_at((l, r, mid + self.lift(pose, Part::Progress)), x, y)
    }

    /// The button under a point of the canvas, measured against where the buttons are drawn in this
    /// pose, once they are visible enough to aim at.
    pub fn hit(&self, x: f32, y: f32, pose: Pose) -> Option<Action> {
        if !self.screen || pose.part(Part::Buttons) < 0.3 || !self.shape(pose).contains(x, y) {
            return None;
        }
        button_at(x, y - self.lift(pose, Part::Buttons), |a| self.button(a))
    }
}

/// The button whose round hit area holds a point, given where each button's centre is. Shared by
/// every style that opens into the player.
pub fn button_at(x: f32, y: f32, centre: impl Fn(Action) -> (f32, f32)) -> Option<Action> {
    ACTIONS.into_iter().find(|a| {
        let (cx, cy) = centre(*a);
        (x - cx).hypot(y - cy) <= BUTTON_REACH
    })
}

/// How far along a progress bar, from `l` to `r` with its middle at `mid`, a point lands, when it is
/// inside the bar's generous hit band. Shared by every style that opens into the player.
pub fn bar_at((l, r, mid): (f32, f32, f32), x: f32, y: f32) -> Option<f32> {
    ((y - mid).abs() <= SEEK_REACH && x >= l - SEEK_SPILL && x <= r + SEEK_SPILL).then(|| ((x - l) / (r - l)).clamp(0.0, 1.0))
}

/// How far a part travels with the growing shape while it fades in.
pub fn settle(pose: Pose, part: Part, up: bool) -> f32 {
    (1.0 - pose.part(part)) * SETTLE * if up { 1.0 } else { -1.0 }
}

/// A soft ease-out: moves from the first frame at an even pace, then lands with a long gentle
/// finish. CSS `cubic-bezier(0.25, 0.5, 0.3, 1)`; never faster than 2.4 times its average pace.
pub fn curve(x: f32) -> f32 {
    const X1: f32 = 0.25;
    const Y1: f32 = 0.5;
    const X2: f32 = 0.3;
    const Y2: f32 = 1.0;
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bez = |a: f32, b: f32, t: f32| 3.0 * a * (1.0 - t) * (1.0 - t) * t + 3.0 * b * (1.0 - t) * t * t + t * t * t;
    // Find the curve's own parameter for x by halving, which always lands, then read off y.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if bez(X1, X2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez(Y1, Y2, (lo + hi) / 2.0).clamp(0.0, 1.0)
}

/// The time share along `curve` that gives `y`.
fn curve_inverse(y: f32) -> f32 {
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if curve(mid) < y {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// A value between 0 and 1 that eases toward its goal. Turning around midway carries on from
/// exactly where it is, so it never jumps.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tween {
    /// Heading for 1 or for 0.
    up: bool,
    /// How far along the current trip, by time.
    along: f32,
    value: f32,
}

impl Tween {
    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn moving(&self) -> bool {
        self.value != if self.up { 1.0 } else { 0.0 }
    }

    /// Moves `dt` seconds toward `up`, taking `rise` seconds to go all the way up and `fall` to go down.
    pub fn step(&mut self, up: bool, dt: f32, rise: f32, fall: f32) {
        if up != self.up {
            self.up = up;
            let left = if up { self.value } else { 1.0 - self.value };
            self.along = curve_inverse(left);
        }
        let time = if up { rise } else { fall };
        self.along = (self.along + dt.max(0.0) / time.max(1e-3)).min(1.0);
        let done = curve(self.along);
        self.value = if self.along >= 1.0 {
            if up { 1.0 } else { 0.0 }
        } else if up {
            done
        } else {
            1.0 - done
        };
    }

    /// Jumps straight to the end.
    pub fn set(&mut self, up: bool) {
        *self = Self { up, along: 1.0, value: if up { 1.0 } else { 0.0 } };
    }
}

/// How a shape opens and closes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Feel {
    /// The island: width first, then height, landing with one tiny overshoot.
    #[default]
    Spring,
    /// Everything together on `curve`: `EASE_OPEN` to open and `EASE_CLOSE` to close, never passing
    /// its goal. For the notch and the glass card, which grow out of a fixed edge or corner.
    Ease,
}

/// How long an eased shape takes to open and to close.
pub const EASE_OPEN: f32 = 0.28;
pub const EASE_CLOSE: f32 = 0.24;

#[derive(Default)]
pub struct Motion {
    pub pose: Pose,
    pub open: bool,
    pub feel: Feel,
    left_at: Option<Instant>,
    /// Which way the current trip goes, the pose it started from and how long it has run.
    heading: bool,
    from: Pose,
    trip: f32,
}

impl Motion {
    /// `inside` is whether the cursor is over the visible island. Opens at once, closes after a short grace.
    pub fn step(&mut self, inside: bool, now: Instant, dt: f32) {
        if inside {
            self.open = true;
            self.left_at = None;
        } else if self.open && now.duration_since(*self.left_at.get_or_insert(now)) >= CLOSE_AFTER {
            self.open = false;
            self.left_at = None;
        }
        if self.open != self.heading {
            // Turning around carries on from exactly where everything is.
            self.heading = self.open;
            self.from = self.pose;
            self.trip = 0.0;
        }
        let dt = dt.max(0.0);
        self.trip += dt;
        self.pose = if self.heading { self.opening(dt) } else { self.closing(dt) };
    }

    fn opening(&self, dt: f32) -> Pose {
        let reveal = (self.pose.reveal + dt / REVEAL_TIME).min(1.0);
        let t = self.trip;
        let f = self.from;
        if self.feel == Feel::Ease {
            let k = curve(t / EASE_OPEN);
            if k >= 1.0 && reveal >= 1.0 {
                return Pose::OPEN;
            }
            return Pose { wide: lerp(f.wide, 1.0, k), tall: lerp(f.tall, 1.0, k), cover: lerp(f.cover, 1.0, k), reveal };
        }
        if t >= HEIGHT_LAG + LAND && reveal >= 1.0 {
            return Pose::OPEN;
        }
        Pose {
            wide: lerp(f.wide, 1.0, spring(t)),
            tall: lerp(f.tall, 1.0, spring(t - HEIGHT_LAG)),
            cover: lerp(f.cover, 1.0, curve((t - HEIGHT_LAG) / COVER_TIME)),
            reveal,
        }
    }

    fn closing(&self, dt: f32) -> Pose {
        let reveal = (self.pose.reveal - dt / FADE_OUT).max(0.0);
        let k = curve(self.trip / if self.feel == Feel::Ease { EASE_CLOSE } else { CLOSE_TIME });
        if k >= 1.0 && reveal <= 0.0 {
            return Pose::CLOSED;
        }
        let f = self.from;
        Pose { wide: lerp(f.wide, 0.0, k), tall: lerp(f.tall, 0.0, k), cover: lerp(f.cover, 0.0, k), reveal }
    }

    pub fn moving(&self) -> bool {
        self.pose != if self.heading { Pose::OPEN } else { Pose::CLOSED }
    }

    /// Back to closed and at rest, keeping how it moves.
    pub fn reset(&mut self) {
        *self = Self { feel: self.feel, ..Self::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames() -> Vec<Frame> {
        let mut all = Vec::new();
        for progress in [true, false] {
            for up in [true, false] {
                for align in [0.0, 0.5, 1.0] {
                    all.push(Frame { screen: true, progress, align, up });
                }
            }
        }
        all
    }

    #[test]
    fn buttons_are_hit_only_on_their_own_spot_and_only_when_open() {
        for f in frames() {
            for a in ACTIONS {
                let (x, y) = f.button(a);
                assert_eq!(f.hit(x, y, Pose::OPEN), Some(a));
                assert_eq!(f.hit(x, y, Pose::CLOSED), None, "a closed island has no buttons");
                let open = f.shape(Pose::OPEN);
                assert!(open.contains(x, y - BUTTON_REACH) && open.contains(x, y + BUTTON_REACH));
            }
            let (ox, oy) = f.origin();
            let (cl, ct, side) = COVER;
            assert_eq!(f.hit(ox + cl + side / 2.0, oy + ct + side / 2.0, Pose::OPEN), None, "the cover is not a button");
            assert_eq!(f.hit(ox + f.open_size().0 / 2.0, oy + PROGRESS_Y - 30.0, Pose::OPEN), None);
            // The bar's hit band and the buttons never overlap.
            if f.progress {
                let (l, r, y) = f.bar();
                for a in ACTIONS {
                    let (bx, by) = f.button(a);
                    assert!(by - BUTTON_REACH > y + SEEK_REACH, "{a:?} sits clear of the bar");
                    assert_eq!(f.seek_at(bx, by, Pose::OPEN), None);
                }
                assert_eq!(f.hit((l + r) / 2.0, y, Pose::OPEN), None);
            }
        }
    }

    #[test]
    fn while_the_buttons_settle_they_are_hit_where_they_are_drawn() {
        for f in frames() {
            let pose = Pose { reveal: 0.62, ..Pose::OPEN };
            let lift = f.lift(pose, Part::Buttons);
            assert!(lift.abs() > 1.0, "still travelling: {lift}");
            for a in ACTIONS {
                let (x, y) = f.button(a);
                assert_eq!(f.hit(x, y + lift, pose), Some(a));
                assert_eq!(f.hit(x, y + lift + 2.0 * BUTTON_REACH, pose), None);
            }
            assert_eq!(f.hit(f.button(Action::Toggle).0, f.button(Action::Toggle).1, Pose { reveal: 0.3, ..Pose::OPEN }), None, "not yet visible enough to aim at");
        }
    }

    #[test]
    fn the_closed_pill_never_moves_and_the_shape_stays_in_the_window() {
        for f in frames() {
            let (cw, ch) = f.canvas();
            let (ow, oh) = f.open_size();
            assert_eq!((cw, ch), (ow + 2.0 * PAD, oh + 2.0 * PAD));
            let closed = f.closed();
            assert_eq!((closed.r - closed.l, closed.b - closed.t), SMALL);
            for i in 0..=21 {
                // Up to the landing overshoot and a little past it.
                let s = f.shape(Pose::even(i as f32 / 20.0));
                assert!(s.l >= 0.0 && s.t >= 0.0 && s.r <= cw + 1e-3 && s.b <= ch + 1e-3, "{s:?} in {cw}x{ch}");
                assert!(s.l <= closed.l && s.r >= closed.r && s.t <= closed.t && s.b >= closed.b, "it only grows");
            }
            assert_eq!(f.shape(Pose::OPEN), Rect { l: PAD, t: PAD, r: PAD + ow, b: PAD + oh });
            let over = f.shape(Pose { wide: 1.02, tall: 1.02, ..Pose::OPEN });
            assert!(over.r - over.l > ow && over.b - over.t > oh, "the landing overshoot has room to show");
            // The cover starts on the closed pill and ends on the open layout.
            let (l, t, side, _) = f.cover(Pose::CLOSED);
            assert_eq!((l, t, side), (closed.l + 7.0, closed.t + 7.0, 26.0));
            let (l, t, side, _) = f.cover(Pose::OPEN);
            assert_eq!((l, t, side), (PAD + COVER.0, PAD + COVER.1, COVER.2));
        }
        assert_eq!(Frame::pill().canvas(), SMALL);
        assert_eq!(Frame::pill().shape(Pose::OPEN), Frame::pill().closed());
        assert_eq!(Frame::pill().cover(Pose::OPEN), Frame::pill().cover(Pose::CLOSED));
    }

    #[test]
    fn the_curve_is_smooth_and_never_overshoots() {
        assert_eq!((curve(0.0), curve(1.0)), (0.0, 1.0));
        let mut last = 0.0;
        let mut biggest = 0.0f32;
        for i in 1..=1000 {
            let y = curve(i as f32 / 1000.0);
            assert!(y >= last && y <= 1.0);
            biggest = biggest.max(y - last);
            last = y;
        }
        assert!(biggest < 0.0025, "no sudden steps: {biggest}");
        for y in [0.1, 0.5, 0.9] {
            assert!((curve(curve_inverse(y)) - y).abs() < 1e-3);
        }
    }

    #[test]
    fn the_opening_curve_starts_quick_and_lands_with_one_tiny_overshoot() {
        assert_eq!((spring(0.0), spring(LAND)), (0.0, 1.0));
        assert!(spring(0.004) > 0.01, "it answers in the first frame");
        let ms = |i: usize| i as f32 / 1000.0;
        let ys: Vec<f32> = (0..=400).map(|i| spring(ms(i))).collect();
        let fastest = ys.windows(2).map(|w| (w[1] - w[0]).abs() * 1000.0).fold(0.0, f32::max);
        assert!(fastest < 12.0, "never faster than 12 widths a second: {fastest}");
        let (peak_at, peak) = ys.iter().enumerate().fold((0, 0.0f32), |b, (i, y)| if *y > b.1 { (i, *y) } else { b });
        assert!(peak > 1.01 && peak < 1.02, "one small overshoot: {peak}");
        assert!(ys[..peak_at].windows(2).all(|w| w[1] >= w[0]), "straight up to the peak");
        // After the peak it only comes down to rest; any swing back is far below a pixel.
        assert!(ys[peak_at..].iter().all(|y| *y > 0.9995 && *y <= peak));
        let before_stop = spring(LAND - 0.001);
        assert!((before_stop - 1.0).abs() < 0.002, "stops without a visible snap: {before_stop}");
    }

    fn open_for(m: &mut Motion, start: Instant, frame_ms: u64, frames: u64) -> Vec<Pose> {
        (1..=frames)
            .map(|i| {
                m.step(true, start + Duration::from_millis(i * frame_ms), frame_ms as f32 / 1000.0);
                m.pose
            })
            .collect()
    }

    #[test]
    fn it_opens_width_first_then_height_and_the_layout_follows_in_turn() {
        let mut m = Motion::default();
        let start = Instant::now();
        let poses = open_for(&mut m, start, 4, 120);
        let at = |ms: usize| poses[ms / 4 - 1];
        assert!(at(4).wide > 0.01, "the first frame already moves: {:?}", at(4));
        assert!(at(20).wide > at(20).tall + 0.05, "the width leads: {:?}", at(20));
        assert!(at(120).tall > 0.75, "most of the way open soon: {:?}", at(120));
        let settled = poses.iter().position(|p| *p == Pose::OPEN).map(|i| (i + 1) * 4);
        assert!(settled.is_some_and(|t| (330..=360).contains(&t)), "settled after {settled:?} ms");
        for w in poses.windows(2) {
            let (a, b) = (w[0], w[1]);
            assert!((b.wide - a.wide).abs() < 0.05 && (b.tall - a.tall).abs() < 0.05, "no frame jumps: {a:?} then {b:?}");
            assert!(b.cover >= a.cover && b.cover <= 1.0 && b.reveal >= a.reveal);
        }
        let most = poses.iter().fold(0.0f32, |x, p| x.max(p.wide).max(p.tall));
        assert!(most > 1.005 && most < 1.02, "one barely visible overshoot: {most}");
        // Each part fades in after the one before, about 30 ms apart, and all are in before the shape lands.
        let done = |part: Part| poses.iter().position(|p| p.part(part) >= 1.0).map(|i| (i + 1) * 4).unwrap();
        let begun = |part: Part| poses.iter().position(|p| p.part(part) > 0.0).map(|i| (i + 1) * 4).unwrap();
        assert!(begun(Part::Text) < begun(Part::Progress) && begun(Part::Progress) < begun(Part::Buttons));
        assert!((20..=40).contains(&(begun(Part::Buttons) - begun(Part::Progress))));
        assert!(done(Part::Buttons) <= settled.unwrap());
        assert!(!m.moving());
    }

    #[test]
    fn it_closes_quicker_without_overshoot_after_a_grace() {
        let mut m = Motion::default();
        let start = Instant::now();
        open_for(&mut m, start, 4, 100);
        let at = start + Duration::from_millis(400);
        m.step(false, at, 0.016);
        assert_eq!(m.pose, Pose::OPEN, "a short slip off the edge does not close it");
        m.step(true, at + Duration::from_millis(100), 0.016);
        let mut last = m.pose;
        let mut closed_at = None;
        let mut buttons_gone = None;
        // The frame on which closing began.
        let mut began = None;
        let mut t = at + Duration::from_millis(116);
        for i in 1..=150u64 {
            t += Duration::from_millis(4);
            m.step(false, t, 0.004);
            let p = m.pose;
            if m.open {
                assert_eq!(p, Pose::OPEN, "nothing moves during the grace");
                continue;
            }
            let first = *began.get_or_insert(i);
            // Milliseconds since closing began, counting this frame.
            let since = (i + 1 - first) * 4;
            assert!(p.wide <= last.wide && p.tall <= last.tall && p.cover <= last.cover && p.wide >= 0.0, "straight down: {last:?} then {p:?}");
            assert!(last.wide - p.wide < 0.05 && last.tall - p.tall < 0.05, "no frame jumps: {last:?} then {p:?}");
            assert!(p.part(Part::Text).min(p.closed_row()) < 0.3, "the two titles never stack: {p:?}");
            if p.part(Part::Buttons) == 0.0 && buttons_gone.is_none() {
                buttons_gone = Some(since);
            }
            if p == Pose::CLOSED && closed_at.is_none() {
                closed_at = Some(since);
            }
            last = p;
        }
        let grace = began.map(|i| (i - 1) * 4);
        assert!(grace.is_some_and(|g| (216..=228).contains(&g)), "a grace of about 220 ms: {grace:?}");
        assert!(buttons_gone.is_some_and(|t| t <= 100), "the layout leaves first: {buttons_gone:?}");
        assert!(closed_at.is_some_and(|t| (190..=240).contains(&t)), "closed after {closed_at:?} ms");
        assert_eq!((m.open, m.pose, m.moving()), (false, Pose::CLOSED, false));
    }

    #[test]
    fn turning_around_midway_does_not_jump() {
        let mut m = Motion::default();
        let start = Instant::now();
        open_for(&mut m, start, 4, 15);
        let before = m.pose;
        assert!(before.wide > 0.3 && before.wide < 0.95, "{before:?}");
        // Leave and stay away past the grace, then come back halfway through closing.
        let mut t = start + Duration::from_millis(60);
        let mut last = before;
        for _ in 0..90 {
            t += Duration::from_millis(4);
            m.step(false, t, 0.004);
            assert!((m.pose.wide - last.wide).abs() < 0.05 && (m.pose.tall - last.tall).abs() < 0.05, "{last:?} then {:?}", m.pose);
            last = m.pose;
        }
        assert!(!m.open && last.wide < before.wide);
        for _ in 0..10 {
            t += Duration::from_millis(4);
            m.step(true, t, 0.004);
            assert!((m.pose.wide - last.wide).abs() < 0.05 && (m.pose.tall - last.tall).abs() < 0.05, "{last:?} then {:?}", m.pose);
            last = m.pose;
        }
        assert!(m.open && m.pose.wide > before.wide * 0.5);
    }

    #[test]
    fn the_eased_feel_opens_in_280_ms_and_closes_in_240_without_passing_its_goal() {
        let mut m = Motion { feel: Feel::Ease, ..Motion::default() };
        let start = Instant::now();
        let poses = open_for(&mut m, start, 4, 100);
        let settled = poses.iter().position(|p| *p == Pose::OPEN).map(|i| (i + 1) * 4);
        assert!(settled.is_some_and(|t| (276..=340).contains(&t)), "settled after {settled:?} ms");
        assert!(poses[0].wide > 0.005, "the first frame already moves");
        for w in poses.windows(2) {
            let (a, b) = (w[0], w[1]);
            assert!(b.wide >= a.wide && b.tall >= a.tall && b.wide <= 1.0 && b.tall <= 1.0, "straight up, no overshoot: {a:?} then {b:?}");
            assert!(b.wide - a.wide < 0.05, "no frame jumps: {a:?} then {b:?}");
            assert_eq!(a.wide, a.tall, "width and height move together");
        }
        let shape_at = poses.iter().position(|p| p.wide >= 1.0).map(|i| (i + 1) * 4).unwrap();
        assert!((276..=284).contains(&shape_at), "the shape lands at {shape_at} ms");
        // Closing: after the grace, down in about 240 ms.
        let mut t = start + Duration::from_millis(400);
        let mut closed_at = None;
        let mut began = None;
        for i in 1..=200u64 {
            t += Duration::from_millis(4);
            m.step(false, t, 0.004);
            if m.open {
                continue;
            }
            let first = *began.get_or_insert(i);
            if m.pose == Pose::CLOSED && closed_at.is_none() {
                closed_at = Some((i + 1 - first) * 4);
            }
        }
        assert!(closed_at.is_some_and(|t| (236..=248).contains(&t)), "closed after {closed_at:?} ms");
        m.reset();
        assert_eq!(m.feel, Feel::Ease, "a reset keeps how it moves");
    }

    #[test]
    fn tweens_turn_around_without_a_jump() {
        let (rise, fall) = (0.28, 0.24);
        let mut t = Tween::default();
        for _ in 0..20 {
            t.step(true, 0.005, rise, fall);
        }
        let before = t.value();
        assert!(before > 0.2 && before < 0.9);
        t.step(false, 0.0, rise, fall);
        assert!((t.value() - before).abs() < 1e-3, "{} then {}", before, t.value());
        t.step(false, 0.005, rise, fall);
        assert!(t.value() < before && before - t.value() < 0.05);
        t.step(true, 0.0, rise, fall);
        let back = t.value();
        t.step(true, 0.005, rise, fall);
        assert!(t.value() > back && t.value() - back < 0.045);
    }

    #[test]
    fn the_progress_bar_is_easy_to_hit_and_follows_where_it_is_drawn() {
        let f = Frame { screen: true, progress: true, align: 0.5, up: false };
        let (l, r, y) = f.bar();
        assert!(r - l > 200.0);
        // Its ends and middle, across a band about 18 points tall around the 4-point bar.
        assert_eq!(f.seek_at(l, y, Pose::OPEN), Some(0.0));
        assert_eq!(f.seek_at(r, y, Pose::OPEN), Some(1.0));
        assert!((f.seek_at((l + r) / 2.0, y + 8.5, Pose::OPEN).unwrap() - 0.5).abs() < 1e-4);
        assert!(f.seek_at((l + r) / 2.0, y - 8.5, Pose::OPEN).is_some());
        assert_eq!(f.seek_at((l + r) / 2.0, y + 10.0, Pose::OPEN), None);
        assert_eq!(f.seek_at(l - 4.0, y, Pose::OPEN), Some(0.0), "a little past the end still counts");
        assert_eq!(f.seek_at(l - 20.0, y, Pose::OPEN), None, "the time label is not the bar");
        // Dragging follows the pointer anywhere, kept to the bar's ends.
        assert_eq!(f.along(l - 300.0), 0.0);
        assert_eq!(f.along(r + 300.0), 1.0);
        // While opening it is hit where it is drawn, and not before it can be seen.
        assert_eq!(f.seek_at((l + r) / 2.0, y, Pose { reveal: 0.3, ..Pose::OPEN }), None);
        for reveal in [0.5, 0.6, 0.7] {
            let pose = Pose { reveal, ..Pose::OPEN };
            let lift = f.lift(pose, Part::Progress);
            assert!(lift.abs() > 0.25, "{lift}");
            assert!(f.seek_at((l + r) / 2.0, y + lift + 8.5, pose).is_some());
            // Inside the band where the bar ends up, but not where it is now.
            assert_eq!(f.seek_at((l + r) / 2.0, y - lift.signum() * 8.8, pose), None);
        }
        // Without a bar, or closed, there is nothing to hit.
        assert_eq!(Frame { progress: false, ..f }.seek_at((l + r) / 2.0, y, Pose::OPEN), None);
        assert_eq!(f.seek_at((l + r) / 2.0, y, Pose::CLOSED), None);
    }
}
