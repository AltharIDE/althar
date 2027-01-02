//! How a field's caret blinks, as the person's system says, now and as they change it: read where Chromium reads it. On
//! Linux the desktop's own setting, as its Settings portal has it, on Windows the caret's blink time (`GetCaretBlinkTime`),
//! and on a Mac the periods of AppKit's own insertion point, which nobody but its defaults say.

use std::time::Duration;

/// What Chromium blinks at where the system says nothing: each phase, shown and hidden.
const PHASE: Duration = Duration::from_millis(500);

/// Tells `changed` how long each phase of the caret's blink lasts, now where it isn't the usual half a second, and each
/// time it changes; zero is a caret that never blinks.
pub fn follow_caret_blink(changed: impl Fn(Duration) + Send + 'static) {
    let mut last = PHASE;
    let say = move |phase: Duration| {
        if std::mem::replace(&mut last, phase) != phase {
            changed(phase);
        }
    };
    #[cfg(target_os = "linux")]
    linux::follow(say);
    #[cfg(target_os = "macos")]
    mac::follow(say);
    #[cfg(windows)]
    win::follow(say);
}

#[cfg(target_os = "linux")]
mod linux {
    use std::cell::RefCell;
    use std::time::Duration;

    use zbus::Variant as Value;

    use super::PHASE;
    use crate::windows::portal::{Setting, follow_settings};

    /// GNOME's (GTK's, which the desktops that follow GNOME keep): whether it blinks, and how long both phases take. And
    /// KDE's, both phases too, zero where it doesn't blink.
    const SETTINGS: [Setting; 3] = [
        ("org.gnome.desktop.interface", "cursor-blink"),
        ("org.gnome.desktop.interface", "cursor-blink-time"),
        ("org.kde.kdeglobals.KDE", "CursorBlinkRate"),
    ];

    /// The number in what the portal says, perhaps in a variant or two, or written as words, as KDE writes it.
    fn number(value: &Value<'_>) -> Option<u64> {
        match value {
            Value::Variant(inner) => number(inner),
            Value::Bool(on) => Some(u64::from(*on)),
            Value::I32(number) => u64::try_from(*number).ok(),
            Value::U32(number) => Some(u64::from(*number)),
            Value::Str(words) => words.trim().parse().ok(),
            _ => None,
        }
    }

    /// Each phase, from the three settings in their order; KDE's own before GNOME's, which a KDE desktop has too.
    fn phase([blinks, both, kde]: [Option<u64>; 3]) -> Duration {
        match (kde, blinks) {
            (Some(both), _) => Duration::from_millis(both / 2),
            (None, Some(0)) => Duration::ZERO,
            _ => both.map_or(PHASE, |both| Duration::from_millis(both / 2)),
        }
    }

    pub fn follow(say: impl FnMut(Duration) + Send + 'static) {
        // Said once each was read, or the first would be told of what the next makes something else.
        let heard = RefCell::new(([None; SETTINGS.len()], 0, say));
        follow_settings("althar-caret-blink", &SETTINGS, move |setting, value| {
            let (said, times, say) = &mut *heard.borrow_mut();
            if let Some(at) = SETTINGS.iter().position(|one| *one == setting) {
                said[at] = value.and_then(number);
                *times += 1;
            }
            if *times >= SETTINGS.len() {
                say(phase(*said));
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_desktops_setting_is_both_phases_and_whether_it_blinks() {
            let ms = Duration::from_millis;
            assert_eq!(phase([None, None, None]), PHASE);
            assert_eq!(phase([Some(1), Some(1200), None]), ms(600));
            assert_eq!(phase([Some(0), Some(1200), None]), Duration::ZERO);
            assert_eq!(phase([Some(1), Some(1200), Some(800)]), ms(400));
            assert_eq!(phase([Some(1), None, Some(0)]), Duration::ZERO);
            let wrapped = Value::Variant(Box::new(Value::I32(1200)));
            assert_eq!(number(&wrapped), Some(1200));
            assert_eq!(number(&Value::from("1000")), Some(1000));
            assert_eq!(number(&Value::from("")), None);
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::time::Duration;

    use objc2_foundation::{NSString, NSUserDefaults};

    use super::PHASE;

    fn asked() -> Duration {
        let defaults = NSUserDefaults::standardUserDefaults();
        let period = |of: &str| {
            let key = NSString::from_str(&format!("NSTextInsertionPointBlinkPeriod{of}"));
            defaults.doubleForKey(&key)
        };
        phase(period("On"), period("Off"))
    }

    /// Each phase is as long as the other here: their mean, in milliseconds. A caret set never to blink is given a period
    /// longer than anyone waits, which it is too.
    fn phase(on: f64, off: f64) -> Duration {
        let both = on.max(0.) + off.max(0.);
        if !both.is_finite() || both == 0. {
            return PHASE;
        }
        // Past an hour there is nothing to tell apart.
        Duration::from_secs_f64((both / 2_000.).min(3_600.))
    }

    /// Read once: a Mac tells no app that these changed.
    pub fn follow(mut say: impl FnMut(Duration) + Send + 'static) {
        say(asked());
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_insertion_points_own_periods_are_the_carets() {
            assert_eq!(phase(0., 0.), PHASE);
            assert_eq!(phase(300., 500.), Duration::from_millis(400));
            assert_eq!(phase(1e9, 0.), Duration::from_secs(3_600));
            // In this process's own defaults, which end with it.
            let defaults = NSUserDefaults::standardUserDefaults();
            let keys = ["On", "Off"].map(|of| {
                let key = NSString::from_str(&format!("NSTextInsertionPointBlinkPeriod{of}"));
                defaults.setDouble_forKey(700., &key);
                key
            });
            assert_eq!(asked(), Duration::from_millis(700));
            for key in keys {
                defaults.removeObjectForKey(&key);
            }
        }
    }
}

#[cfg(windows)]
mod win {
    use std::time::Duration;

    use windows_sys::Win32::System::Registry::{
        REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue,
    };
    use windows_sys::Win32::System::Threading::INFINITE;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime;

    use super::PHASE;

    /// Where Windows keeps it, as `CursorBlinkRate`.
    const DESKTOP: &str = r"Control Panel\Desktop";

    fn asked() -> Duration {
        // SAFETY: it takes nothing, and gives a number.
        match unsafe { GetCaretBlinkTime() } {
            // It couldn't be read.
            0 => PHASE,
            INFINITE => Duration::ZERO,
            phase => Duration::from_millis(u64::from(phase)),
        }
    }

    pub fn follow(mut say: impl FnMut(Duration) + Send + 'static) {
        say(asked());
        let _ = std::thread::Builder::new()
            .name("althar-caret-blink".into())
            .spawn(move || {
                let Ok(key) = windows_registry::CURRENT_USER.open(DESKTOP) else {
                    return;
                };
                // SAFETY: the key is open for as long as the thread runs; without an event, the call returns once one of
                // its values changed.
                while unsafe {
                    RegNotifyChangeKeyValue(
                        key.as_raw().cast(),
                        0,
                        REG_NOTIFY_CHANGE_LAST_SET,
                        std::ptr::null_mut(),
                        0,
                    )
                } == 0
                {
                    say(asked());
                }
            });
    }

    #[cfg(test)]
    mod tests {
        use windows_sys::Win32::UI::WindowsAndMessaging::SetCaretBlinkTime;

        use super::*;

        /// Set for this session alone, and put back.
        #[test]
        fn the_systems_blink_time_is_the_carets() {
            // SAFETY: both take and give numbers.
            let was = unsafe { GetCaretBlinkTime() };
            for (set, read) in [
                (700, Duration::from_millis(700)),
                (INFINITE, Duration::ZERO),
            ] {
                // SAFETY: as above.
                assert_ne!(unsafe { SetCaretBlinkTime(set) }, 0);
                assert_eq!(asked(), read);
            }
            // SAFETY: as above.
            unsafe { SetCaretBlinkTime(was) };
        }
    }
}
