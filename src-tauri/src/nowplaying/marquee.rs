//! A title too long for its box slides sideways, Apple-style: it rests at its start so the first
//! letters can be read, glides left at a calm, even pace, and loops seamlessly, with the next copy
//! following after a gap. Its edges fade to clear instead of being cut, the left one only once it
//! moves. Text that fits stays still.

use std::time::Instant;

/// How long the text rests at its start before each glide, in seconds.
pub const HOLD: f32 = 1.5;
/// The glide's even pace, in points a second.
pub const SPEED: f32 = 30.0;
/// The glide eases up to speed and back down to rest over this long, so it never lurches.
pub const RAMP: f32 = 0.3;
/// Room between the end of the text and the start of its next copy, in points.
pub const GAP: f32 = 40.0;

/// How far the text has slid left, in points, `t` seconds after it was first shown. `width` is
/// how wide the text is; one loop moves it by `width + GAP`, which puts the next copy exactly on
/// the start.
pub fn offset(t: f32, width: f32) -> f32 {
    let travel = width + GAP;
    let glide = travel / SPEED + RAMP;
    let u = t.max(0.0) % (HOLD + glide);
    if u < HOLD {
        return 0.0;
    }
    let g = u - HOLD;
    let s = if g < RAMP {
        SPEED * g * g / (2.0 * RAMP)
    } else if g < glide - RAMP {
        SPEED * RAMP / 2.0 + SPEED * (g - RAMP)
    } else {
        let left = glide - g;
        travel - SPEED * left * left / (2.0 * RAMP)
    };
    s.clamp(0.0, travel)
}

/// Whether the text is moving at `t`, so the overlay has to be redrawn. While it rests nothing is.
pub fn gliding(t: f32, width: f32) -> bool {
    let glide = (width + GAP) / SPEED + RAMP;
    t.max(0.0) % (HOLD + glide) >= HOLD
}

/// How strongly the left edge fades: none at rest, so the first letter is fully readable, coming
/// in over the first few points of travel and going again as the next copy lands on the start.
pub fn left_fade(offset: f32, width: f32, fade: f32) -> f32 {
    let travel = width + GAP;
    super::island::smoothstep(offset.min(travel - offset) / fade.max(1e-3))
}

/// How visible a column of the text box is, from its distance to the box's left and right edges
/// in points: soft to clear over `fade` points at the right, and at the left by `left` (0 to 1).
pub fn edge(from_left: f32, from_right: f32, fade: f32, left: f32) -> f32 {
    if from_left < 0.0 || from_right < 0.0 {
        return 0.0;
    }
    let s = super::island::smoothstep;
    let right = s(from_right / fade);
    right * (1.0 - left * (1.0 - s(from_left / fade)))
}

/// One line's own clock. It starts from 0 whenever the line comes into view, and on a new song,
/// so every title is first seen from its start.
#[derive(Default)]
pub struct Clock {
    song: String,
    since: Option<Instant>,
}

impl Clock {
    /// Seconds the line has been in view, for `offset`.
    pub fn tick(&mut self, visible: bool, song: &str, now: Instant) -> f32 {
        if !visible || self.song != song {
            self.song = song.to_string();
            self.since = None;
        }
        if !visible {
            return 0.0;
        }
        now.duration_since(*self.since.get_or_insert(now)).as_secs_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn it_rests_then_glides_evenly_and_loops_without_a_jump() {
        let width = 200.0;
        let travel = width + GAP;
        let glide = travel / SPEED + RAMP;
        let period = HOLD + glide;
        // Rests at the start, readable.
        for t in [0.0, 0.5, 1.0, 1.49] {
            assert_eq!(offset(t, width), 0.0);
            assert!(!gliding(t, width));
        }
        assert!(gliding(1.5, width) && gliding(period - 0.01, width));
        // Frame by frame at 240 a second, over two loops: never backwards, never a jump.
        let dt = 1.0 / 240.0;
        let mut last = 0.0f32;
        let mut fastest = 0.0f32;
        for i in 1..=((2.0 * period / dt) as usize) {
            let t = i as f32 * dt;
            let s = offset(t, width);
            let step = if s < last { s + travel - last } else { s - last };
            assert!(step >= 0.0 && step <= SPEED * dt + 1e-3, "at {t}: {last} to {s}");
            // Where the text shows is the same at the end of one loop and the start of the next.
            assert!(s >= last || (travel - last) < 0.01, "wraps only at the end: {last} to {s}");
            fastest = fastest.max(step / dt);
            last = s;
        }
        assert!((fastest - SPEED).abs() < 0.5, "cruises at {fastest} pt/s");
        // Mid-glide it moves at the even pace.
        let mid = HOLD + glide / 2.0;
        assert!(((offset(mid + 0.1, width) - offset(mid, width)) / 0.1 - SPEED).abs() < 1e-2);
        // And starts and ends gently.
        assert!(offset(HOLD + 0.05, width) < SPEED * 0.05 / 2.0);
        assert!(travel - offset(period - 0.05, width) < SPEED * 0.05 / 2.0);
    }

    #[test]
    fn the_left_edge_fades_only_while_the_text_is_away_from_its_start() {
        let (width, fade) = (200.0, 15.0);
        assert_eq!(left_fade(0.0, width, fade), 0.0, "at rest the first letter is not faded");
        assert_eq!(left_fade(width + GAP, width, fade), 0.0, "nor once the next copy lands");
        assert_eq!(left_fade(100.0, width, fade), 1.0);
        assert!(left_fade(5.0, width, fade) > 0.0 && left_fade(5.0, width, fade) < 1.0);
        // The right edge always fades; the left one only by its strength.
        assert_eq!(edge(50.0, 0.0, fade, 0.0), 0.0);
        assert!(edge(50.0, 7.5, fade, 0.0) > 0.4 && edge(50.0, 7.5, fade, 0.0) < 0.6);
        assert_eq!(edge(0.5, 50.0, fade, 0.0), 1.0);
        assert!(edge(0.5, 50.0, fade, 1.0) < 0.01);
        assert_eq!(edge(-1.0, 50.0, fade, 0.0), 0.0, "nothing is drawn outside the box");
    }

    #[test]
    fn each_line_starts_over_when_it_comes_into_view_or_the_song_changes() {
        let mut c = Clock::default();
        let t0 = Instant::now();
        assert_eq!(c.tick(true, "a", t0), 0.0);
        assert!((c.tick(true, "a", t0 + Duration::from_millis(2500)) - 2.5).abs() < 1e-3);
        assert_eq!(c.tick(true, "b", t0 + Duration::from_millis(2600)), 0.0, "a new song starts over");
        assert!((c.tick(true, "b", t0 + Duration::from_millis(3600)) - 1.0).abs() < 1e-3);
        assert_eq!(c.tick(false, "b", t0 + Duration::from_millis(3700)), 0.0);
        assert_eq!(c.tick(true, "b", t0 + Duration::from_millis(3800)), 0.0, "back in view, from the start");
    }
}
