//! The keys the input overlay can show: a browser `KeyboardEvent.code` maps to the Windows key
//! it is read from and the short label drawn on it. Codes that are not listed here are never read.

/// The Windows virtual key for a key code, or nothing for a code the overlay does not support.
pub fn virtual_key(code: &str) -> Option<u16> {
    if let Some(c) = code.strip_prefix("Key") {
        let b = single(c)?;
        return b.is_ascii_uppercase().then_some(b as u16);
    }
    if let Some(d) = code.strip_prefix("Digit") {
        let b = single(d)?;
        return b.is_ascii_digit().then_some(b as u16);
    }
    if let Some(d) = code.strip_prefix("Numpad") {
        if let Some(b) = single(d).filter(u8::is_ascii_digit) {
            return Some(0x60 + (b - b'0') as u16);
        }
    }
    if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    let vk = match code {
        "Space" => 0x20,
        "ShiftLeft" => 0xA0,
        "ShiftRight" => 0xA1,
        "ControlLeft" => 0xA2,
        "ControlRight" => 0xA3,
        "AltLeft" => 0xA4,
        "AltRight" => 0xA5,
        "Tab" => 0x09,
        "CapsLock" => 0x14,
        "Escape" => 0x1B,
        "Enter" | "NumpadEnter" => 0x0D,
        "Backspace" => 0x08,
        "ArrowLeft" => 0x25,
        "ArrowUp" => 0x26,
        "ArrowRight" => 0x27,
        "ArrowDown" => 0x28,
        "Insert" => 0x2D,
        "Delete" => 0x2E,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "Backquote" => 0xC0,
        "Minus" => 0xBD,
        "Equal" => 0xBB,
        "BracketLeft" => 0xDB,
        "BracketRight" => 0xDD,
        "Backslash" => 0xDC,
        "Semicolon" => 0xBA,
        "Quote" => 0xDE,
        "Comma" => 0xBC,
        "Period" => 0xBE,
        "Slash" => 0xBF,
        "NumpadAdd" => 0x6B,
        "NumpadSubtract" => 0x6D,
        "NumpadMultiply" => 0x6A,
        "NumpadDivide" => 0x6F,
        "NumpadDecimal" => 0x6E,
        "MouseBack" => 0x05,
        "MouseForward" => 0x06,
        _ => return None,
    };
    Some(vk)
}

fn single(s: &str) -> Option<u8> {
    match s.as_bytes() {
        [b] => Some(*b),
        _ => None,
    }
}

/// The short label drawn on a key.
pub fn label(code: &str) -> String {
    if let Some(c) = code.strip_prefix("Key").or_else(|| code.strip_prefix("Digit")) {
        return c.to_string();
    }
    if let Some(d) = code.strip_prefix("Numpad").filter(|d| d.len() == 1) {
        return format!("Num {d}");
    }
    let s = match code {
        "Space" => "Space",
        "ShiftLeft" | "ShiftRight" => "Shift",
        "ControlLeft" | "ControlRight" => "Ctrl",
        "AltLeft" | "AltRight" => "Alt",
        "Tab" => "Tab",
        "CapsLock" => "Caps",
        "Escape" => "Esc",
        "Enter" | "NumpadEnter" => "Enter",
        "Backspace" => "Back",
        "ArrowLeft" => "\u{2190}",
        "ArrowUp" => "\u{2191}",
        "ArrowRight" => "\u{2192}",
        "ArrowDown" => "\u{2193}",
        "Insert" => "Ins",
        "Delete" => "Del",
        "Home" => "Home",
        "End" => "End",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        "Backquote" => "`",
        "Minus" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "NumpadAdd" => "+",
        "NumpadSubtract" => "-",
        "NumpadMultiply" => "*",
        "NumpadDivide" => "/",
        "NumpadDecimal" => ".",
        "MouseBack" => "M4",
        "MouseForward" => "M5",
        other => return other.to_string(),
    };
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_game_keys_map_to_their_windows_keys() {
        assert_eq!(virtual_key("KeyW"), Some(0x57));
        assert_eq!(virtual_key("KeyA"), Some(0x41));
        assert_eq!(virtual_key("Digit1"), Some(0x31));
        assert_eq!(virtual_key("Space"), Some(0x20));
        assert_eq!(virtual_key("ShiftLeft"), Some(0xA0));
        assert_eq!(virtual_key("ControlLeft"), Some(0xA2));
        assert_eq!(virtual_key("CapsLock"), Some(0x14));
        assert_eq!(virtual_key("F1"), Some(0x70));
        assert_eq!(virtual_key("F12"), Some(0x7B));
        assert_eq!(virtual_key("Numpad5"), Some(0x65));
        assert_eq!(virtual_key("MouseBack"), Some(0x05));
    }

    #[test]
    fn unknown_or_odd_codes_are_never_read() {
        for code in ["", "Key", "KeyWW", "Keyw", "Digit", "F0", "F25", "MetaLeft", "Fn", "Unidentified", "Numpad"] {
            assert_eq!(virtual_key(code), None, "{code}");
        }
    }

    #[test]
    fn labels_stay_short() {
        assert_eq!(label("KeyW"), "W");
        assert_eq!(label("Digit4"), "4");
        assert_eq!(label("ShiftLeft"), "Shift");
        assert_eq!(label("ControlRight"), "Ctrl");
        assert_eq!(label("CapsLock"), "Caps");
        assert_eq!(label("Space"), "Space");
        assert_eq!(label("F5"), "F5");
    }
}
