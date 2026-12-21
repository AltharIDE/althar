//! Keys as macOS knows them. The window names a key by its Windows key code ([`crate::protocol::ToHelper::Key`]),
//! which Chromium reads on Linux and Windows. On macOS CEF makes a key from what an `NSEvent` carries, the Mac's own
//! virtual key code and the characters, and never reads the Windows code: a key that comes with neither is read as a
//! modifier changing, so an arrow or Enter did nothing. The helper fills both in from here, and carries out what
//! Command+C and its kin ask, which Chromium leaves to the app on the Mac ([`edit_of`]).

/// The Mac's virtual key code for a Windows key code, and the character AppKit gives the key where the window gave
/// none: a letter's own, and for a key that types nothing (an arrow, Home, F5) the one `NSEvent` has for it in
/// Unicode's private use. No character for a modifier, which AppKit says as flags changing; none at all for a key the
/// window doesn't send.
pub fn of(windows: i32) -> Option<(i32, Option<u16>)> {
    let (code, character): (i32, u16) = match windows {
        0x08 => (0x33, 0x7f),
        0x09 => (0x30, 0x09),
        0x0d => (0x24, 0x0d),
        // Shift, Control, Option and Command.
        0x10 => return Some((0x38, None)),
        0x11 => return Some((0x3b, None)),
        0x12 => return Some((0x3a, None)),
        0x5b => return Some((0x37, None)),
        0x1b => (0x35, 0x1b),
        0x20 => (0x31, 0x20),
        // Page Up, Page Down, End, Home, the arrows, Insert (the Mac's Help) and Delete.
        0x21 => (0x74, 0xf72c),
        0x22 => (0x79, 0xf72d),
        0x23 => (0x77, 0xf72b),
        0x24 => (0x73, 0xf729),
        0x25 => (0x7b, 0xf702),
        0x26 => (0x7e, 0xf700),
        0x27 => (0x7c, 0xf703),
        0x28 => (0x7d, 0xf701),
        0x2d => (0x72, 0xf727),
        0x2e => (0x75, 0xf728),
        0x30..=0x39 => {
            const DIGITS: [i32; 10] = [0x1d, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1a, 0x1c, 0x19];
            (DIGITS[(windows - 0x30) as usize], windows as u16)
        }
        0x41..=0x5a => {
            const LETTERS: [i32; 26] = [
                0x00, 0x0b, 0x08, 0x02, 0x0e, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2e, 0x2d,
                0x1f, 0x23, 0x0c, 0x0f, 0x01, 0x11, 0x20, 0x09, 0x0d, 0x07, 0x10, 0x06,
            ];
            // The letter without Shift, as AppKit's characters ignoring modifiers are.
            (LETTERS[(windows - 0x41) as usize], windows as u16 + 0x20)
        }
        // F1 to F12.
        0x70..=0x7b => {
            const FUNCTIONS: [i32; 12] = [
                0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x67, 0x6f,
            ];
            let nth = (windows - 0x70) as usize;
            (FUNCTIONS[nth], 0xf704 + nth as u16)
        }
        0xba => (0x29, b';' as u16),
        0xbb => (0x18, b'=' as u16),
        0xbc => (0x2b, b',' as u16),
        0xbd => (0x1b, b'-' as u16),
        0xbe => (0x2f, b'.' as u16),
        0xbf => (0x2c, b'/' as u16),
        0xc0 => (0x32, b'`' as u16),
        0xdb => (0x21, b'[' as u16),
        0xdc => (0x2a, b'\\' as u16),
        0xdd => (0x1e, b']' as u16),
        0xde => (0x27, b'\'' as u16),
        _ => return None,
    };
    Some((code, Some(character)))
}

/// What a key with Command held does to a page's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

/// The edit a key asks for on macOS, by its Windows key code and the modifiers held ([`crate::protocol::modifiers`]).
/// Blink binds Control+C and its kin itself on Linux and Windows; on the Mac it leaves Command+C to the app, where a
/// browser's Edit menu has them as its key equivalents, and the helper has no menu: it tells the focused frame.
pub fn edit_of(windows: i32, modifiers: u32) -> Option<Edit> {
    use crate::protocol::modifiers::{ALT, COMMAND, CONTROL, SHIFT};
    if modifiers & COMMAND == 0 || modifiers & (CONTROL | ALT) != 0 {
        return None;
    }
    match (windows, modifiers & SHIFT != 0) {
        (0x43, false) => Some(Edit::Copy),
        (0x58, false) => Some(Edit::Cut),
        (0x56, false) => Some(Edit::Paste),
        (0x41, false) => Some(Edit::SelectAll),
        (0x5a, false) => Some(Edit::Undo),
        (0x5a, true) => Some(Edit::Redo),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_and_a_letter_is_the_edit_menu_s_and_nothing_else_is() {
        use crate::protocol::modifiers::{ALT, COMMAND, CONTROL, SHIFT};
        assert_eq!(edit_of(0x43, COMMAND), Some(Edit::Copy));
        assert_eq!(edit_of(0x56, COMMAND), Some(Edit::Paste));
        assert_eq!(edit_of(0x58, COMMAND), Some(Edit::Cut));
        assert_eq!(edit_of(0x41, COMMAND), Some(Edit::SelectAll));
        assert_eq!(edit_of(0x5a, COMMAND), Some(Edit::Undo));
        assert_eq!(edit_of(0x5a, COMMAND | SHIFT), Some(Edit::Redo));
        assert_eq!(edit_of(0x43, CONTROL), None, "Control+C is the page's own");
        assert_eq!(edit_of(0x43, COMMAND | ALT), None);
        assert_eq!(edit_of(0x43, 0), None);
        assert_eq!(edit_of(0x42, COMMAND), None);
    }

    #[test]
    fn an_arrow_and_enter_are_the_mac_s_own_keys_with_the_characters_appkit_gives_them() {
        assert_eq!(of(0x28), Some((0x7d, Some(0xf701))), "down");
        assert_eq!(of(0x26), Some((0x7e, Some(0xf700))), "up");
        assert_eq!(of(0x0d), Some((0x24, Some(0x0d))), "return");
        assert_eq!(of(0x1b), Some((0x35, Some(0x1b))), "escape");
        assert_eq!(of(0x70), Some((0x7a, Some(0xf704))), "F1");
    }

    #[test]
    fn a_letter_is_its_key_and_itself_unshifted_and_a_modifier_types_nothing() {
        assert_eq!(of(0x41), Some((0x00, Some(u16::from(b'a')))));
        assert_eq!(of(0x43), Some((0x08, Some(u16::from(b'c')))));
        assert_eq!(of(0x5a), Some((0x06, Some(u16::from(b'z')))));
        assert_eq!(of(0x31), Some((0x12, Some(u16::from(b'1')))));
        assert_eq!(of(0x10), Some((0x38, None)), "shift");
        assert_eq!(of(0x5b), Some((0x37, None)), "command");
        assert_eq!(of(0xff), None);
    }

    #[test]
    fn no_two_keys_the_window_sends_are_one_key_on_the_mac() {
        let mut seen = std::collections::HashMap::new();
        for windows in 0..=0xff {
            if let Some((code, _)) = of(windows) {
                assert_eq!(seen.insert(code, windows), None, "{windows:#x}");
            }
        }
        assert_eq!(seen.len(), 19 + 10 + 26 + 12 + 11);
    }
}
