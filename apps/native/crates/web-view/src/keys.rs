//! A GPUI keystroke as Chromium reads a key: its Windows key code (what Chromium reads on every platform), the
//! character it types, and the modifiers as Chromium's event flags.

use althar_web::protocol::modifiers;
use gpui_kit::Modifiers;

/// The modifiers held, as Chromium's `EVENTFLAG_*` bits.
pub fn flags(held: &Modifiers) -> u32 {
    let mut flags = 0;
    if held.shift {
        flags |= modifiers::SHIFT;
    }
    if held.control {
        flags |= modifiers::CONTROL;
    }
    if held.alt {
        flags |= modifiers::ALT;
    }
    if held.platform {
        flags |= modifiers::COMMAND;
    }
    flags
}

/// The Windows key code of a key, by GPUI's name for it; 0 for one Chromium needn't know by its code.
pub fn windows_code(key: &str) -> i32 {
    match key {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0d,
        "shift" => 0x10,
        "control" => 0x11,
        "alt" => 0x12,
        "escape" => 0x1b,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2d,
        "delete" => 0x2e,
        "platform" | "cmd" | "super" => 0x5b,
        _ => {
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphanumeric() => c.to_ascii_uppercase() as i32,
                (Some(c), None) => match c {
                    ';' | ':' => 0xba,
                    '=' | '+' => 0xbb,
                    ',' | '<' => 0xbc,
                    '-' | '_' => 0xbd,
                    '.' | '>' => 0xbe,
                    '/' | '?' => 0xbf,
                    '`' | '~' => 0xc0,
                    '[' | '{' => 0xdb,
                    '\\' | '|' => 0xdc,
                    ']' | '}' => 0xdd,
                    '\'' | '"' => 0xde,
                    '!' => 0x31,
                    '@' => 0x32,
                    '#' => 0x33,
                    '$' => 0x34,
                    '%' => 0x35,
                    '^' => 0x36,
                    '&' => 0x37,
                    '*' => 0x38,
                    '(' => 0x39,
                    ')' => 0x30,
                    _ => 0,
                },
                _ => match key.strip_prefix('f').and_then(|n| n.parse::<i32>().ok()) {
                    Some(n @ 1..=24) => 0x6f + n,
                    _ => 0,
                },
            }
        }
    }
}

/// Whether a key is one a US keyboard types with Shift. GPUI names such a key by its symbol and may not say Shift is
/// held, and Chromium reads a page's `key` from the code and Shift: without it `!` would be a `1`.
pub fn shifted(key: &str) -> bool {
    let mut chars = key.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(c), None) if "!@#$%^&*()_+{}|:\"<>?~".contains(c)
    )
}

/// The character a key types that GPUI doesn't give as typed: Enter, Tab and Space.
pub fn typed_by(key: &str) -> Option<char> {
    match key {
        "enter" => Some('\r'),
        "tab" => Some('\t'),
        "space" => Some(' '),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_by_its_windows_code() {
        assert_eq!(windows_code("a"), 0x41);
        assert_eq!(windows_code("7"), 0x37);
        assert_eq!(windows_code("enter"), 0x0d);
        assert_eq!(windows_code("left"), 0x25);
        assert_eq!(windows_code("f5"), 0x74);
        assert_eq!(windows_code("/"), 0xbf);
        assert_eq!(windows_code("unknown"), 0);
        // A symbol Shift types is its key's code with Shift.
        assert_eq!((windows_code("!"), shifted("!")), (0x31, true));
        assert_eq!((windows_code(")"), shifted(")")), (0x30, true));
        assert_eq!((windows_code("_"), shifted("_")), (0xbd, true));
        assert!(!shifted("1") && !shifted("-") && !shifted("enter"));
        assert_eq!(typed_by("enter"), Some('\r'));
        assert_eq!(typed_by("a"), None);
    }

    #[test]
    fn modifiers_are_chromium_s_flags() {
        let held = Modifiers {
            shift: true,
            control: true,
            ..Default::default()
        };
        assert_eq!(flags(&held), modifiers::SHIFT | modifiers::CONTROL);
        assert_eq!(flags(&Modifiers::default()), 0);
    }
}
