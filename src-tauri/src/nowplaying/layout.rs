//! The on-screen overlay's shape for each style, for hover, clicks, seeking and placement.
//!
//! Every style is placed the same way (`island::Frame`: on screen or not, progress bar or not,
//! which way it grows), and each answers the same questions about its own shape. The styles that
//! open into a player on hover keep their window at the open size the whole time and grow inside it.

use super::card::Style;
use super::island::{self, Action, Feel, Pose, Rect};
use super::glass;
use super::notch;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub style: Style,
    pub frame: island::Frame,
}

impl Layout {
    pub fn new(style: Style, frame: island::Frame) -> Self {
        Self { style, frame }
    }

    /// Whether the style opens into a player when hovered on screen.
    pub fn hovers(style: Style) -> bool {
        match style {
            Style::Pill | Style::Notch => true,
            // Card: Kyrie
            Style::Card => true,
        }
    }

    /// How the style opens and closes.
    pub fn feel(style: Style) -> Feel {
        match style {
            Style::Pill => Feel::Spring,
            _ => Feel::Ease,
        }
    }

    /// The whole canvas: the open-size window on screen, the closed overlay elsewhere.
    pub fn canvas(&self) -> (f32, f32) {
        match self.style {
            Style::Pill => self.frame.canvas(),
            Style::Notch => notch::Frame::new(self.frame).canvas(),
            // Card: Kyrie
            Style::Card => glass::Frame::new(self.frame).canvas(),
        }
    }

    /// The closed shape, which keeps its spot while the overlay opens.
    pub fn closed(&self) -> Rect {
        self.shape(Pose::CLOSED)
    }

    /// Everything the closed overlay draws, which is what gets placed on the screen: the closed
    /// shape, and for the notch its ears too.
    pub fn spot(&self) -> Rect {
        match self.style {
            Style::Notch => notch::Frame::new(self.frame).spot(),
            _ => self.closed(),
        }
    }

    /// The visible shape in a pose. The pointer is over the overlay when it is inside this.
    pub fn shape(&self, pose: Pose) -> Rect {
        match self.style {
            Style::Pill => self.frame.shape(pose),
            Style::Notch => notch::Frame::new(self.frame).shape(pose),
            // Card: Kyrie
            Style::Card => glass::Frame::new(self.frame).shape(pose),
        }
    }

    /// The button under a point, once the buttons are visible enough to aim at.
    pub fn hit(&self, x: f32, y: f32, pose: Pose) -> Option<Action> {
        match self.style {
            Style::Pill => self.frame.hit(x, y, pose),
            Style::Notch => notch::Frame::new(self.frame).hit(x, y, pose),
            // Card: Kyrie
            Style::Card => glass::Frame::new(self.frame).hit(x, y, pose),
        }
    }

    /// Where on the progress bar a point lands, once the bar is visible enough to aim at.
    pub fn seek_at(&self, x: f32, y: f32, pose: Pose) -> Option<f32> {
        match self.style {
            Style::Pill => self.frame.seek_at(x, y, pose),
            Style::Notch => notch::Frame::new(self.frame).seek_at(x, y, pose),
            // Card: Kyrie
            Style::Card => glass::Frame::new(self.frame).seek_at(x, y, pose),
        }
    }

    /// How far along the bar a point is, from 0 to 1, wherever the pointer is while dragging.
    pub fn along(&self, x: f32) -> f32 {
        match self.style {
            Style::Pill => self.frame.along(x),
            Style::Notch => notch::Frame::new(self.frame).along(x),
            // Card: Kyrie
            Style::Card => glass::Frame::new(self.frame).along(x),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_that_open_keep_their_closed_spot_inside_the_open_window() {
        for style in [Style::Pill, Style::Notch, Style::Card] {
            for progress in [true, false] {
                for align in [0.0, 0.5, 1.0] {
                    let up = style == Style::Pill && align == 0.5;
                    let l = Layout::new(style, island::Frame { screen: true, progress, align, up });
                    let (w, h) = l.canvas();
                    let spot = l.spot();
                    assert!(spot.l >= 0.0 && spot.t >= 0.0 && spot.r <= w + 1e-3 && spot.b <= h + 1e-3, "{style:?}: {spot:?} in {w}x{h}");
                    let closed = l.closed();
                    let open = l.shape(Pose::OPEN);
                    assert!(open.l <= closed.l && open.r >= closed.r && open.t <= closed.t && open.b >= closed.b, "{style:?} only grows");
                    if Layout::hovers(style) {
                        assert!(open.r - open.l > closed.r - closed.l && open.b - open.t > closed.b - closed.t, "{style:?} opens");
                    }
                }
            }
        }
    }
}
