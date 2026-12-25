//! A key as the system gives it, for [`super::felt`]: on a Mac by its window's own view, which draws at once for a key and not
//! as the display next beats, as a key handed to GPUI's window would have to wait for.

use gpui_kit::{Keystroke, Window};

/// The view a key goes to, and the key as the system says it; none for one it can't say, which GPUI is handed.
pub(super) struct Pressed {
    #[cfg(target_os = "macos")]
    view: std::ptr::NonNull<std::ffi::c_void>,
    #[cfg(target_os = "macos")]
    key: mac::Key,
}

impl Pressed {
    #[cfg(target_os = "macos")]
    pub(super) fn of(keystroke: &Keystroke, window: &Window) -> Option<Pressed> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::AppKit(handle)) => Some(Pressed {
                view: handle.ns_view,
                key: mac::Key::of(keystroke)?,
            }),
            _ => None,
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn of(_: &Keystroke, _: &Window) -> Option<Pressed> {
        None
    }

    /// Outside any update of the app, which the view begins one of its own for.
    pub(super) fn sent(self) {
        #[cfg(target_os = "macos")]
        mac::send(self.view, &self.key);
    }
}

#[cfg(any(target_os = "macos", test))]
mod mac {
    use gpui_kit::Keystroke;

    const SHIFT: usize = 1 << 17;
    const CONTROL: usize = 1 << 18;
    const OPTION: usize = 1 << 19;
    const COMMAND: usize = 1 << 20;

    /// A key of a US keyboard: which it is, what it types with no modifier and with those held, and those.
    #[derive(Debug, PartialEq)]
    pub(super) struct Key {
        pub(super) code: u16,
        pub(super) plain: String,
        pub(super) types: String,
        pub(super) flags: usize,
    }

    /// Each key's character with nothing held and with Shift, by its code.
    const KEYS: [(char, char, u16); 47] = [
        ('a', 'A', 0),
        ('s', 'S', 1),
        ('d', 'D', 2),
        ('f', 'F', 3),
        ('h', 'H', 4),
        ('g', 'G', 5),
        ('z', 'Z', 6),
        ('x', 'X', 7),
        ('c', 'C', 8),
        ('v', 'V', 9),
        ('b', 'B', 11),
        ('q', 'Q', 12),
        ('w', 'W', 13),
        ('e', 'E', 14),
        ('r', 'R', 15),
        ('y', 'Y', 16),
        ('t', 'T', 17),
        ('1', '!', 18),
        ('2', '@', 19),
        ('3', '#', 20),
        ('4', '$', 21),
        ('6', '^', 22),
        ('5', '%', 23),
        ('=', '+', 24),
        ('9', '(', 25),
        ('7', '&', 26),
        ('-', '_', 27),
        ('8', '*', 28),
        ('0', ')', 29),
        (']', '}', 30),
        ('o', 'O', 31),
        ('u', 'U', 32),
        ('[', '{', 33),
        ('i', 'I', 34),
        ('p', 'P', 35),
        ('l', 'L', 37),
        ('j', 'J', 38),
        ('\'', '"', 39),
        ('k', 'K', 40),
        (';', ':', 41),
        ('\\', '|', 42),
        (',', '<', 43),
        ('/', '?', 44),
        ('n', 'N', 45),
        ('m', 'M', 46),
        ('.', '>', 47),
        ('`', '~', 50),
    ];

    impl Key {
        pub(super) fn of(keystroke: &Keystroke) -> Option<Key> {
            let held = &keystroke.modifiers;
            let mut flags = 0;
            for (held, flag) in [
                (held.shift, SHIFT),
                (held.control, CONTROL),
                (held.alt, OPTION),
                (held.platform, COMMAND),
            ] {
                flags |= if held { flag } else { 0 };
            }
            let named = match keystroke.key.as_str() {
                "enter" => Some((36, "\r")),
                "tab" => Some((48, "\t")),
                "space" | " " => Some((49, " ")),
                "backspace" => Some((51, "\u{7f}")),
                "escape" => Some((53, "\u{1b}")),
                _ => None,
            };
            if let Some((code, types)) = named {
                return Some(Key {
                    code,
                    plain: types.to_owned(),
                    types: types.to_owned(),
                    flags,
                });
            }
            let mut letters = keystroke.key.chars();
            let (Some(letter), None) = (letters.next(), letters.next()) else {
                return None;
            };
            let (plain, shifted, code) = (KEYS.into_iter())
                .find(|(plain, shifted, _)| [*plain, *shifted].contains(&letter))?;
            if letter == shifted {
                flags |= SHIFT;
            }
            let types = if flags & SHIFT == 0 { plain } else { shifted };
            Some(Key {
                code,
                // As AppKit has it: without the modifiers but Shift.
                plain: types.to_string(),
                types: types.to_string(),
                flags,
            })
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn send(view: std::ptr::NonNull<std::ffi::c_void>, key: &Key) {
        use objc2::runtime::{AnyObject, Bool};
        use objc2::{class, msg_send};
        use objc2_foundation::{NSPoint, NSString};

        /// `NSEventTypeKeyDown`.
        const KEY_DOWN: usize = 10;
        let (types, plain) = (
            NSString::from_str(&key.types),
            NSString::from_str(&key.plain),
        );
        let view = view.as_ptr().cast::<AnyObject>();
        // SAFETY: on the main thread, where the driver's movements run and GPUI's windows live; the view is of a window that was
        // open as this was asked, and nothing let it go since.
        unsafe {
            let window: *mut AnyObject = msg_send![view, window];
            if window.is_null() {
                return;
            }
            let number: isize = msg_send![window, windowNumber];
            let process: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
            let now: f64 = msg_send![process, systemUptime];
            let event: *mut AnyObject = msg_send![
                class!(NSEvent),
                keyEventWithType: KEY_DOWN,
                location: NSPoint::new(0., 0.),
                modifierFlags: key.flags,
                timestamp: now,
                windowNumber: number,
                context: std::ptr::null_mut::<AnyObject>(),
                characters: &*types,
                charactersIgnoringModifiers: &*plain,
                isARepeat: Bool::NO,
                keyCode: key.code
            ];
            if event.is_null() {
                return;
            }
            // A shortcut is offered as one first, as AppKit does.
            if key.flags & (COMMAND | CONTROL) != 0 {
                let taken: Bool = msg_send![view, performKeyEquivalent: event];
                if taken.as_bool() {
                    return;
                }
            }
            let _: () = msg_send![view, keyDown: event];
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn says_a_key_as_a_mac_does() {
            let of = |said: &'static str| Keystroke::parse(said).ok().and_then(|one| Key::of(&one));
            let key = |code, types: &str, flags| {
                Some(Key {
                    code,
                    plain: types.to_owned(),
                    types: types.to_owned(),
                    flags,
                })
            };
            assert_eq!(of("t"), key(17, "t", 0));
            assert_eq!(of("cmd-k"), key(40, "k", COMMAND));
            assert_eq!(of("enter"), key(36, "\r", 0));
            assert_eq!(of("backspace"), key(51, "\u{7f}", 0));
            assert_eq!(of("f5"), None);
            let typed = Keystroke {
                key: "R".to_owned(),
                key_char: Some("R".to_owned()),
                ..Keystroke::default()
            };
            assert_eq!(Key::of(&typed), key(15, "R", SHIFT));
        }
    }
}
