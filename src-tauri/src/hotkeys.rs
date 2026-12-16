use crate::state::AppState;
use hindsight_store::settings::Hotkeys;
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VIRTUAL_KEY, VK_CONTROL, VK_F1, VK_F4, VK_LWIN, VK_MENU,
    VK_NUMPAD0, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY, WM_QUIT,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
enum Action {
    SaveReplay = 1,
    ToggleRecording,
    PauseRecording,
    OpenApp,
    ToggleMic,
    ToggleProof,
}

const ACTIONS: [Action; 6] = [
    Action::SaveReplay,
    Action::ToggleRecording,
    Action::PauseRecording,
    Action::OpenApp,
    Action::ToggleMic,
    Action::ToggleProof,
];

impl Action {
    fn key(self) -> &'static str {
        match self {
            Action::SaveReplay => "saveReplay",
            Action::ToggleRecording => "toggleRecording",
            Action::PauseRecording => "pauseRecording",
            Action::OpenApp => "openApp",
            Action::ToggleMic => "toggleMic",
            Action::ToggleProof => "toggleProof",
        }
    }

    fn combo(self, h: &Hotkeys) -> &str {
        match self {
            Action::SaveReplay => &h.save_replay,
            Action::ToggleRecording => &h.toggle_recording,
            Action::PauseRecording => &h.pause_recording,
            Action::OpenApp => &h.open_app,
            Action::ToggleMic => &h.toggle_mic,
            Action::ToggleProof => &h.toggle_proof,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyProblem {
    pub action: &'static str,
    pub combo: String,
    pub reason: String,
    pub shared: bool,
}

const REBIND: u32 = WM_APP + 1;
const SUSPEND: u32 = WM_APP + 2;
const RESUME: u32 = WM_APP + 3;
const FOCUS: u32 = WM_APP + 4;

const EXTRA: i32 = 100;
const SHIFTS: [HOT_KEY_MODIFIERS; 3] = [MOD_ALT, MOD_CONTROL, MOD_SHIFT];

static THREAD: AtomicU32 = AtomicU32::new(0);
static PENDING: Mutex<Option<Hotkeys>> = Mutex::new(None);
static PROBLEMS: Mutex<Vec<HotkeyProblem>> = Mutex::new(Vec::new());
static IN_GAME: AtomicBool = AtomicBool::new(false);
static WATCH: AtomicU64 = AtomicU64::new(0);
static LISTEN: AtomicU64 = AtomicU64::new(0);
static LAST: Mutex<[Option<Instant>; 7]> = Mutex::new([None; 7]);
static STRICT: AtomicBool = AtomicBool::new(true);
static SKIPPED: Mutex<Option<(Action, Vec<String>, Instant)>> = Mutex::new(None);

/// Presses of one hotkey closer together than this are one press: the registered hotkey and the
/// watcher can both see it, and whichever decides first (fire or skip) decides for both.
const ONE_PRESS: Duration = Duration::from_millis(200);

pub fn problems() -> Vec<HotkeyProblem> {
    PROBLEMS.lock().clone()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedHotkey {
    pub action: &'static str,
    pub keys: Vec<String>,
    pub seconds_ago: u64,
}

/// The last hotkey press that strict keybinds ignored, kept in memory only while the app runs,
/// so a key that Windows wrongly sees as held can be spotted in Settings.
pub fn skipped() -> Option<SkippedHotkey> {
    SKIPPED.lock().as_ref().map(|(a, keys, at)| SkippedHotkey {
        action: a.key(),
        keys: keys.clone(),
        seconds_ago: at.elapsed().as_secs(),
    })
}

/// Other modifiers may be held only with strict keybinds off, and then only in a game.
fn loose() -> bool {
    IN_GAME.load(Relaxed) && !STRICT.load(Relaxed)
}

pub fn parse(combo: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for part in combo.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" => mods |= MOD_WIN,
            other => key = Some(virtual_key(other)?),
        }
    }
    Some((mods, key?))
}

fn virtual_key(name: &str) -> Option<u32> {
    let bytes = name.as_bytes();
    if bytes.len() == 1 && bytes[0].is_ascii_alphanumeric() {
        return Some(bytes[0].to_ascii_uppercase() as u32);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then(|| VK_F1.0 as u32 + n - 1);
    }
    if let Some(n) = name.strip_prefix("num").and_then(|n| n.parse::<u32>().ok()) {
        return (n <= 9).then(|| VK_NUMPAD0.0 as u32 + n);
    }
    Some(match name {
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "printscreen" => 0x2C,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "pause" => 0x13,
        "scrolllock" => 0x91,
        // Windows still flips Caps Lock when it fires; stopping that needs a keyboard hook,
        // which games' anti-cheat can flag, so it is left as Windows does it.
        "capslock" => 0x14,
        "numadd" => 0x6B,
        "numsubtract" => 0x6D,
        "nummultiply" => 0x6A,
        "numdivide" => 0x6F,
        "numdecimal" => 0x6E,
        ";" | "semicolon" => 0xBA,
        "=" | "equal" => 0xBB,
        "," | "comma" => 0xBC,
        "-" | "minus" => 0xBD,
        "." | "period" => 0xBE,
        "/" | "slash" => 0xBF,
        "`" | "backquote" => 0xC0,
        "[" | "bracketleft" => 0xDB,
        "\\" | "backslash" => 0xDC,
        "]" | "bracketright" => 0xDD,
        "'" | "quote" => 0xDE,
        _ => return None,
    })
}

pub fn start(app: &AppHandle, keys: &Hotkeys) {
    STRICT.store(keys.strict, Relaxed);
    let (app, keys) = (app.clone(), keys.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            THREAD.store(GetCurrentThreadId(), Relaxed);
            let mut bound = keys;
            let mut taken = register(&app, &bound);
            let _ = tx.send(());
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                match msg.message {
                    WM_HOTKEY => {
                        let id = msg.wParam.0 as i32;
                        let extra = id >= EXTRA;
                        let id = if extra { (id - EXTRA) >> 3 } else { id };
                        let strict = STRICT.load(Relaxed);
                        // Extra combinations exist only with strict keybinds off; one still
                        // queued from before the switch is dropped.
                        if extra && strict {
                            continue;
                        }
                        if let Some(a) = ACTIONS.iter().find(|a| **a as i32 == id) {
                            let combo = if extra { None } else { parse(a.combo(&bound)) };
                            trigger(&app, *a, combo.filter(|_| strict));
                        }
                    }
                    REBIND => {
                        if let Some(next) = PENDING.lock().take() {
                            bound = next;
                        }
                        unregister();
                        taken = register(&app, &bound);
                    }
                    SUSPEND => {
                        unregister();
                        taken.clear();
                    }
                    FOCUS => {
                        drop_extras();
                        if loose() {
                            register_extras(&bound);
                        }
                        watch(&app, watched(&bound, &taken));
                    }
                    RESUME => {
                        unregister();
                        taken = register(&app, &bound);
                    }
                    _ => {}
                }
            }
            unregister();
        });
    if spawned.is_ok() {
        let _ = rx.recv();
    }
}

fn post(message: u32) {
    let id = THREAD.load(Relaxed);
    if id != 0 {
        unsafe {
            let _ = PostThreadMessageW(id, message, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn rebind(_: &AppHandle, keys: &Hotkeys) {
    STRICT.store(keys.strict, Relaxed);
    *PENDING.lock() = Some(keys.clone());
    post(REBIND);
}

pub fn suspend(on: bool) {
    post(if on { SUSPEND } else { RESUME });
}

pub fn stop() {
    WATCH.fetch_add(1, Relaxed);
    post(WM_QUIT);
}

pub fn set_in_game(on: bool) {
    if IN_GAME.swap(on, Relaxed) != on {
        post(FOCUS);
    }
}

fn unregister() {
    WATCH.fetch_add(1, Relaxed);
    drop_extras();
    for a in ACTIONS {
        unsafe {
            let _ = UnregisterHotKey(None, a as i32);
        }
    }
}

type Keys = Vec<(Action, HOT_KEY_MODIFIERS, u32)>;

fn register(app: &AppHandle, keys: &Hotkeys) -> Keys {
    let mut problems = Vec::new();
    let mut taken = Vec::new();
    let mut seen = Vec::new();
    for a in ACTIONS {
        let combo = a.combo(keys);
        if combo.trim().is_empty() {
            continue;
        }
        let (reason, shared) = match parse(combo) {
            None => ("This combination is not supported.", false),
            Some((mods, vk)) => unsafe {
                let twice = seen.contains(&(mods, vk));
                seen.push((mods, vk));
                if twice {
                    ("Already used for another action.", false)
                } else if RegisterHotKey(None, a as i32, mods | MOD_NOREPEAT, vk).is_ok() {
                    continue;
                } else if mods.contains(MOD_WIN) {
                    ("Windows or another program uses this combination.", false)
                } else {
                    taken.push((a, mods, vk));
                    (known_owner(mods, vk), true)
                }
            },
        };
        log::warn!("hotkey {} ({combo}): {reason}", a.key());
        problems.push(HotkeyProblem {
            action: a.key(),
            combo: combo.to_string(),
            reason: reason.into(),
            shared,
        });
    }
    if loose() {
        register_extras(keys);
    }
    watch(app, watched(keys, &taken));
    *PROBLEMS.lock() = problems.clone();
    let _ = app.emit("hotkey-problems", problems);
    taken
}

fn known_owner(mods: HOT_KEY_MODIFIERS, vk: u32) -> &'static str {
    let alt = mods == MOD_ALT;
    if alt && vk == 'Z' as u32 {
        return "The NVIDIA overlay uses this too (it opens with Alt+Z), or another program does. Both react to it.";
    }
    if alt && (vk == 'R' as u32 || [1, 9, 10].contains(&(vk.wrapping_sub(VK_F1.0 as u32) + 1))) {
        return "A graphics driver overlay (NVIDIA or AMD) or another program uses this too. Both react to it.";
    }
    "Another program uses this too. Both react to it."
}

fn key_name(vk: u32) -> Option<String> {
    const NAMED: [(u32, &str); 31] = [
        (0x20, "Space"), (0x21, "PageUp"), (0x22, "PageDown"), (0x23, "End"), (0x24, "Home"),
        (0x25, "Left"), (0x26, "Up"), (0x27, "Right"), (0x28, "Down"), (0x2C, "PrintScreen"),
        (0x2D, "Insert"), (0x2E, "Delete"), (0x13, "Pause"), (0x91, "ScrollLock"), (0x14, "CapsLock"),
        (0x6B, "NumAdd"), (0x6D, "NumSubtract"), (0x6A, "NumMultiply"), (0x6F, "NumDivide"),
        (0x6E, "NumDecimal"), (0xBA, ";"), (0xBB, "="), (0xBC, ","), (0xBD, "-"), (0xBE, "."),
        (0xBF, "/"), (0xC0, "`"), (0xDB, "["), (0xDC, "\\"), (0xDD, "]"), (0xDE, "'"),
    ];
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some((vk as u8 as char).to_string()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x70 + 1)),
        0x60..=0x69 => Some(format!("Num{}", vk - 0x60)),
        _ => NAMED.iter().find(|(v, _)| *v == vk).map(|(_, n)| n.to_string()),
    }
}

pub fn listen(app: &AppHandle, on: bool) {
    let mine = LISTEN.fetch_add(1, Relaxed) + 1;
    if !on {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("hotkey-listen".into())
        .spawn(move || {
            let down = |vk: u32| unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0;
            let keys: Vec<u32> = (1..=0xFE).filter(|vk| key_name(*vk).is_some()).collect();
            let mut before: Vec<bool> = keys.iter().map(|k| down(*k)).collect();
            let until = Instant::now() + Duration::from_secs(60);
            while LISTEN.load(Relaxed) == mine && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
                for (i, &vk) in keys.iter().enumerate() {
                    let now = down(vk);
                    if now && !before[i] {
                        let mut parts: Vec<String> = Vec::new();
                        for (key, name) in [(VK_CONTROL, "Ctrl"), (VK_MENU, "Alt"), (VK_SHIFT, "Shift")] {
                            if down(key.0 as u32) {
                                parts.push(name.into());
                            }
                        }
                        if down(VK_LWIN.0 as u32) || down(VK_RWIN.0 as u32) {
                            parts.push("Win".into());
                        }
                        parts.extend(key_name(vk));
                        let _ = app.emit("hotkey-combo", parts.join("+"));
                    }
                    before[i] = now;
                }
            }
        });
}

fn watched(keys: &Hotkeys, taken: &Keys) -> Keys {
    if !IN_GAME.load(Relaxed) {
        return taken.clone();
    }
    let mut all = Keys::new();
    for a in ACTIONS {
        if let Some((mods, vk)) = parse(a.combo(keys)) {
            let twice = all.iter().any(|(_, m, k)| (*m, *k) == (mods, vk));
            if !twice && !mods.contains(MOD_WIN) {
                all.push((a, mods, vk));
            }
        }
    }
    all
}

fn reserved(mods: HOT_KEY_MODIFIERS, vk: u32) -> bool {
    mods.contains(MOD_ALT) && (vk == VK_F4.0 as u32 || vk == VK_SPACE.0 as u32)
}

fn extras(mods: HOT_KEY_MODIFIERS, vk: u32) -> Vec<(i32, HOT_KEY_MODIFIERS)> {
    if mods.contains(MOD_WIN) {
        return Vec::new();
    }
    (1..8)
        .filter_map(|bits: i32| {
            let more = (0..3)
                .filter(|i| bits & (1 << i) != 0)
                .fold(HOT_KEY_MODIFIERS(0), |m, i| m | SHIFTS[i]);
            let free = (more.0 & mods.0) == 0;
            (free && !reserved(mods | more, vk)).then_some((bits, mods | more))
        })
        .collect()
}

fn register_extras(keys: &Hotkeys) {
    for a in ACTIONS {
        if let Some((mods, vk)) = parse(a.combo(keys)) {
            for (bits, all) in extras(mods, vk) {
                unsafe {
                    let _ = RegisterHotKey(None, EXTRA + ((a as i32) << 3) + bits, all | MOD_NOREPEAT, vk);
                }
            }
        }
    }
}

fn drop_extras() {
    for a in ACTIONS {
        for bits in 1..8 {
            unsafe {
                let _ = UnregisterHotKey(None, EXTRA + ((a as i32) << 3) + bits);
            }
        }
    }
}

fn held(mods: HOT_KEY_MODIFIERS, loose: bool, down: impl Fn(u32) -> bool) -> bool {
    let vk = |k: VIRTUAL_KEY| down(k.0 as u32);
    let is = [
        (MOD_CONTROL, vk(VK_CONTROL)),
        (MOD_ALT, vk(VK_MENU)),
        (MOD_SHIFT, vk(VK_SHIFT)),
        (MOD_WIN, vk(VK_LWIN) || vk(VK_RWIN)),
    ];
    is.iter().all(|(m, pressed)| {
        let wanted = mods.contains(*m);
        *pressed == wanted || (loose && *pressed)
    })
}

/// Only the "held right now" bit counts. Caps Lock, Num Lock and Scroll Lock being switched on
/// is not being held, and neither is the "pressed since last asked" bit.
fn pressed(state: i16) -> bool {
    state as u16 & 0x8000 != 0
}

fn is_down(vk: u32) -> bool {
    pressed(unsafe { GetAsyncKeyState(vk as i32) })
}

/// Keys that count as "another key held" for strict keybinds: keys of a real keyboard. Mouse
/// buttons, controller buttons (VK_GAMEPAD_*), media and browser keys, input-method keys and
/// typed-character packets (VK_PACKET) do not count.
fn counts(vk: u32) -> bool {
    matches!(
        vk,
        0x08 | 0x09 | 0x0C | 0x0D | 0x10..=0x12 | 0x13 | 0x14 | 0x1B
            | 0x20..=0x2F | 0x30..=0x39 | 0x41..=0x5A | 0x5B..=0x5D
            | 0x60..=0x87 | 0x90 | 0x91 | 0xA0..=0xA5
            | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2
    )
}

/// The generic Shift, Ctrl and Alt codes and their left and right keys.
const SIDES: [(u32, [u32; 2], HOT_KEY_MODIFIERS); 3] = [
    (0x10, [0xA0, 0xA1], MOD_SHIFT),
    (0x11, [0xA2, 0xA3], MOD_CONTROL),
    (0x12, [0xA4, 0xA5], MOD_ALT),
];

/// Whether `vk` is the combination's key or one of its modifiers, on either side.
fn part_of(vk: u32, mods: HOT_KEY_MODIFIERS, key: u32) -> bool {
    if vk == key {
        return true;
    }
    if vk == 0x5B || vk == 0x5C {
        return mods.contains(MOD_WIN);
    }
    SIDES
        .iter()
        .any(|(generic, sides, m)| (vk == *generic || sides.contains(&vk)) && mods.contains(*m))
}

/// The keyboard keys held besides the combination's own. AltGr reaches Windows as left Ctrl
/// plus right Alt, so it counts as Ctrl+Alt, the way Windows' own hotkeys see it.
fn strays(mods: HOT_KEY_MODIFIERS, key: u32, down: impl Fn(u32) -> bool) -> Vec<u32> {
    (1..=0xFE)
        .filter(|&vk| counts(vk) && !part_of(vk, mods, key) && down(vk))
        .filter(|&vk| {
            // A generic modifier code is only named when neither of its sides already is.
            SIDES
                .iter()
                .find(|(generic, ..)| *generic == vk)
                .is_none_or(|(_, sides, _)| !sides.iter().any(|s| down(*s)))
        })
        .collect()
}

fn stray_name(vk: u32) -> String {
    const NAMED: [(u32, &str); 20] = [
        (0x08, "Backspace"), (0x09, "Tab"), (0x0C, "Clear"), (0x0D, "Enter"), (0x1B, "Esc"),
        (0x10, "Shift"), (0x11, "Ctrl"), (0x12, "Alt"), (0xA0, "Left Shift"),
        (0xA1, "Right Shift"), (0xA2, "Left Ctrl"), (0xA3, "Right Ctrl"), (0xA4, "Left Alt"),
        (0xA5, "Right Alt"), (0x5B, "Win"), (0x5C, "Win"), (0x5D, "Menu"), (0x90, "Num Lock"),
        (0x14, "Caps Lock"), (0x91, "Scroll Lock"),
    ];
    NAMED
        .iter()
        .find(|(v, _)| *v == vk)
        .map(|(_, n)| n.to_string())
        .or_else(|| key_name(vk))
        .unwrap_or_else(|| format!("key {vk:#04X}"))
}

/// Whether a press of a hotkey is a new press, not the other path's view of one just decided.
fn fresh(slot: &mut Option<Instant>, now: Instant) -> bool {
    if slot.is_some_and(|t| now.saturating_duration_since(t) < ONE_PRESS) {
        return false;
    }
    *slot = Some(now);
    true
}

/// A hotkey was pressed. With `strict` holding its combination, the keyboard is read once, now,
/// and the press is skipped when any other key is held. Nothing about the keys is kept, except
/// the names of the last skip's keys, in memory, for Settings.
fn trigger(app: &AppHandle, action: Action, strict: Option<(HOT_KEY_MODIFIERS, u32)>) {
    let extra = strict.map(|(mods, key)| strays(mods, key, is_down)).unwrap_or_default();
    if !fresh(&mut LAST.lock()[action as usize], Instant::now()) {
        return;
    }
    if !extra.is_empty() {
        let mut names: Vec<String> = extra.into_iter().map(stray_name).collect();
        names.dedup();
        *SKIPPED.lock() = Some((action, names, Instant::now()));
        let _ = app.emit("hotkey-skipped", skipped());
        return;
    }
    run(app, action);
}

fn watch(app: &AppHandle, keys: Keys) {
    let mine = WATCH.fetch_add(1, Relaxed) + 1;
    if keys.is_empty() {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("hotkey-watch".into())
        .spawn(move || {
            let mut before: Vec<bool> = keys.iter().map(|k| is_down(k.2)).collect();
            while WATCH.load(Relaxed) == mine {
                std::thread::sleep(Duration::from_millis(25));
                let strict = STRICT.load(Relaxed);
                // With strict keybinds, a press with an extra modifier still goes to `trigger`,
                // which skips it and can name the key, such as a Shift that seems stuck.
                for (action, combo) in pressed_now(&keys, &mut before, loose() || strict, is_down) {
                    trigger(&app, action, Some(combo).filter(|_| strict));
                }
            }
        });
}

/// The watched hotkeys whose key went down since the last look, with their modifiers held. A key
/// that stays down is not seen again, so letting go of another key later never sets one off.
fn pressed_now(
    keys: &Keys,
    before: &mut [bool],
    loose: bool,
    down: impl Fn(u32) -> bool + Copy,
) -> Vec<(Action, (HOT_KEY_MODIFIERS, u32))> {
    let mut due = Vec::new();
    for (i, (action, mods, vk)) in keys.iter().enumerate() {
        let now = down(*vk);
        if now && !before[i] && held(*mods, loose, down) {
            due.push((*action, (*mods, *vk)));
        }
        before[i] = now;
    }
    due
}

fn run(app: &AppHandle, action: Action) {
    let state = app.state::<AppState>();
    let _ = app.emit("hotkey", action.key());
    match action {
        Action::SaveReplay => state.controller.save_replay(None),
        Action::ToggleRecording => state.controller.toggle_recording(),
        Action::PauseRecording => {
            let _ = state.controller.toggle_pause();
        }
        Action::OpenApp => crate::window::open(app),
        Action::ToggleMic => {
            state.controller.toggle_mic();
        }
        Action::ToggleProof => {
            let mut next = state.settings();
            next.proof.enabled = !next.proof.enabled;
            let (on, toast) = (next.proof.enabled, next.general.overlay_on_clip);
            match state.update_settings(next) {
                Ok(_) if toast => crate::overlay::show(if on { "Proof mode on" } else { "Proof mode off" }, ""),
                Ok(_) => {}
                Err(e) => log::warn!("proof mode hotkey: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_combinations() {
        let (m, k) = parse("Ctrl+Shift+F8").unwrap();
        assert_eq!(m, MOD_CONTROL | MOD_SHIFT);
        assert_eq!(k, 0x77);
        assert_eq!(parse("Alt+K").unwrap().1, b'K' as u32);
        assert_eq!(parse("Num5").unwrap().1, 0x65);
        assert!(parse("Ctrl+").is_none());
        assert!(parse("Ctrl+Banana").is_none());
    }

    #[test]
    fn caps_lock_works_alone_and_with_modifiers() {
        assert_eq!(parse("CapsLock"), Some((HOT_KEY_MODIFIERS(0), 0x14)));
        assert_eq!(parse("capslock"), Some((HOT_KEY_MODIFIERS(0), 0x14)));
        assert_eq!(parse("Ctrl+CapsLock"), Some((MOD_CONTROL, 0x14)));
        assert_eq!(key_name(0x14).as_deref(), Some("CapsLock"));
        assert!(parse("Caps Lock").is_none());
        // In a game it still fires with Shift, Ctrl or Alt held.
        assert_eq!(extras(HOT_KEY_MODIFIERS(0), 0x14).len(), 7);
    }

    #[test]
    fn other_modifiers_may_be_held_in_a_game() {
        let e = b'E' as u32;
        let all: Vec<_> = extras(MOD_CONTROL, e).into_iter().map(|x| x.1).collect();
        assert_eq!(
            all,
            [
                MOD_CONTROL | MOD_ALT,
                MOD_CONTROL | MOD_SHIFT,
                MOD_CONTROL | MOD_ALT | MOD_SHIFT
            ]
        );
        let ids: Vec<i32> = extras(MOD_CONTROL, e)
            .iter()
            .map(|x| EXTRA + ((Action::SaveReplay as i32) << 3) + x.0)
            .collect();
        assert!(ids.iter().all(|id| (id - EXTRA) >> 3 == Action::SaveReplay as i32));
        let f4: Vec<_> = extras(HOT_KEY_MODIFIERS(0), VK_F4.0 as u32).into_iter().map(|x| x.1).collect();
        assert!(!f4.is_empty() && f4.iter().all(|m| !m.contains(MOD_ALT)));
        assert!(extras(MOD_WIN, e).is_empty());
    }

    #[test]
    fn watched_combinations_match_like_registered_ones() {
        let pressed = |keys: &'static [VIRTUAL_KEY]| move |k: u32| keys.iter().any(|x| x.0 as u32 == k);
        assert!(held(MOD_CONTROL, false, pressed(&[VK_CONTROL])));
        assert!(!held(MOD_CONTROL, false, pressed(&[VK_CONTROL, VK_SHIFT])));
        assert!(held(MOD_CONTROL, true, pressed(&[VK_CONTROL, VK_SHIFT])));
        assert!(!held(MOD_CONTROL, true, pressed(&[VK_SHIFT])));
        assert!(!held(MOD_CONTROL | MOD_ALT, true, pressed(&[VK_CONTROL])));
    }

    /// A keyboard where exactly these keys are held.
    fn keyboard(keys: &[u32]) -> impl Fn(u32) -> bool + Copy + '_ {
        move |k| keys.contains(&k)
    }

    const E: u32 = b'E' as u32;
    const W: u32 = b'W' as u32;
    const L_CTRL: u32 = 0xA2;
    const R_CTRL: u32 = 0xA3;
    const L_SHIFT: u32 = 0xA0;
    const R_ALT: u32 = 0xA5;

    #[test]
    fn exactly_the_combination_fires_with_either_side_of_a_modifier() {
        assert!(strays(MOD_CONTROL, E, keyboard(&[0x11, L_CTRL, E])).is_empty());
        assert!(strays(MOD_CONTROL, E, keyboard(&[0x11, R_CTRL, E])).is_empty());
        assert!(strays(MOD_CONTROL, E, keyboard(&[0x11, L_CTRL, R_CTRL, E])).is_empty());
        let alt_f8 = parse("Alt+F8").unwrap();
        assert!(strays(alt_f8.0, alt_f8.1, keyboard(&[0x12, 0xA4, 0x77])).is_empty());
        let win = parse("Win+Shift+S").unwrap();
        assert!(strays(win.0, win.1, keyboard(&[0x5C, 0x10, L_SHIFT, b'S' as u32])).is_empty());
    }

    #[test]
    fn another_key_held_blocks_a_hotkey() {
        // Crouching on Ctrl while walking on W, then E to spit: no clip.
        assert_eq!(strays(MOD_CONTROL, E, keyboard(&[0x11, L_CTRL, W, E])), [W]);
        assert_eq!(strays(MOD_CONTROL, E, keyboard(&[0x20, 0x11, L_CTRL, E])), [0x20]);
        // An extra modifier, generic code and side both down, is named once.
        assert_eq!(strays(MOD_CONTROL, E, keyboard(&[0x10, L_SHIFT, 0x11, L_CTRL, E])), [L_SHIFT]);
        // A generic code alone (some programs send only that) still counts.
        assert_eq!(strays(MOD_CONTROL, E, keyboard(&[0x12, 0x11, L_CTRL, E])), [0x12]);
        assert_eq!(strays(MOD_CONTROL, E, keyboard(&[0x11, L_CTRL, 0x5B, E])), [0x5B]);
        let n: Vec<String> = strays(MOD_CONTROL, E, keyboard(&[0x11, L_CTRL, W, 0x20, L_SHIFT, 0x10, E]))
            .into_iter()
            .map(stray_name)
            .collect();
        assert_eq!(n, ["Space", "W", "Left Shift"]);
    }

    #[test]
    fn mouse_controller_and_media_buttons_never_block() {
        let held = [0x11, L_CTRL, E, 0x01, 0x02, 0x04, 0x05, 0x06, 0xC3, 0xC4, 0xD0, 0xDA, 0xAD, 0xB3, 0xE7, 0xE5, 0x15, 0xFF];
        assert!(strays(MOD_CONTROL, E, keyboard(&held)).is_empty());
        // Nothing outside the real keyboard ever counts.
        for vk in [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0xE7, 0xFF] {
            assert!(!counts(vk), "{vk:#x}");
        }
        for vk in 0xC3..=0xDA {
            assert!(!counts(vk), "controller {vk:#x}");
        }
        for vk in [0x08, 0x09, 0x0D, 0x1B, 0x20, W, 0x60, 0x87, 0xA0, 0xA5, 0xBA, 0xDE, 0xE2] {
            assert!(counts(vk), "{vk:#x}");
        }
    }

    #[test]
    fn lock_keys_count_only_while_physically_held() {
        // Switched on but not held: GetAsyncKeyState has no "held" bit then.
        assert!(!pressed(0x0001));
        assert!(!pressed(0));
        assert!(pressed(i16::MIN));
        assert!(pressed(i16::MIN | 1));
        // Caps Lock held while pressing a hotkey blocks it...
        assert_eq!(strays(MOD_CONTROL, E, keyboard(&[0x11, L_CTRL, 0x14, E])), [0x14]);
        assert_eq!(strays(MOD_CONTROL, E, keyboard(&[0x11, L_CTRL, 0x90, E])), [0x90]);
        // ...but Caps Lock as the hotkey itself is fine, alone or with a modifier.
        let caps = parse("CapsLock").unwrap();
        assert!(strays(caps.0, caps.1, keyboard(&[0x14])).is_empty());
        assert_eq!(strays(caps.0, caps.1, keyboard(&[0x14, W])), [W]);
        let ctrl_caps = parse("Ctrl+CapsLock").unwrap();
        assert!(strays(ctrl_caps.0, ctrl_caps.1, keyboard(&[0x11, R_CTRL, 0x14])).is_empty());
    }

    #[test]
    fn alt_gr_counts_as_ctrl_and_alt_like_windows_hotkeys() {
        // AltGr arrives as left Ctrl plus right Alt.
        let alt_gr = [0x11, L_CTRL, 0x12, R_ALT];
        let ctrl_alt = parse("Ctrl+Alt+E").unwrap();
        assert!(strays(ctrl_alt.0, ctrl_alt.1, keyboard(&[&alt_gr[..], &[E]].concat())).is_empty());
        let alt = parse("Alt+E").unwrap();
        assert_eq!(strays(alt.0, alt.1, keyboard(&[&alt_gr[..], &[E]].concat())), [L_CTRL]);
        assert_eq!(stray_name(R_ALT), "Right Alt");
    }

    #[test]
    fn strict_keybinds_keep_other_modifiers_out_in_games_too() {
        let ctrl = |keys: &'static [u32]| move |k: u32| keys.contains(&k);
        // Loose (strict off, in a game): Shift may be held as before.
        assert!(held(MOD_CONTROL, true, ctrl(&[0x11, 0x10])));
        // Strict: it may not.
        assert!(!held(MOD_CONTROL, false, ctrl(&[0x11, 0x10])));
        IN_GAME.store(true, Relaxed);
        STRICT.store(true, Relaxed);
        assert!(!loose());
        STRICT.store(false, Relaxed);
        assert!(loose());
        IN_GAME.store(false, Relaxed);
        assert!(!loose());
        STRICT.store(true, Relaxed);
    }

    #[test]
    fn letting_go_of_the_other_key_later_never_fires() {
        let keys: Keys = vec![(Action::SaveReplay, MOD_CONTROL, E)];
        let mut before = [false];
        let look = |held: &[u32], before: &mut [bool]| -> Vec<Vec<u32>> {
            pressed_now(&keys, before, false, keyboard(held))
                .into_iter()
                .map(|(_, (m, k))| strays(m, k, keyboard(held)))
                .collect()
        };
        // W and Ctrl held, E goes down: seen once, and blocked by W.
        assert_eq!(look(&[W, 0x11, L_CTRL, E], &mut before), [vec![W]]);
        // W let go while Ctrl+E stay down: nothing new.
        assert!(look(&[0x11, L_CTRL, E], &mut before).is_empty());
        assert!(look(&[0x11, L_CTRL, E], &mut before).is_empty());
        // E let go and pressed again on its own: a clean new press.
        assert!(look(&[0x11, L_CTRL], &mut before).is_empty());
        assert_eq!(look(&[0x11, L_CTRL, E], &mut before), [Vec::<u32>::new()]);
        // With an extra modifier, the press is still seen (the strict check then names it).
        let mut before = [false];
        assert!(look(&[0x11, L_CTRL, E], &mut before).len() == 1);
        let mut before = [false];
        let seen = pressed_now(&keys, &mut before, true, keyboard(&[0x11, L_CTRL, 0x10, L_SHIFT, E]));
        let (_, (m, k)) = seen[0];
        assert_eq!(strays(m, k, keyboard(&[0x11, L_CTRL, 0x10, L_SHIFT, E])), [L_SHIFT]);
        // E first and Ctrl after is not the combination being pressed.
        let mut before = [false];
        assert!(look(&[E], &mut before).is_empty());
        assert!(look(&[E, 0x11, L_CTRL], &mut before).is_empty());
    }

    #[test]
    fn one_press_seen_by_both_paths_is_decided_once() {
        let t = Instant::now();
        let mut slot = None;
        // The registered hotkey skips it (another key held)...
        assert!(fresh(&mut slot, t));
        // ...and the watcher seeing the same press a poll later, after the key was let go,
        // does not fire it late.
        assert!(!fresh(&mut slot, t + Duration::from_millis(25)));
        assert!(!fresh(&mut slot, t + Duration::from_millis(150)));
        // A new press later is decided on its own.
        assert!(fresh(&mut slot, t + Duration::from_millis(400)));
    }

    #[test]
    fn same_combination_alone_cannot_be_told_apart() {
        // If a game uses exactly Ctrl+E with nothing else held, strict mode lets it fire: it is
        // the hotkey being pressed.
        assert!(strays(MOD_CONTROL, E, keyboard(&[0x11, L_CTRL, E])).is_empty());
    }

    #[test]
    fn keys_read_directly_are_named_as_settings_name_them() {
        for name in ["Z", "7", "F8", "F24", "Num3", "Space", "PageUp", "NumAdd", "CapsLock", "\\", "'"] {
            let (_, vk) = parse(&format!("Alt+{name}")).unwrap();
            assert_eq!(key_name(vk).as_deref(), Some(name));
        }
        assert_eq!(key_name(0x10), None);
        assert!(known_owner(MOD_ALT, 'Z' as u32).contains("NVIDIA"));
        assert!(known_owner(MOD_ALT, VK_F1.0 as u32 + 8).contains("overlay"));
        assert!(!known_owner(MOD_CONTROL, 'E' as u32).contains("overlay"));
    }
}
