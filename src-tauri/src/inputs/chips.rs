//! Proof mode's chips: keys and buttons outside the drawn block pop up beside it with their
//! real name, stay lit while held and fade out a moment after they are let go.
//! - Keys like F1, an arrow, Num 4, R Shift or M4 have fixed names.
//! - Letters, digits, punctuation and Backspace outside the block (`proof::SPELL`) show the
//!   character the keyboard layout of the window in front gives them, like "H", "0" or "Ü".
//! - Nothing new shows while the chat is open or the game is not in front, and chips already
//!   showing fade out then.

use super::paint::Chip;
use super::proof::SPELL;
use super::{FADE, PRESS};
use parking_lot::Mutex;
use std::collections::HashSet;

/// Keys and buttons that never type text, with the name their chip shows.
pub const NAMED: [(u16, &str); 64] = [
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7A, "F11"),
    (0x7B, "F12"),
    (0x7C, "F13"),
    (0x7D, "F14"),
    (0x7E, "F15"),
    (0x7F, "F16"),
    (0x80, "F17"),
    (0x81, "F18"),
    (0x82, "F19"),
    (0x83, "F20"),
    (0x84, "F21"),
    (0x85, "F22"),
    (0x86, "F23"),
    (0x87, "F24"),
    (0x25, "\u{2190}"),
    (0x26, "\u{2191}"),
    (0x27, "\u{2192}"),
    (0x28, "\u{2193}"),
    (0x2D, "Ins"),
    (0x2E, "Del"),
    (0x24, "Home"),
    (0x23, "End"),
    (0x21, "PgUp"),
    (0x22, "PgDn"),
    (0x14, "Caps Lock"),
    (0x60, "Num 0"),
    (0x61, "Num 1"),
    (0x62, "Num 2"),
    (0x63, "Num 3"),
    (0x64, "Num 4"),
    (0x65, "Num 5"),
    (0x66, "Num 6"),
    (0x67, "Num 7"),
    (0x68, "Num 8"),
    (0x69, "Num 9"),
    (0x6A, "Num *"),
    (0x6B, "Num +"),
    (0x6D, "Num -"),
    (0x6E, "Num ."),
    (0x6F, "Num /"),
    (0x90, "Num Lock"),
    (0xA1, "R Shift"),
    (0xA3, "R Ctrl"),
    (0xA5, "R Alt"),
    (0x1B, "Esc"),
    (0x5B, "Win"),
    (0x5C, "Win"),
    (0x5D, "Menu"),
    (0x2C, "PrtSc"),
    (0x13, "Pause"),
    (0x91, "Scroll Lock"),
    // The middle pill also lights for the wheel, so a middle click gets its own chip.
    (super::VK_MBUTTON, "M3"),
    (0x05, "M4"),
    (0x06, "M5"),
];
/// Names for `proof::SPELL`, in its order, for a US layout. The layout in use names them when it
/// can (see `relabel`).
pub const SPELL_NAMES: [&str; SPELL.len()] = [
    "Y", "U", "I", "O", "P", "H", "J", "K", "L", "N", "M", "7", "8", "9", "0", "`", "-", "=", "[", "]", "\\", ";", "'", ",", ".", "\\",
    "Backspace",
];
/// Chips per column, and the most chips at once (2 columns).
pub const PER_COL: usize = 7;
pub const CAP: usize = PER_COL * 2;
/// How long a chip takes to pop in (a springy pop, see `paint::spring`), how long it stays
/// after it is let go, and how long it takes to shrink away then.
const POP: f32 = 0.34;
const HOLD: f32 = 0.9;
const GONE: f32 = 0.22;
/// How long the burst of colour on each press takes to fade.
const FLASH: f32 = 0.38;
/// How quickly chips slide into their place when one leaves.
const SETTLE: f32 = 0.05;

/// Every chip that can show, in a fixed order: the named keys, then the `SPELL` keys.
const COUNT: usize = NAMED.len() + SPELL.len();
const SPELL_AT: usize = NAMED.len();

/// Names a layout gives keys, kept for the life of the app. There are only as many as the
/// characters the `SPELL` keys of the layouts in use type, a few dozen at most.
fn intern(name: String) -> &'static str {
    static NAMES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut names = NAMES.lock();
    let names = names.get_or_insert_with(HashSet::new);
    if let Some(n) = names.get(name.as_str()) {
        return n;
    }
    let n: &'static str = Box::leak(name.into_boxed_str());
    names.insert(n);
    n
}

/// A key's name from the character its layout types with it, or None for none that shows.
pub fn layout_name(c: Option<char>) -> Option<&'static str> {
    let c = c.filter(|c| !c.is_control() && !c.is_whitespace())?;
    Some(intern(c.to_uppercase().collect()))
}

struct State {
    key: usize,
    held: bool,
    /// From 0 (at rest) to 1 (fully lit).
    level: f32,
    /// From 0 (gone) to 1 (fully in).
    show: f32,
    /// Seconds since it was let go.
    idle: f32,
    /// Its place in the stack, sliding toward its index.
    slot: f32,
    /// The burst of colour from its last press, from 1 (just pressed) to 0.
    flash: f32,
}

#[derive(Default)]
pub struct Chips {
    /// Down at the last look, and down at any look since the last step.
    down: Vec<bool>,
    caught: Vec<bool>,
    names: Vec<&'static str>,
    list: Vec<State>,
}

impl Chips {
    fn ready(&mut self) {
        if self.down.len() != COUNT {
            self.down = vec![false; COUNT];
            self.caught = vec![false; COUNT];
            self.names = NAMED.iter().map(|n| n.1).chain(SPELL_NAMES).collect();
        }
    }

    fn see(&mut self, i: usize, down: bool) {
        self.ready();
        self.down[i] = down;
        if down {
            self.caught[i] = true;
        }
    }

    pub fn name(&self, i: usize) -> &'static str {
        self.names.get(i).copied().unwrap_or_else(|| if i < SPELL_AT { NAMED[i].1 } else { SPELL_NAMES[i - SPELL_AT] })
    }

    /// Reads the named keys and buttons. Only called while keys may show.
    pub fn poll(&mut self, down: impl Fn(u16) -> bool) {
        for i in 0..SPELL_AT {
            self.see(i, down(NAMED[i].0));
        }
    }

    /// The `SPELL` keys as the guard read them at this look, in `SPELL`'s order.
    pub fn spell(&mut self, held: &[bool]) {
        for (j, h) in held.iter().take(SPELL.len()).enumerate() {
            self.see(SPELL_AT + j, *h);
        }
    }

    /// Names the `SPELL` keys after what `typed` says the layout in use types with each, like
    /// "Z" for the Y key on a German keyboard. Keys it gives nothing for keep their US name.
    pub fn relabel(&mut self, typed: impl Fn(u16) -> Option<char>) {
        self.ready();
        for (j, vk) in SPELL.iter().enumerate() {
            self.names[SPELL_AT + j] = layout_name(typed(*vk)).unwrap_or(SPELL_NAMES[j]);
        }
    }

    /// Moves the chips on by `dt` seconds and gives what to draw. With `open` false, as while
    /// typing or away from the game, no new chip shows and those showing fade out.
    pub fn step(&mut self, dt: f32, open: bool) -> Vec<Chip> {
        self.ready();
        if open {
            for i in 0..COUNT {
                let held = self.down[i] || self.caught[i];
                self.caught[i] = false;
                match self.list.iter().position(|c| c.key == i) {
                    Some(p) => {
                        let c = &mut self.list[p];
                        if held && !c.held {
                            c.flash = 1.0;
                        }
                        c.held = held;
                        if held {
                            c.idle = 0.0;
                        }
                    }
                    None if held => {
                        if self.list.len() >= CAP {
                            // Room for the new one: the oldest let go, or else the oldest.
                            let p = self.list.iter().position(|c| !c.held).unwrap_or(0);
                            self.list.remove(p);
                        }
                        let slot = self.list.len() as f32;
                        self.list.push(State { key: i, held: true, level: 0.0, show: 0.0, idle: 0.0, slot, flash: 1.0 });
                    }
                    None => {}
                }
            }
        } else {
            self.down.fill(false);
            self.caught.fill(false);
            for c in &mut self.list {
                c.held = false;
                c.idle = c.idle.max(HOLD);
            }
        }
        for c in &mut self.list {
            if !c.held {
                c.idle += dt;
            }
            c.level = if c.held { (c.level + dt / PRESS).clamp(0.5, 1.0) } else { (c.level - dt / FADE).max(0.0) };
            c.show = if c.held || c.idle < HOLD { (c.show + dt / POP).min(1.0) } else { (c.show - dt / GONE).max(0.0) };
            c.flash = (c.flash - dt / FLASH).max(0.0);
        }
        self.list.retain(|c| c.held || c.idle < HOLD || c.show > 0.0);
        let k = 1.0 - (-dt / SETTLE).exp();
        for (i, c) in self.list.iter_mut().enumerate() {
            let to = i as f32;
            let same_col = (i / PER_COL) == ((c.slot.floor().max(0.0) as usize) / PER_COL);
            c.slot = if !same_col || (to - c.slot).abs() < 0.01 { to } else { c.slot + (to - c.slot) * k };
        }
        self.list
            .iter()
            .map(|c| Chip { name: self.name(c.key), level: c.level, show: c.show, slot: c.slot, flash: c.flash, leaving: !c.held && c.idle >= HOLD })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// `held` are virtual keys; `SPELL` ones go through `spell` as the guard reads them.
    fn run(c: &mut Chips, seconds: f32, held: &[u16]) -> Vec<Chip> {
        let mut out = Vec::new();
        let steps = (seconds / 0.016).round().max(1.0) as usize;
        let spelled: Vec<bool> = SPELL.iter().map(|vk| held.contains(vk)).collect();
        for _ in 0..steps {
            c.poll(|vk| held.contains(&vk));
            c.spell(&spelled);
            out = c.step(0.016, true);
        }
        out
    }

    #[test]
    fn every_key_outside_the_block_has_its_own_chip() {
        let drawn: HashSet<u16> = super::super::proof::drawn().into_iter().collect();
        let mut seen = HashSet::new();
        let c = Chips { names: Vec::new(), ..Default::default() };
        for i in 0..COUNT {
            let vk = if i < SPELL_AT { NAMED[i].0 } else { SPELL[i - SPELL_AT] };
            let label = c.name(i);
            assert!(seen.insert(vk), "{vk:#x} twice");
            assert!(!drawn.contains(&vk), "{label} is drawn already");
            assert!(vk != super::super::proof::ENTER && vk != 0xBF, "{label} opens the chat");
            assert!(!label.is_empty() && label.chars().count() <= 11, "{label}");
        }
        // Every letter and digit is either in the block or gets a chip.
        for vk in (0x30..=0x39).chain(0x41..=0x5A) {
            assert!(drawn.contains(&vk) || seen.contains(&vk), "{vk:#x}");
        }
        for want in ["F1", "F12", "\u{2190}", "Ins", "PgDn", "Caps Lock", "Num 0", "Num /", "R Shift", "R Ctrl", "R Alt", "M3", "M4", "M5", "Esc", "H", "P", "0", ";", "Backspace"] {
            assert!((0..COUNT).any(|i| c.name(i) == want), "{want}");
        }
    }

    #[test]
    fn letters_take_their_names_from_the_layout_in_use() {
        let mut c = Chips::default();
        // A German layout: the Y key types z, and the ; key types ü.
        c.relabel(|vk| match vk {
            0x59 => Some('z'),
            0xBA => Some('\u{fc}'),
            0x08 => Some('\u{8}'),
            0xDE => None,
            _ => char::from_u32(vk as u32),
        });
        let names = |c: &mut Chips, vk: u16| run(c, 0.05, &[vk]).last().unwrap().name;
        assert_eq!(names(&mut c, 0x59), "Z");
        assert_eq!(names(&mut c, 0xBA), "\u{dc}");
        // A key it types nothing visible with keeps its own name.
        assert_eq!(names(&mut c, 0x08), "Backspace");
        assert_eq!(names(&mut c, 0xDE), "'");
        // The same name is kept once.
        assert!(std::ptr::eq(layout_name(Some('z')).unwrap(), layout_name(Some('Z')).unwrap()));
        assert_eq!(layout_name(Some(' ')), None);
    }

    #[test]
    fn a_chip_pops_in_stays_lit_while_held_and_fades_after_release() {
        let mut c = Chips::default();
        let f1 = [0x70];
        let first = run(&mut c, 0.016, &f1);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].name, "F1");
        assert!(first[0].show > 0.0 && first[0].show < 0.3 && first[0].level >= 0.5);
        // In fully within the pop time, and lit while held.
        let held = run(&mut c, 0.5, &f1);
        assert_eq!((held[0].show, held[0].level), (1.0, 1.0));
        // Let go: it turns back to rest at once but stays in view a moment.
        let after = run(&mut c, 0.3, &[]);
        assert_eq!((after[0].show, after[0].level), (1.0, 0.0));
        // Then fades out, and is gone about a second after release.
        let fading = run(&mut c, 0.7, &[]);
        assert!(fading.len() == 1 && fading[0].show < 1.0, "{fading:?}");
        assert!(run(&mut c, 0.3, &[]).is_empty());
        // Nothing changes once it is gone.
        assert!(run(&mut c, 0.1, &[]).is_empty());
    }

    #[test]
    fn each_press_bursts_and_a_chip_shrinks_away_only_after_its_hold() {
        let mut c = Chips::default();
        let first = run(&mut c, 0.016, &[0x70]);
        assert!(first[0].flash > 0.9 && !first[0].leaving);
        // The burst fades while it stays held.
        let held = run(&mut c, 0.5, &[0x70]);
        assert_eq!((held[0].flash, held[0].show, held[0].leaving), (0.0, 1.0, false));
        // Pressed again while still showing: a new burst, no new chip.
        run(&mut c, 0.1, &[]);
        let again = run(&mut c, 0.016, &[0x70]);
        assert!(again.len() == 1 && again[0].flash > 0.9);
        // Let go: it waits, then shrinks away.
        let wait = run(&mut c, 0.5, &[]);
        assert!(!wait[0].leaving && wait[0].show == 1.0);
        let going = run(&mut c, 0.5, &[]);
        assert!(going[0].leaving && going[0].show < 1.0, "{going:?}");
    }

    #[test]
    fn a_short_tap_between_looks_still_shows() {
        let mut c = Chips::default();
        c.poll(|vk| vk == 0x05);
        c.poll(|_| false);
        let chips = c.step(0.016, true);
        assert_eq!(chips.len(), 1);
        assert_eq!(chips[0].name, "M4");
    }

    #[test]
    fn letters_outside_the_block_show_by_name() {
        let mut c = Chips::default();
        run(&mut c, 0.1, &[b'H' as u16]);
        run(&mut c, 0.1, &[]);
        let chips = run(&mut c, 0.1, &[b'P' as u16]);
        let names: Vec<&str> = chips.iter().map(|x| x.name).collect();
        assert_eq!(names, ["H", "P"]);
        assert_eq!((chips[0].level, chips[1].level), (0.0, 1.0));
    }

    #[test]
    fn chips_stack_up_to_a_cap_and_slide_down_when_one_leaves() {
        let mut c = Chips::default();
        // Press CAP + 2 keys in a row (F1..F16).
        for vk in 0x70u16..(0x70 + CAP as u16 + 2) {
            run(&mut c, 0.05, &[vk]);
        }
        let chips = run(&mut c, 0.3, &[]);
        assert_eq!(chips.len(), CAP);
        // The oldest made room, newest last.
        let names: Vec<&str> = chips.iter().map(|x| x.name).collect();
        let want: Vec<String> = (3..=(CAP + 2)).map(|n| format!("F{n}")).collect();
        assert_eq!(names, want.iter().map(|s| s.as_str()).collect::<Vec<_>>());
        for (i, chip) in chips.iter().enumerate() {
            assert_eq!(chip.slot, i as f32);
        }
        // Held ones are kept over released ones when room is needed.
        let mut c = Chips::default();
        run(&mut c, 0.05, &[0x70]);
        for vk in 0x71u16..(0x71 + CAP as u16) {
            run(&mut c, 0.05, &[0x70, vk]);
        }
        let names: Vec<&str> = c.step(0.016, true).iter().map(|x| x.name).collect();
        assert!(names.contains(&"F1") && !names.contains(&"F2"), "{names:?}");
        // When the bottom one leaves, the rest slide down smoothly.
        let mut c = Chips::default();
        run(&mut c, 0.05, &[0x70]);
        run(&mut c, 0.05, &[0x70, 0x71]);
        let both = run(&mut c, 0.05, &[0x71]);
        assert_eq!(both.len(), 2);
        let mut slots = Vec::new();
        for _ in 0..120 {
            let now = run(&mut c, 0.016, &[0x71]);
            if now.len() == 1 {
                slots.push(now[0].slot);
            }
        }
        assert!(slots.first().is_some_and(|s| *s > 0.0 && *s < 1.0), "{slots:?}");
        assert_eq!(slots.last(), Some(&0.0));
        assert!(slots.windows(2).all(|w| w[1] <= w[0]));
    }

    #[test]
    fn many_keys_at_once_all_show_with_their_names() {
        let mut c = Chips::default();
        let held = [
            0x70u16, 0x71, 0x72, 0x73, // F1..F4
            0xA1,   // R Shift
            0x05,   // M4
            b'H' as u16, b'J' as u16, b'K' as u16, b'L' as u16, b'N' as u16, b'M' as u16,
        ];
        let chips = run(&mut c, 0.4, &held);
        assert_eq!(chips.len(), held.len());
        let names: HashSet<&str> = chips.iter().map(|x| x.name).collect();
        for want in ["F1", "F2", "F3", "F4", "R Shift", "M4", "H", "J", "K", "L", "N", "M"] {
            assert!(names.contains(want), "missing {want} in {names:?}");
        }
        assert!(chips.iter().all(|x| x.level == 1.0 && x.show == 1.0));
    }

    #[test]
    fn chips_fade_out_while_typing_or_away_and_no_new_ones_show() {
        let mut c = Chips::default();
        run(&mut c, 0.4, &[0x70, b'K' as u16]);
        assert_eq!(c.step(0.016, true).len(), 2);
        // Typing starts: they turn to rest and fade out quickly, without new ones.
        c.poll(|vk| vk == 0x71);
        let mut shows = Vec::new();
        for _ in 0..30 {
            let now = c.step(0.016, false);
            assert!(now.iter().all(|x| x.name != "F2" && x.level < 1.0));
            shows.push(now.first().map_or(0.0, |x| x.show));
        }
        assert!(shows[0] > 0.8 && shows.windows(2).all(|w| w[1] <= w[0]), "{shows:?}");
        assert_eq!(shows.last(), Some(&0.0));
        // And a key held through it does not come back until it is seen again.
        assert!(c.step(0.016, true).is_empty());
        assert_eq!(run(&mut c, 0.016, &[0x70]).len(), 1);
    }
}
