//! What a key sends the shell, as xterm.js sends it (`evaluateKeyboardEvent`), and what the mouse says to a program that
//! asked for it. Letters without a modifier aren't here: they are typed, through the system's input, which composes them.

use alacritty_terminal::term::TermMode;
use althar_kit_chrome::terminal_view::KeyPress;
use gpui_kit::{Keystroke, Modifiers};

/// A key as the kit's own functions read one: named as a browser names it.
pub fn key_press(key: &Keystroke) -> KeyPress {
    let name = match key.key.as_str() {
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "backspace" => "Backspace",
        "enter" => "Enter",
        "escape" => "Escape",
        "tab" => "Tab",
        "space" => " ",
        other => other,
    };
    KeyPress {
        key: name.to_owned(),
        meta: key.modifiers.platform,
        alt: key.modifiers.alt,
        ctrl: key.modifiers.control,
        shift: key.modifiers.shift,
    }
}

/// The modifiers as a sequence says them, one more than their sum; 1 for none.
fn code_of(held: &Modifiers) -> u8 {
    1 + u8::from(held.shift)
        + 2 * u8::from(held.alt)
        + 4 * u8::from(held.control)
        + 8 * u8::from(held.platform)
}

/// What a key sends; none for one the terminal doesn't send, or that is typed. `mac` is whether Option writes a letter
/// of its own there rather than going before one.
pub fn sent_by(key: &Keystroke, mode: TermMode, mac: bool) -> Option<String> {
    let held = &key.modifiers;
    let code = code_of(held);
    let app = mode.contains(TermMode::APP_CURSOR);
    let before = if held.alt { "\x1b" } else { "" };
    let letter = |letter: char| {
        Some(if code > 1 {
            format!("\x1b[1;{code}{letter}")
        } else if app {
            format!("\x1bO{letter}")
        } else {
            format!("\x1b[{letter}")
        })
    };
    let tilde = |number: u8| {
        Some(if code > 1 {
            format!("\x1b[{number};{code}~")
        } else {
            format!("\x1b[{number}~")
        })
    };
    match key.key.as_str() {
        "backspace" => Some(format!(
            "{before}{}",
            if held.control { '\x08' } else { '\x7f' }
        )),
        "tab" if held.shift => Some("\x1b[Z".into()),
        "tab" => Some("\t".into()),
        "enter" => Some(format!("{before}\r")),
        "escape" => Some(format!("{before}\x1b")),
        "up" | "down" | "left" | "right" if held.platform => None,
        "up" => letter('A'),
        "down" => letter('B'),
        "right" => letter('C'),
        "left" => letter('D'),
        "home" => letter('H'),
        "end" => letter('F'),
        // Left to the system's own paste and copy.
        "insert" if held.shift || held.control => None,
        "insert" => Some("\x1b[2~".into()),
        "delete" => tilde(3),
        // With Shift they scroll the terminal itself.
        "pageup" | "pagedown" if held.shift => None,
        "pageup" | "pagedown" => {
            let number = if key.key == "pageup" { 5 } else { 6 };
            Some(if held.control {
                format!("\x1b[{number};{code}~")
            } else {
                format!("\x1b[{number}~")
            })
        }
        "f1" | "f2" | "f3" | "f4" => {
            let letter = char::from(b'P' + key.key.as_bytes()[1] - b'1');
            Some(if code > 1 {
                format!("\x1b[1;{code}{letter}")
            } else {
                format!("\x1bO{letter}")
            })
        }
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        _ if held.platform => None,
        other => with_control_or_alt(other, key, mac),
    }
}

fn with_control_or_alt(name: &str, key: &Keystroke, mac: bool) -> Option<String> {
    let held = &key.modifiers;
    let one = if name == "space" { " " } else { name };
    let mut chars = one.chars();
    let (c, None) = (chars.next()?, chars.next()) else {
        return None;
    };
    if held.control && !held.alt {
        let control = match c.to_ascii_lowercase() {
            c @ 'a'..='z' if !held.shift => c as u8 - b'a' + 1,
            ' ' | '@' | '2' if c != '2' || held.shift => 0,
            c @ '3'..='7' if !held.shift => c as u8 - b'3' + 27,
            '8' if !held.shift => 0x7f,
            '[' => 27,
            '\\' => 28,
            ']' => 29,
            '_' => 31,
            '-' if held.shift => 31,
            _ => return None,
        };
        return Some(char::from(control).to_string());
    }
    if held.alt && !mac {
        // What the key writes: a letter's own, a mark's as Shift makes it.
        let c = match c {
            'a'..='z' if held.control => char::from(c as u8 - b'a' + 1),
            ' ' if held.control => '\0',
            'a'..='z' if held.shift => c.to_ascii_uppercase(),
            _ if held.control => return None,
            _ => (key.key_char.as_deref())
                .and_then(|typed| typed.chars().next())
                .unwrap_or(c),
        };
        return Some(format!("\x1b{c}"));
    }
    None
}

/// What is typed or pasted as the shell reads it: its lines ended as the Enter key ends one, and, where the shell asked
/// to tell a paste from typing, said to be one, with nothing in it that could say the paste is over.
pub fn pasted(text: &str, mode: TermMode) -> String {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if mode.contains(TermMode::BRACKETED_PASTE) {
        format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "\u{241b}"))
    } else {
        text
    }
}

/// What the mouse did over a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseDid {
    Down,
    Up,
    /// Moved, with a button held or none.
    Moved,
    WheelUp,
    WheelDown,
}

/// What a program that asked for the mouse is told of it; none where it didn't ask for this. `button` is 0 for the left,
/// 1 the middle, 2 the right, none for none held; the cell counts from 0.
pub fn mouse_said(
    did: MouseDid,
    button: Option<u8>,
    col: usize,
    row: usize,
    held: &Modifiers,
    mode: TermMode,
) -> Option<String> {
    if !mode.intersects(TermMode::MOUSE_MODE) {
        return None;
    }
    if did == MouseDid::Moved {
        let wanted = mode.contains(TermMode::MOUSE_MOTION)
            || mode.contains(TermMode::MOUSE_DRAG) && button.is_some();
        if !wanted {
            return None;
        }
    }
    let sgr = mode.contains(TermMode::SGR_MOUSE);
    let which = match did {
        MouseDid::WheelUp => 64,
        MouseDid::WheelDown => 65,
        MouseDid::Moved => 32 + button.unwrap_or(3) as u32,
        MouseDid::Up if !sgr => 3,
        _ => button.unwrap_or(0) as u32,
    };
    let code =
        which + 4 * u32::from(held.shift) + 8 * u32::from(held.alt) + 16 * u32::from(held.control);
    let (col, row) = (col as u32 + 1, row as u32 + 1);
    if sgr {
        let end = if did == MouseDid::Up { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{col};{row}{end}"));
    }
    // The old way has a character for each number, which past 223 isn't one.
    let (code, col, row) = (code + 32, col + 32, row + 32);
    let most = if mode.contains(TermMode::UTF8_MOUSE) {
        2047
    } else {
        // The connection carries text, in which a byte past 127 isn't one: said only where it is.
        127
    };
    if col > most || row > most {
        return None;
    }
    let mut said = String::from("\x1b[M");
    for number in [code, col, row] {
        said.push(char::from_u32(number)?);
    }
    Some(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(key: &'static str) -> Option<String> {
        sent_by(&Keystroke::parse(key).unwrap(), TermMode::default(), false)
    }

    #[test]
    fn keys_send_what_xterm_sends() {
        for (key, said) in [
            ("up", "\x1b[A"),
            ("ctrl-left", "\x1b[1;5D"),
            ("shift-alt-end", "\x1b[1;4F"),
            ("home", "\x1b[H"),
            ("delete", "\x1b[3~"),
            ("shift-delete", "\x1b[3;2~"),
            ("pageup", "\x1b[5~"),
            ("f1", "\x1bOP"),
            ("f4", "\x1bOS"),
            ("shift-f3", "\x1b[1;2R"),
            ("f5", "\x1b[15~"),
            ("ctrl-f12", "\x1b[24;5~"),
            ("backspace", "\x7f"),
            ("ctrl-backspace", "\x08"),
            ("alt-backspace", "\x1b\x7f"),
            ("shift-tab", "\x1b[Z"),
            ("enter", "\r"),
            ("alt-enter", "\x1b\r"),
            ("escape", "\x1b"),
            ("ctrl-c", "\x03"),
            ("ctrl-z", "\x1a"),
            ("ctrl-space", "\0"),
            ("ctrl-[", "\x1b"),
            ("ctrl-\\", "\x1c"),
            ("alt-b", "\x1bb"),
            ("alt-shift-b", "\x1bB"),
            ("ctrl-alt-c", "\x1b\x03"),
        ] {
            assert_eq!(sent(key).as_deref(), Some(said), "{key}");
        }
    }

    #[test]
    fn what_is_typed_or_the_windows_isnt_sent_as_a_key() {
        for key in [
            "a",
            "shift-a",
            "space",
            "cmd-c",
            "shift-pageup",
            "shift-insert",
            "ctrl-shift-c",
        ] {
            assert_eq!(sent(key), None, "{key}");
        }
        // Option writes a letter of its own on a Mac.
        let option = Keystroke::parse("alt-b").unwrap();
        assert_eq!(sent_by(&option, TermMode::default(), true), None);
    }

    #[test]
    fn a_full_screen_programs_arrows_are_its_own() {
        let up = Keystroke::parse("up").unwrap();
        let app = TermMode::default() | TermMode::APP_CURSOR;
        assert_eq!(sent_by(&up, app, false).as_deref(), Some("\x1bOA"));
    }

    #[test]
    fn a_paste_cant_say_it_is_over() {
        let plain = TermMode::default();
        assert_eq!(pasted("a\r\nb\nc", plain), "a\rb\rc");
        assert_eq!(
            pasted("rm\x1b[201~\n", plain | TermMode::BRACKETED_PASTE),
            "\x1b[200~rm\u{241b}[201~\r\x1b[201~"
        );
    }

    #[test]
    fn the_mouse_is_said_only_to_a_program_that_asked() {
        let none = Modifiers::default();
        let said = |did, button, mode| mouse_said(did, button, 4, 2, &none, mode);
        assert_eq!(said(MouseDid::Down, Some(0), TermMode::default()), None);
        let sgr = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        assert_eq!(
            said(MouseDid::Down, Some(0), sgr).as_deref(),
            Some("\x1b[<0;5;3M")
        );
        assert_eq!(
            said(MouseDid::Up, Some(2), sgr).as_deref(),
            Some("\x1b[<2;5;3m")
        );
        assert_eq!(
            said(MouseDid::WheelDown, None, sgr).as_deref(),
            Some("\x1b[<65;5;3M")
        );
        assert_eq!(said(MouseDid::Moved, Some(0), sgr), None);
        let drags = sgr | TermMode::MOUSE_DRAG;
        assert_eq!(
            said(MouseDid::Moved, Some(0), drags).as_deref(),
            Some("\x1b[<32;5;3M")
        );
        assert_eq!(said(MouseDid::Moved, None, drags), None);
        let old = TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(
            said(MouseDid::Down, Some(0), old).as_deref(),
            Some("\x1b[M %#")
        );
        assert_eq!(
            mouse_said(MouseDid::Down, Some(0), 200, 2, &none, old),
            None
        );
    }
}
