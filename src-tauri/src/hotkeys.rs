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
}

const ACTIONS: [Action; 5] = [
    Action::SaveReplay,
    Action::ToggleRecording,
    Action::PauseRecording,
    Action::OpenApp,
    Action::ToggleMic,
];

impl Action {
    fn key(self) -> &'static str {
        match self {
            Action::SaveReplay => "saveReplay",
            Action::ToggleRecording => "toggleRecording",
            Action::PauseRecording => "pauseRecording",
            Action::OpenApp => "openApp",
            Action::ToggleMic => "toggleMic",
        }
    }

    fn combo(self, h: &Hotkeys) -> &str {
        match self {
            Action::SaveReplay => &h.save_replay,
            Action::ToggleRecording => &h.toggle_recording,
            Action::PauseRecording => &h.pause_recording,
            Action::OpenApp => &h.open_app,
            Action::ToggleMic => &h.toggle_mic,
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
static LAST: Mutex<[Option<Instant>; 6]> = Mutex::new([None; 6]);

pub fn problems() -> Vec<HotkeyProblem> {
    PROBLEMS.lock().clone()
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
                        let id = if id >= EXTRA { (id - EXTRA) >> 3 } else { id };
                        if let Some(a) = ACTIONS.iter().find(|a| **a as i32 == id) {
                            run(&app, *a);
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
                        if IN_GAME.load(Relaxed) {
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
    if IN_GAME.load(Relaxed) {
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

fn held(mods: HOT_KEY_MODIFIERS, in_game: bool, down: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    let is = [
        (MOD_CONTROL, down(VK_CONTROL)),
        (MOD_ALT, down(VK_MENU)),
        (MOD_SHIFT, down(VK_SHIFT)),
        (MOD_WIN, down(VK_LWIN) || down(VK_RWIN)),
    ];
    is.iter().all(|(m, pressed)| {
        let wanted = mods.contains(*m);
        *pressed == wanted || (in_game && *pressed)
    })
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
            let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } as u16 & 0x8000 != 0;
            let mut before: Vec<bool> = keys.iter().map(|k| down(VIRTUAL_KEY(k.2 as u16))).collect();
            while WATCH.load(Relaxed) == mine {
                std::thread::sleep(Duration::from_millis(25));
                for (i, (action, mods, vk)) in keys.iter().enumerate() {
                    let now = down(VIRTUAL_KEY(*vk as u16));
                    if now && !before[i] && held(*mods, IN_GAME.load(Relaxed), down) {
                        run(&app, *action);
                    }
                    before[i] = now;
                }
            }
        });
}

fn run(app: &AppHandle, action: Action) {
    let state = app.state::<AppState>();
    {
        let mut last = LAST.lock();
        let slot = &mut last[action as usize];
        if slot.is_some_and(|t| t.elapsed() < Duration::from_millis(200)) {
            return;
        }
        *slot = Some(Instant::now());
    }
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
        let pressed = |keys: &'static [VIRTUAL_KEY]| move |k: VIRTUAL_KEY| keys.contains(&k);
        assert!(held(MOD_CONTROL, false, pressed(&[VK_CONTROL])));
        assert!(!held(MOD_CONTROL, false, pressed(&[VK_CONTROL, VK_SHIFT])));
        assert!(held(MOD_CONTROL, true, pressed(&[VK_CONTROL, VK_SHIFT])));
        assert!(!held(MOD_CONTROL, true, pressed(&[VK_SHIFT])));
        assert!(!held(MOD_CONTROL | MOD_ALT, true, pressed(&[VK_CONTROL])));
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
