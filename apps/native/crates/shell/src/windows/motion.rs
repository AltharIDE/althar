//! Whether the person asked their system for less motion, now and as they change it: what a page's
//! `prefers-reduced-motion` says, read where Chromium reads it. A Mac's Reduce motion (`NSWorkspace`), Windows' Animation
//! effects (`SPI_GETCLIENTAREAANIMATION`), and on Linux the desktop's animations as its Settings portal has them.

/// Tells `changed` once the person's system asks for less motion, and each time it changes its mind: nothing is said while
/// it asks for none, which is how an app starts.
pub fn follow_less_motion(changed: impl Fn(bool) + Send + 'static) {
    let mut last = false;
    let say = move |less: bool| {
        if std::mem::replace(&mut last, less) != less {
            changed(less);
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

    use zbus::Variant as Value;

    use crate::windows::portal::{NAMESPACE, Setting, follow_settings};

    /// The desktops' own setting for it, the newest first: the portal's for all, GNOME's (GTK's, which the desktops that
    /// follow GNOME keep), and KDE's, whose animations take no time.
    const SETTINGS: [Setting; 3] = [
        (NAMESPACE, "reduced-motion"),
        ("org.gnome.desktop.interface", "enable-animations"),
        ("org.kde.kdeglobals.KDE", "AnimationDurationFactor"),
    ];

    /// Whether `value` of `setting` asks for less motion.
    pub(super) fn asks(setting: Setting, value: &Value<'_>) -> bool {
        match (setting.1, value) {
            (_, Value::Variant(inner)) => asks(setting, inner),
            ("reduced-motion", Value::U32(asked)) => *asked == 1,
            ("enable-animations", Value::Bool(on)) => !on,
            ("AnimationDurationFactor", Value::Str(factor)) => {
                (factor.trim().parse::<f64>()).is_ok_and(|factor| factor <= 0.)
            }
            ("AnimationDurationFactor", Value::F64(factor)) => *factor <= 0.,
            _ => false,
        }
    }

    pub fn follow(say: impl FnMut(bool) + Send + 'static) {
        let heard = RefCell::new(([false; SETTINGS.len()], say));
        follow_settings("althar-less-motion", &SETTINGS, move |setting, value| {
            let (asked, say) = &mut *heard.borrow_mut();
            if let Some(at) = SETTINGS.iter().position(|one| *one == setting) {
                asked[at] = value.is_some_and(|value| asks(setting, value));
            }
            // Any that asks for it is the person's word: a desktop keeps one of them.
            say(asked.contains(&true));
        });
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{
        NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
    };
    use objc2_foundation::NSNotification;

    fn asked() -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    pub fn follow(mut say: impl FnMut(bool) + Send + 'static) {
        say(asked());
        let say = RefCell::new(say);
        let heard = RcBlock::new(move |_: NonNull<NSNotification>| say.borrow_mut()(asked()));
        let centre = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: the name is AppKit's own, and the block takes the notification it is given. With no queue, it runs on
        // the thread the notification is posted on, the app's own.
        let observer = unsafe {
            centre.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
                None,
                &heard,
            )
        };
        // Heard for as long as the app runs.
        std::mem::forget(observer);
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::System::Registry::{
        REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };

    /// Where Windows keeps it, among the bits of `UserPreferencesMask`.
    const DESKTOP: &str = r"Control Panel\Desktop";

    fn asked() -> bool {
        let mut animates: i32 = 1;
        // SAFETY: this one writes a BOOL where it is told to.
        let read = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                std::ptr::from_mut(&mut animates).cast(),
                0,
            )
        };
        read != 0 && animates == 0
    }

    pub fn follow(mut say: impl FnMut(bool) + Send + 'static) {
        say(asked());
        let _ = std::thread::Builder::new()
            .name("althar-less-motion".into())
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
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use zbus::Variant as Value;

    use super::linux::asks;

    #[test]
    fn each_desktops_own_setting_asks_for_less_motion_in_its_own_way() {
        let gnome = ("org.gnome.desktop.interface", "enable-animations");
        assert!(asks(gnome, &Value::Bool(false)));
        assert!(asks(gnome, &Value::Variant(Box::new(Value::Bool(false)))));
        assert!(!asks(gnome, &Value::Bool(true)));
        let kde = ("org.kde.kdeglobals.KDE", "AnimationDurationFactor");
        assert!(asks(kde, &Value::from("0")));
        assert!(!asks(kde, &Value::from("0.5")));
        assert!(!asks(kde, &Value::from("")));
        let every = ("org.freedesktop.appearance", "reduced-motion");
        assert!(asks(every, &Value::U32(1)));
        assert!(!asks(every, &Value::U32(0)));
    }
}
