//! `foundations/keys.ts`: the keys of the system Althar runs on, so a shortcut is drawn and heard the way that system
//! has it: ⌘, ⌥ and ⇧ on a Mac; Ctrl, Alt and Shift elsewhere, joined with a plus. The system is
//! [`device::platform`](super::device::platform)'s.

use gpui_kit::Modifiers;

use super::device::{Platform, platform};

/// The keys as a system prints them. Each is a key's name as its keyboard prints it, as Ctrl and Shift are, so none
/// is a word to translate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    /// The primary modifier: ⌘ on a Mac, Ctrl elsewhere.
    pub r#mod: &'static str,
    pub alt: &'static str,
    pub shift: &'static str,
    /// The enter key, as the composer draws it: ↵ on a Mac.
    pub enter: &'static str,
    /// The return key, as the start screen draws it: ⏎ on a Mac.
    pub r#return: &'static str,
}

impl Platform {
    /// Whether it is a Mac, whose keys are glyphs.
    pub fn is_mac(self) -> bool {
        self == Platform::Mac
    }

    /// Its keys.
    pub fn keys(self) -> Keys {
        if self.is_mac() {
            Keys {
                r#mod: "⌘",
                alt: "⌥",
                shift: "⇧",
                enter: "↵",
                r#return: "⏎",
            }
        } else {
            Keys {
                r#mod: "Ctrl",
                alt: "Alt",
                shift: "Shift",
                enter: "Enter",
                r#return: "Enter",
            }
        }
    }

    /// Keys pressed together, as it draws them: ⌘N, Ctrl+N; ⌘⇧5, Ctrl+Shift+5.
    pub fn chord(self, parts: &[&str]) -> String {
        parts.join(if self.is_mac() { "" } else { "+" })
    }

    /// The primary modifier plus a key: ⌘N, Ctrl+N.
    pub fn mod_key(self, key: &str) -> String {
        self.chord(&[self.keys().r#mod, key])
    }

    /// Whether the primary modifier is down, and not the other: ⌘ on a Mac, Ctrl elsewhere (Super, the Windows key, is
    /// no modifier of ours).
    pub fn primary_down(self, modifiers: &Modifiers) -> bool {
        if self.is_mac() {
            modifiers.platform && !modifiers.control
        } else {
            modifiers.control && !modifiers.platform
        }
    }

    /// Whether a shortcut's modifier is down: ⌘ or Ctrl on a Mac, as it has always been, Ctrl elsewhere.
    pub fn command_down(self, modifiers: &Modifiers) -> bool {
        if self.is_mac() {
            modifiers.platform || modifiers.control
        } else {
            modifiers.control
        }
    }
}

/// Whether Althar runs on a Mac.
pub fn is_mac() -> bool {
    platform().is_mac()
}

/// The keys of the system Althar runs on.
pub fn keys() -> Keys {
    platform().keys()
}

/// Keys pressed together, as the system draws them: ⌘N, Ctrl+N; ⌘⇧5, Ctrl+Shift+5.
pub fn chord(parts: &[&str]) -> String {
    platform().chord(parts)
}

/// The primary modifier plus a key: ⌘N, Ctrl+N.
pub fn mod_key(key: &str) -> String {
    platform().mod_key(key)
}

/// Whether the primary modifier is down, and not the other.
pub fn primary_down(modifiers: &Modifiers) -> bool {
    platform().primary_down(modifiers)
}

/// Whether a shortcut's modifier is down.
pub fn command_down(modifiers: &Modifiers) -> bool {
    platform().command_down(modifiers)
}

#[cfg(test)]
mod tests {
    use gpui_kit::Modifiers;

    use crate::foundations::device::Platform;

    fn down(meta: bool, ctrl: bool) -> Modifiers {
        Modifiers {
            platform: meta,
            control: ctrl,
            ..Modifiers::default()
        }
    }

    #[test]
    fn are_a_mac_s_glyphs_on_macos() {
        let on = Platform::Mac;
        let keys = on.keys();
        assert_eq!(on.mod_key("N"), "⌘N");
        assert_eq!(on.mod_key(keys.enter), "⌘↵");
        assert_eq!(on.mod_key(keys.r#return), "⌘⏎");
        assert_eq!(on.chord(&[keys.r#mod, keys.shift, "5"]), "⌘⇧5");
        assert_eq!(on.chord(&[keys.alt, "Z"]), "⌥Z");
        assert!(on.primary_down(&down(true, false)));
        assert!(!on.primary_down(&down(false, true)));
        assert!(on.command_down(&down(false, true)));
        assert!(on.command_down(&down(true, false)));
        assert!(!on.command_down(&down(false, false)));
    }

    #[test]
    fn are_ctrl_alt_and_shift_joined_with_a_plus_on_linux_and_windows() {
        for on in [Platform::Linux, Platform::Windows] {
            let keys = on.keys();
            assert_eq!(on.mod_key("N"), "Ctrl+N");
            assert_eq!(on.mod_key(keys.enter), "Ctrl+Enter");
            assert_eq!(on.mod_key(keys.r#return), "Ctrl+Enter");
            assert_eq!(on.chord(&[keys.r#mod, keys.shift, "5"]), "Ctrl+Shift+5");
            assert_eq!(on.chord(&[keys.alt, "Z"]), "Alt+Z");
            assert!(on.primary_down(&down(false, true)));
            assert!(!on.primary_down(&down(true, false)));
        }
    }

    #[test]
    fn count_ctrl_alone_as_the_command_key_on_linux_and_windows() {
        for on in [Platform::Linux, Platform::Windows] {
            assert!(on.command_down(&down(false, true)));
            assert!(!on.command_down(&down(true, false)));
            assert!(!on.command_down(&down(false, false)));
            assert!(!on.primary_down(&down(true, true)));
        }
    }
}
