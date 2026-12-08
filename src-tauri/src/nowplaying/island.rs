//! Shape, motion and hit testing of the island: the pill that opens on hover.
//!
//! On screen the window keeps the open size the whole time and the black shape grows inside it,
//! so the window never resizes or jitters. The closed row fades out and the open layout fades in
//! at its final spot. Every motion follows a soft ease-out curve that cannot overshoot, and can turn
//! around midway without a jump.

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

/// How long the cursor may be gone before the island closes, so a slip off the edge is forgiven.
const CLOSE_AFTER: Duration = Duration::from_millis(220);
/// How long opening and closing take.
const OPEN_TIME: f32 = 0.28;
const CLOSE_TIME: f32 = 0.24;
const BUTTON_GAP: f32 = 71.0;
const BUTTON_REACH: f32 = 24.0;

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

    pub fn canvas(&self) -> (f32, f32) {
        if !self.screen {
            return SMALL;
        }
        (WIDE, if self.progress { 195.0 } else { 157.0 })
    }

    /// The black shape at `morph` (0 closed, 1 open).
    pub fn shape(&self, morph: f32) -> Rect {
        let (cw, ch) = self.canvas();
        let m = if self.screen { morph.clamp(0.0, 1.0) } else { 0.0 };
        let (w, h) = (lerp(SMALL.0, cw, m), lerp(SMALL.1, ch, m));
        let l = (cw - w) * self.align;
        let t = if self.up { ch - h } else { 0.0 };
        Rect { l, t, r: l + w, b: t + h }
    }

    /// The closed pill, which keeps its spot while the island opens.
    pub fn closed(&self) -> Rect {
        self.shape(0.0)
    }

    pub fn button(&self, action: Action) -> (f32, f32) {
        let mid = self.canvas().0 / 2.0;
        let x = match action {
            Action::Previous => mid - BUTTON_GAP,
            Action::Toggle => mid,
            Action::Next => mid + BUTTON_GAP,
        };
        (x, if self.progress { 159.0 } else { 121.0 })
    }

    /// The button under a point of the canvas, if the island is open there.
    pub fn hit(&self, x: f32, y: f32, morph: f32) -> Option<Action> {
        if !self.screen || morph < 0.5 || !self.shape(morph).contains(x, y) {
            return None;
        }
        ACTIONS.into_iter().find(|a| {
            let (cx, cy) = self.button(*a);
            (x - cx).hypot(y - cy) <= BUTTON_REACH
        })
    }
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

#[derive(Default)]
pub struct Motion {
    pub morph: f32,
    pub open: bool,
    left_at: Option<Instant>,
    tween: Tween,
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
        self.tween.step(self.open, dt, OPEN_TIME, CLOSE_TIME);
        self.morph = self.tween.value();
    }

    pub fn moving(&self) -> bool {
        self.tween.moving()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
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
                assert_eq!(f.hit(x, y, 1.0), Some(a));
                assert_eq!(f.hit(x, y, 0.0), None, "a closed island has no buttons");
                assert!(f.shape(1.0).contains(x, y - BUTTON_REACH) && f.shape(1.0).contains(x, y + BUTTON_REACH));
            }
            let (cl, ct, side) = COVER;
            assert_eq!(f.hit(cl + side / 2.0, ct + side / 2.0, 1.0), None, "the cover is not a button");
            assert_eq!(f.hit(f.canvas().0 / 2.0, PROGRESS_Y - 30.0, 1.0), None);
        }
    }

    #[test]
    fn the_closed_pill_never_moves_and_the_shape_stays_in_the_window() {
        for f in frames() {
            let (cw, ch) = f.canvas();
            let closed = f.closed();
            assert_eq!((closed.r - closed.l, closed.b - closed.t), SMALL);
            for i in 0..=20 {
                let s = f.shape(i as f32 / 20.0);
                assert!(s.l >= 0.0 && s.t >= 0.0 && s.r <= cw + 1e-3 && s.b <= ch + 1e-3);
                assert!(s.l <= closed.l && s.r >= closed.r && s.t <= closed.t && s.b >= closed.b, "it only grows");
            }
            assert_eq!(f.shape(1.0), Rect { l: 0.0, t: 0.0, r: cw, b: ch });
        }
        assert_eq!(Frame::pill().canvas(), SMALL);
        assert_eq!(Frame::pill().shape(1.0), Frame::pill().closed());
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
    fn it_opens_from_the_first_frame_without_overshoot_and_closes_after_a_grace() {
        let mut m = Motion::default();
        let start = Instant::now();
        let mut at = start;
        let mut last = 0.0;
        let mut settled = None;
        let frame = 5;
        for i in 1..=100 {
            at = start + Duration::from_millis(i * frame);
            m.step(true, at, frame as f32 / 1000.0);
            assert!(m.morph >= last && m.morph <= 1.0, "no bounce: {} after {}", m.morph, last);
            assert!(m.morph - last < 0.045, "no frame jumps: {} after {}", m.morph, last);
            if i == 1 {
                assert!(m.morph > 0.02, "the first frame already moves: {}", m.morph);
            }
            if !m.moving() && settled.is_none() {
                settled = Some(i * frame);
            }
            last = m.morph;
        }
        assert!(settled.is_some_and(|t| (250..=320).contains(&t)), "settled after {settled:?} ms");
        m.step(false, at + Duration::from_millis(16), 0.016);
        assert_eq!(m.morph, 1.0, "a short slip off the edge does not close it");
        m.step(true, at + Duration::from_millis(100), 0.016);
        for i in 1..=140 {
            m.step(false, at + Duration::from_millis(200 + i * frame), frame as f32 / 1000.0);
            assert!(m.morph <= last && m.morph >= 0.0);
            last = m.morph;
        }
        assert_eq!((m.open, m.morph, m.moving()), (false, 0.0, false));
    }

    #[test]
    fn turning_around_midway_does_not_jump() {
        let mut t = Tween::default();
        for _ in 0..20 {
            t.step(true, 0.005, OPEN_TIME, CLOSE_TIME);
        }
        let before = t.value();
        assert!(before > 0.2 && before < 0.9);
        t.step(false, 0.0, OPEN_TIME, CLOSE_TIME);
        assert!((t.value() - before).abs() < 1e-3, "{} then {}", before, t.value());
        t.step(false, 0.005, OPEN_TIME, CLOSE_TIME);
        assert!(t.value() < before && before - t.value() < 0.05);
        t.step(true, 0.0, OPEN_TIME, CLOSE_TIME);
        let back = t.value();
        t.step(true, 0.005, OPEN_TIME, CLOSE_TIME);
        assert!(t.value() > back && t.value() - back < 0.045);
    }
}
