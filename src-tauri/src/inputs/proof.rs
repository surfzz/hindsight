//! Proof mode: the input overlay with every gameplay key, the mouse and a date and time stamp,
//! so a clip shows what the hands were doing and when. It is supporting evidence only, and the
//! app never says it proves anything.
//!
//! Typed text must never show, so keys only count while the captured game is in front, and
//! opening the chat puts the overlay into a "typing" state that hides all keys and chips:
//! - The left-hand gameplay block is always drawn. Other keys pop up by name as chips beside it
//!   while nobody types (see `chips`).
//! - `/` opens the chat, and so does Enter outside typing, for games where Enter opens it.
//! - A chat opened by a click is noticed from typing itself: a quick run of `RUN` different keys
//!   that could spell text and are not in the block, each within `BURST` of the one before. Game
//!   keys like H then P, or M pressed again and again, do not get there.
//! - Typing ends with Enter (which sends a chat message), Escape or a mouse click.
//! - Nothing pressed is logged or stored; only the picture drawn into the video exists.

use super::{VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
use hindsight_store::settings::{InputKey, InputOverlay};
use std::time::{Duration, Instant};

/// How often the window in front is looked at again when it has not changed.
const FRONT_EVERY: Duration = Duration::from_millis(500);

/// The gameplay keys Proof mode shows: the left-hand block of a keyboard, every row the same width.
pub fn keys() -> Vec<InputKey> {
    let k = InputKey::new;
    let mut v: Vec<InputKey> = (1..=6).map(|d| k(&format!("Digit{d}"), 0.5 + (d - 1) as f32, 0.0, 1.0)).collect();
    let row = |v: &mut Vec<InputKey>, y: f32, first: &str, w: f32, letters: &str| {
        v.push(k(first, 0.0, y, w));
        for (i, c) in letters.chars().enumerate() {
            v.push(k(&format!("Key{c}"), w + i as f32, y, 1.0));
        }
    };
    row(&mut v, 1.0, "Tab", 1.5, "QWERT");
    row(&mut v, 2.0, "ShiftLeft", 1.5, "ASDFG");
    row(&mut v, 3.0, "ControlLeft", 1.5, "ZXCVB");
    v.push(k("AltLeft", 0.0, 4.0, 1.5));
    v.push(k("Space", 1.5, 4.0, 5.0));
    v
}

/// The overlay as Proof mode draws it: its own keys with the mouse, clicks per second and
/// movement, in the user's own corner, size, opacity and colours.
pub fn config(user: &InputOverlay) -> InputOverlay {
    InputOverlay {
        enabled: true,
        preset: "proof".into(),
        keys: keys(),
        mouse: true,
        movement: true,
        trail: true,
        cps: true,
        ..user.clone()
    }
}

/// Keys that could spell text and are not in the drawn block: right-hand letters, digits 7 to 0,
/// punctuation and Backspace. Read to notice typing, and shown as chips while nobody types.
pub const SPELL: [u16; 27] = [
    b'Y' as u16,
    b'U' as u16,
    b'I' as u16,
    b'O' as u16,
    b'P' as u16,
    b'H' as u16,
    b'J' as u16,
    b'K' as u16,
    b'L' as u16,
    b'N' as u16,
    b'M' as u16,
    b'7' as u16,
    b'8' as u16,
    b'9' as u16,
    b'0' as u16,
    0xC0, // Backquote
    0xBD, // Minus
    0xBB, // Equal
    0xDB, // BracketLeft
    0xDD, // BracketRight
    0xDC, // Backslash
    0xBA, // Semicolon
    0xDE, // Quote
    0xBC, // Comma
    0xBE, // Period
    0xE2, // The extra key beside left Shift on some keyboards
    0x08, // Backspace
];
/// `/` opens the chat in Roblox.
const SLASH: u16 = 0xBF;
pub(super) const ENTER: u16 = 0x0D;
pub(super) const ESCAPE: u16 = 0x1B;
const BUTTONS: [u16; 3] = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON];
/// This many different `SPELL` keys in a row, each within `BURST` of the one before, mean typing.
pub const RUN: usize = 4;
pub const BURST: Duration = Duration::from_millis(1200);

/// What may show right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The game is in front and nobody is typing.
    Open,
    /// Someone is typing: the mouse still shows, keys do not.
    Typing,
    /// The game is not in front: nothing counts.
    Away,
}

impl Gate {
    pub fn keys(self) -> bool {
        self == Gate::Open
    }
    pub fn mouse(self) -> bool {
        self != Gate::Away
    }
    pub fn note(self) -> Option<String> {
        match self {
            Gate::Open => None,
            Gate::Typing => Some("Keys hidden while typing".into()),
            Gate::Away => Some("Input paused: game not in front".into()),
        }
    }
}

/// Notices the chat opening and typing.
#[derive(Default)]
pub struct Guard {
    held: [bool; SPELL.len() + 3],
    buttons: [bool; 3],
    pub typing: bool,
    /// The different `SPELL` keys in the current quick run, and when the last one went down.
    run: Vec<u16>,
    last: Option<Instant>,
}

impl Guard {
    /// Looks at the guard keys once. While the game is not in front, presses there are seen but
    /// change nothing, so typing in another app never counts here. With `click_guard` off, only
    /// `/` and Enter open typing; with it on, 4+ distinct single-key taps in a quick burst do too,
    /// while keys held or pressed together never count as typing.
    pub fn poll(&mut self, front: bool, click_guard: bool, now: Instant, down: impl Fn(u16) -> bool) -> Gate {
        let watched = SPELL.iter().copied().chain([SLASH, ENTER, ESCAPE]);
        let mut new_spell = Vec::new();
        for (i, vk) in watched.enumerate() {
            let is_down = down(vk);
            let pressed = is_down && !self.held[i];
            self.held[i] = is_down;
            if !(pressed && front) {
                continue;
            }
            match vk {
                ESCAPE => self.typing = false,
                ENTER => self.typing = !self.typing,
                SLASH => self.typing = true,
                _ if !self.typing && click_guard => new_spell.push(vk),
                _ => {}
            }
        }
        for (i, vk) in BUTTONS.into_iter().enumerate() {
            let is_down = down(vk);
            if is_down && !self.buttons[i] && front {
                self.typing = false;
            }
            self.buttons[i] = is_down;
        }
        if click_guard && !self.typing && front {
            let held_spell = self.held[..SPELL.len()].iter().filter(|d| **d).count();
            if held_spell > 1 || new_spell.len() > 1 {
                // Keys held or pressed together are gameplay, never typing.
                self.run.clear();
                self.last = None;
            } else if let [vk] = new_spell.as_slice() {
                if !self.last.is_some_and(|at| now.saturating_duration_since(at) <= BURST) {
                    self.run.clear();
                }
                if !self.run.contains(vk) {
                    self.run.push(*vk);
                }
                self.last = Some(now);
                if self.run.len() >= RUN {
                    self.typing = true;
                }
            }
        } else {
            self.run.clear();
            self.last = None;
        }
        match (front, self.typing) {
            (false, _) => Gate::Away,
            (true, true) => Gate::Typing,
            (true, false) => Gate::Open,
        }
    }
}

impl Guard {
    /// Which `SPELL` keys were down at the last look, in its order, for their chips.
    pub fn spelling(&self) -> &[bool] {
        &self.held[..SPELL.len()]
    }
}

use windows::Win32::UI::Input::KeyboardAndMouse::HKL;

/// The keyboard layout of the window in front, like German or French AZERTY.
pub fn front_layout() -> HKL {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) }
}

/// The character `layout` types with `vk` and no Shift, or None. Only asked for the `SPELL`
/// keys, to name their chips.
pub fn typed(layout: HKL, vk: u16) -> Option<char> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyExW, MAPVK_VK_TO_CHAR};
    // The top bit marks a dead key, like ^ on a French keyboard; it still shows as itself.
    let c = unsafe { MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_CHAR, Some(layout)) } & 0xFFFF;
    char::from_u32(c).filter(|c| *c != '\0')
}

/// Whether the captured game is in front. With a game or window capture that is its process;
/// with a whole screen, any game. Looked up again when the window in front changes.
#[derive(Default)]
pub struct Front {
    hwnd: isize,
    target: Option<(u32, bool)>,
    at: Option<Instant>,
    front: bool,
}

impl Front {
    /// `target` is the captured process and whether the capture is a whole screen.
    pub fn check(&mut self, target: Option<(u32, bool)>, now: Instant) -> bool {
        let hwnd = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize;
        let stale = self.at.is_none_or(|at| now - at >= FRONT_EVERY);
        if hwnd != self.hwnd || target != self.target || stale {
            self.hwnd = hwnd;
            self.target = target;
            self.at = Some(now);
            let w = hindsight_engine::targets::foreground();
            self.front = w.is_some_and(|w| in_front(target, w.pid, w.is_game));
        }
        self.front
    }
}

/// Whether a window in front counts as the game: the captured process, or with a whole screen
/// or no capture yet, any game.
pub fn in_front(target: Option<(u32, bool)>, pid: u32, is_game: bool) -> bool {
    match target {
        Some((want, false)) if want != 0 => pid == want,
        Some((want, _)) => is_game || (want != 0 && pid == want),
        None => is_game,
    }
}

/// The local date and time to a tenth of a second, with the UTC offset, like
/// "2026-12-14 21:07:33.4 UTC+1".
pub fn clock() -> String {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    let (utc, local) = unsafe { (GetSystemTime(), GetLocalTime()) };
    let m = |t: windows::Win32::Foundation::SYSTEMTIME| Moment {
        year: t.wYear as i32,
        month: t.wMonth as u32,
        day: t.wDay as u32,
        hour: t.wHour as u32,
        minute: t.wMinute as u32,
        second: t.wSecond as u32,
        ms: t.wMilliseconds as u32,
    };
    clock_text(&m(local), &m(utc))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub ms: u32,
}

impl Moment {
    fn minutes(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * 1440 + self.hour as i64 * 60 + self.minute as i64
    }
}

pub fn clock_text(local: &Moment, utc: &Moment) -> String {
    // The two readings can be a moment apart, so the offset is rounded to a quarter hour.
    let diff = (local.minutes() * 60 + local.second as i64) - (utc.minutes() * 60 + utc.second as i64);
    let offset = ((diff as f64 / 900.0).round() as i64) * 15;
    let zone = match offset {
        0 => "UTC".to_string(),
        o => {
            let sign = if o > 0 { '+' } else { '-' };
            let (h, m) = (o.abs() / 60, o.abs() % 60);
            if m == 0 { format!("UTC{sign}{h}") } else { format!("UTC{sign}{h}:{m:02}") }
        }
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{} {zone}",
        local.year,
        local.month,
        local.day,
        local.hour,
        local.minute,
        local.second,
        local.ms / 100
    )
}

/// Days since 1970-01-01 for a date in the proleptic Gregorian calendar.
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The virtual keys Proof mode draws, for a check that typing keys are never among them.
#[cfg(test)]
pub fn drawn() -> Vec<u16> {
    keys().iter().filter_map(|k| super::keys::virtual_key(&k.code)).collect()
}

#[cfg(test)]
pub fn is_guard_key(vk: u16) -> bool {
    SPELL.contains(&vk) || vk == SLASH || vk == ENTER || vk == ESCAPE
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32, ms: u32) -> Moment {
        Moment { year: y, month: mo, day: d, hour: h, minute: mi, second: s, ms }
    }

    #[test]
    fn the_layout_is_the_left_hand_block_and_never_a_typing_key() {
        let k = keys();
        assert_eq!(k.len(), 26);
        let codes: Vec<&str> = k.iter().map(|k| k.code.as_str()).collect();
        for c in ["KeyW", "KeyA", "KeyS", "KeyD", "Space", "ShiftLeft", "ControlLeft", "Digit1", "Digit6", "KeyE", "KeyF", "KeyQ", "KeyC"] {
            assert!(codes.contains(&c), "{c}");
        }
        let drawn = drawn();
        assert_eq!(drawn.len(), k.len(), "every key can be read");
        assert!(drawn.iter().all(|vk| !is_guard_key(*vk)), "{drawn:?}");
        // Every row ends at the same place, so the block is a clean rectangle.
        for y in 0..5 {
            let end = k.iter().filter(|k| k.y == y as f32).map(|k| k.x + k.w).fold(0.0, f32::max);
            assert!((end - 6.5).abs() < 1e-4, "row {y} ends at {end}");
        }
        let unique: HashSet<&str> = codes.iter().copied().collect();
        assert_eq!(unique.len(), codes.len());
        // It fits the overlay's limits and keeps all its keys.
        let o = super::super::sanitized(config(&InputOverlay::default()));
        assert_eq!(o.keys.len(), 26);
    }

    #[test]
    fn proof_keeps_the_users_look_but_shows_everything() {
        let user = InputOverlay {
            enabled: false,
            mouse: false,
            movement: false,
            cps: false,
            position: "top-right".into(),
            size: 80,
            opacity: 60,
            key_color: "#ff5fb0".into(),
            dpi: 1600,
            ..Default::default()
        };
        let o = config(&user);
        assert!(o.enabled && o.mouse && o.movement && o.trail && o.cps);
        assert_eq!((o.position.as_str(), o.size, o.opacity, o.key_color.as_str(), o.dpi), ("top-right", 80, 60, "#ff5fb0", 1600));
        assert_eq!(o.preset, "proof");
    }

    /// Keys pressed by name at `ms` milliseconds, as the guard reads them.
    fn press_at(g: &mut Guard, front: bool, click_guard: bool, ms: u64, keys: &[u16]) -> Gate {
        let at = start() + Duration::from_millis(ms);
        let gate = g.poll(front, click_guard, at, |vk| keys.contains(&vk));
        g.poll(front, click_guard, at, |_| false);
        gate
    }

    fn press(g: &mut Guard, front: bool, keys: &[u16]) -> Gate {
        press_at(g, front, false, 0, keys)
    }

    fn start() -> Instant {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        *START.get_or_init(Instant::now)
    }

    const H: u16 = b'H' as u16;
    const I: u16 = b'I' as u16;
    const K: u16 = b'K' as u16;
    const M: u16 = b'M' as u16;
    const P: u16 = b'P' as u16;

    #[test]
    fn typing_hides_keys_until_it_is_sent_or_left() {
        let mut g = Guard::default();
        assert_eq!(g.poll(true, false, start(), |_| false), Gate::Open);
        // A left-hand letter is gameplay.
        assert_eq!(press(&mut g, true, &[b'W' as u16]), Gate::Open);
        // "/" opens the Roblox chat.
        assert_eq!(press(&mut g, true, &[SLASH]), Gate::Typing);
        assert_eq!(press(&mut g, true, &[b'G' as u16]), Gate::Typing);
        // Enter sends it.
        assert_eq!(press(&mut g, true, &[ENTER]), Gate::Open);
        // A right-hand letter on its own is not typing, and is read for its chip.
        assert_eq!(g.poll(true, false, start(), |vk| vk == H), Gate::Open);
        let h = SPELL.iter().position(|vk| *vk == H).unwrap();
        assert!(g.spelling()[h] && g.spelling().iter().filter(|d| **d).count() == 1);
        assert_eq!(g.poll(true, false, start(), |_| false), Gate::Open);
        assert!(g.spelling().iter().all(|d| !d));
        // With click_guard off (default), pressing many outside keys at once or in a quick row never hides anything.
        assert_eq!(g.poll(true, false, start(), |vk| [H, I, K, P, M].contains(&vk)), Gate::Open);
        assert_eq!(g.spelling().iter().filter(|d| **d).count(), 5);
        assert_eq!(g.poll(true, false, start(), |_| false), Gate::Open);
        for (i, vk) in [H, I, K, P, M].into_iter().enumerate() {
            assert_eq!(press_at(&mut g, true, false, i as u64 * 100, &[vk]), Gate::Open);
        }
        // Escape closes the chat.
        assert_eq!(press(&mut g, true, &[SLASH]), Gate::Typing);
        assert_eq!(press(&mut g, true, &[ESCAPE]), Gate::Open);
        // Enter outside typing opens a chat in some games, and Enter again sends it.
        assert_eq!(press(&mut g, true, &[ENTER]), Gate::Typing);
        assert_eq!(press(&mut g, true, &[ENTER]), Gate::Open);
        // A click back into the game ends typing.
        press(&mut g, true, &[SLASH]);
        assert!(g.typing);
        assert_eq!(press(&mut g, true, &[VK_LBUTTON]), Gate::Open);
    }

    #[test]
    fn typing_in_a_chat_opened_by_a_click_is_noticed_from_a_quick_run_of_keys() {
        assert_eq!((RUN, BURST), (4, Duration::from_millis(1200)));
        let mut g = Guard::default();
        // Game keys: a map key again and again, H then P, a few in a row with pauses.
        for i in 0..6 {
            assert_eq!(press_at(&mut g, true, true, i * 150, &[M]), Gate::Open);
        }
        assert_eq!(press_at(&mut g, true, true, 1000, &[H]), Gate::Open);
        assert_eq!(press_at(&mut g, true, true, 1200, &[P]), Gate::Open);
        assert_eq!(press_at(&mut g, true, true, 1400, &[H]), Gate::Open);
        // A pause starts over, so I, then K after it, is a run of two.
        assert_eq!(press_at(&mut g, true, true, 3000, &[I]), Gate::Open);
        assert_eq!(press_at(&mut g, true, true, 3500, &[K]), Gate::Open);
        assert_eq!(press_at(&mut g, true, true, 5000, &[H]), Gate::Open);
        // Left-hand letters between them are game keys and do not count, nor break the run.
        assert_eq!(press_at(&mut g, true, true, 5100, &[b'E' as u16]), Gate::Open);
        assert_eq!(press_at(&mut g, true, true, 5300, &[K]), Gate::Open);
        assert_eq!(press_at(&mut g, true, true, 5500, &[I]), Gate::Open);
        // H, K, I, then P: the fourth different one in a quick run means typing.
        assert_eq!(press_at(&mut g, true, true, 5700, &[P]), Gate::Typing);
        assert_eq!(press_at(&mut g, true, true, 5800, &[b'E' as u16]), Gate::Typing);
        assert_eq!(press_at(&mut g, true, true, 5900, &[ENTER]), Gate::Open);
        // Sent: the keys before it do not count again.
        assert_eq!(press_at(&mut g, true, true, 6000, &[H]), Gate::Open);
        assert_eq!(press_at(&mut g, true, true, 6100, &[I]), Gate::Open);
        // A click ends it the same way.
        for (i, vk) in [K, P].into_iter().enumerate() {
            press_at(&mut g, true, true, 6200 + i as u64 * 100, &[vk]);
        }
        assert!(g.typing);
        assert_eq!(press_at(&mut g, true, true, 6500, &[VK_LBUTTON]), Gate::Open);
        // Keys held or pressed together never count as typing, even with click_guard on.
        assert_eq!(g.poll(true, true, start() + Duration::from_millis(6600), |vk| [H, I, K, P].contains(&vk)), Gate::Open);
        assert_eq!(g.poll(true, true, start() + Duration::from_millis(6650), |_| false), Gate::Open);
        // Holding H while tapping I, K, P also never counts as typing.
        for (i, vk) in [I, K, P].into_iter().enumerate() {
            assert_eq!(
                g.poll(true, true, start() + Duration::from_millis(6700 + i as u64 * 50), |k| k == H || k == vk),
                Gate::Open
            );
        }
        assert_eq!(g.poll(true, true, start() + Duration::from_millis(6900), |_| false), Gate::Open);
        // Backspace, digits 7 to 0 and punctuation count as well.
        let mut t = 7000;
        for vk in [0x08u16, b'7' as u16, b'0' as u16] {
            assert_eq!(press_at(&mut g, true, true, t, &[vk]), Gate::Open);
            t += 300;
        }
        assert_eq!(press_at(&mut g, true, true, t, &[0xBC]), Gate::Typing);
        // Away from the game nothing counts toward it.
        press_at(&mut g, true, true, 9000, &[ESCAPE]);
        for (i, vk) in [H, I, K].into_iter().enumerate() {
            assert_eq!(press_at(&mut g, false, true, 9100 + i as u64 * 100, &[vk]), Gate::Away);
        }
        assert_eq!(press_at(&mut g, true, true, 9500, &[P]), Gate::Open);
    }

    #[test]
    fn a_held_key_counts_once_and_nothing_counts_away_from_the_game() {
        let mut g = Guard::default();
        let now = start();
        // Holding Enter toggles once, not on every look.
        for _ in 0..10 {
            g.poll(true, false, now, |vk| vk == ENTER);
        }
        assert!(g.typing);
        g.poll(true, false, now, |_| false);
        press(&mut g, true, &[ESCAPE]);
        // Typing in another app is seen but changes nothing.
        assert_eq!(press(&mut g, false, &[SLASH]), Gate::Away);
        assert_eq!(press(&mut g, false, &[b'K' as u16]), Gate::Away);
        assert!(!g.typing);
        // A key held while coming back does not count as a new press.
        g.poll(false, false, now, |vk| vk == SLASH);
        assert_eq!(g.poll(true, false, now, |vk| vk == SLASH), Gate::Open);
        assert!(Gate::Away.note().is_some() && Gate::Typing.note().is_some() && Gate::Open.note().is_none());
        assert!(Gate::Typing.mouse() && !Gate::Typing.keys() && !Gate::Away.mouse());
    }

    #[test]
    fn the_layout_in_use_names_letters() {
        // Whatever the layout, letter keys type a letter and Backspace nothing that shows.
        let layout = front_layout();
        assert!(typed(layout, b'H' as u16).is_some_and(|c| c.is_alphabetic()));
        assert!(typed(layout, 0x08).is_none_or(|c| c.is_control()));
    }

    #[test]
    fn the_game_in_front_is_the_captured_one() {
        // A game or window capture: only that process.
        assert!(in_front(Some((42, false)), 42, false));
        assert!(!in_front(Some((42, false)), 7, true));
        // A whole screen: any game, or the one it started with.
        assert!(in_front(Some((42, true)), 7, true));
        assert!(in_front(Some((42, true)), 42, false));
        assert!(!in_front(Some((0, true)), 7, false));
        // A window capture without a process, or no capture yet: any game.
        assert!(in_front(Some((0, false)), 7, true));
        assert!(in_front(None, 7, true));
        assert!(!in_front(None, 7, false));
    }

    #[test]
    fn the_clock_shows_local_time_to_a_tenth_with_its_offset() {
        let utc = at(2026, 12, 14, 20, 7, 33, 0);
        assert_eq!(clock_text(&at(2026, 12, 14, 21, 7, 33, 456), &utc), "2026-12-14 21:07:33.4 UTC+1");
        assert_eq!(clock_text(&utc, &utc), "2026-12-14 20:07:33.0 UTC");
        // Over midnight and a year end, with half-hour zones and readings a moment apart.
        assert_eq!(
            clock_text(&at(2027, 1, 1, 5, 30, 0, 999), &at(2026, 12, 31, 23, 59, 59, 990)),
            "2027-01-01 05:30:00.9 UTC+5:30"
        );
        assert_eq!(clock_text(&at(2026, 3, 1, 19, 0, 0, 0), &at(2026, 3, 2, 0, 0, 0, 0)), "2026-03-01 19:00:00.0 UTC-5");
        assert_eq!(clock_text(&at(2024, 2, 29, 0, 0, 0, 0), &at(2024, 2, 29, 3, 30, 0, 0)), "2024-02-29 00:00:00.0 UTC-3:30");
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11017);
        // The real clock reads like that too.
        let now = clock();
        assert!(now.len() >= 25 && now.contains(" UTC") && now.as_bytes()[4] == b'-', "{now}");
    }
}
