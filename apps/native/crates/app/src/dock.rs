//! A Mac's Dock, as Electron's main dresses it: the icon the person gave Althar shown on it while Althar runs
//! (apps/desktop/src/main/system/system.ts, `app.dock.setIcon`), a season's giving way to Cobalt the moment its season
//! ends; and how many things wait, as its badge while the count is on (main/attention/attention.ts,
//! `app.setBadgeCount`). Off a Mac there is no Dock: Linux's launcher count is the shell's (attention's bus), and
//! Windows shows none, as Electron's `setBadgeCount` does nothing there.

use althar_shell::system::icons::{DEFAULT_APP_ICON, end_of, is_offered};
use jiff::Timestamp;

/// An icon's picture, as resources/icons has it: only a Mac's build carries them, the only one with a Dock.
#[cfg(any(target_os = "macos", test))]
pub fn picture(icon: &str) -> Option<&'static [u8]> {
    macro_rules! icons {
        ($($name:literal),* $(,)?) => {
            match icon {
                $($name => Some(include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../../desktop/resources/icons/",
                    $name,
                    ".png"
                )).as_slice()),)*
                _ => None,
            }
        };
    }
    icons!(
        "cobalt",
        "cobalt-dark",
        "cranberry",
        "fireside",
        "first-snow",
        "ink",
        "jumper",
        "paper",
        "silent-night",
        "solid",
        "solid-dark",
        "spruce",
    )
}

/// None where there is no Dock.
#[cfg(not(any(target_os = "macos", test)))]
pub fn picture(_icon: &str) -> Option<&'static [u8]> {
    None
}

/// What the Dock shows once `icon`'s season is over: Cobalt, or the same where it has no season or it isn't over.
pub fn after_season(icon: &str, now: Timestamp) -> &str {
    if is_offered(icon, now) {
        icon
    } else {
        DEFAULT_APP_ICON
    }
}

/// How long until `icon`'s season ends, none where it has none.
pub fn until_it_ends(icon: &str, now: Timestamp) -> Option<std::time::Duration> {
    let ends = end_of(icon)?;
    let left = ends.duration_since(now);
    Some(std::time::Duration::from_secs_f64(
        left.as_secs_f64().max(0.0),
    ))
}

thread_local! {
    /// The wait for the season's end of the icon last put on the Dock: another put there ends it.
    static SEASON: std::cell::Cell<Option<gpui_kit::Task<()>>> = const { std::cell::Cell::new(None) };
}

/// Puts `icon` on the Dock, and Cobalt over it the moment its season ends, unless another was put there before.
pub fn wear(icon: &str, cx: &gpui_kit::App) {
    wear_by(icon, Timestamp::now, show_icon, cx);
}

fn wear_by(
    icon: &str,
    now: impl Fn() -> Timestamp + 'static,
    show: impl Fn(&str) -> bool + 'static,
    cx: &gpui_kit::App,
) {
    show(icon);
    let ends = until_it_ends(icon, now()).map(|wait| {
        let icon = icon.to_owned();
        cx.spawn(async move |cx: &mut gpui_kit::AsyncApp| {
            cx.background_executor().timer(wait).await;
            show(after_season(&icon, now()));
        })
    });
    SEASON.set(ends);
}

/// Shows `icon` on the Dock, or Cobalt where it has no picture; whether one went on.
#[cfg(target_os = "macos")]
pub fn show_icon(icon: &str) -> bool {
    use objc2::AllocAnyThread as _;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let Some(bytes) = picture(icon).or_else(|| picture(DEFAULT_APP_ICON)) else {
        return false;
    };
    let data = NSData::with_bytes(bytes);
    // A picture that can't be read would blank the Dock: the app's own icon stays.
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return false;
    };
    // SAFETY: on the main thread, with an image AppKit made.
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(Some(&image)) };
    #[cfg(feature = "test-hooks")]
    crate::hooks::put_on_dock(bytes);
    true
}

#[cfg(not(target_os = "macos"))]
pub fn show_icon(_icon: &str) -> bool {
    false
}

/// Shows `count` on the Dock's badge, none at 0.
#[cfg(target_os = "macos")]
pub fn badge(count: u64) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
    NSApplication::sharedApplication(main)
        .dockTile()
        .setBadgeLabel(label.as_deref());
}

#[cfg(not(target_os = "macos"))]
pub fn badge(_count: u64) {}

/// Shows a Mac's own About panel, with what the bundle says of itself, as Electron's About does: the app's name, icon,
/// version and copyright.
#[cfg(target_os = "macos")]
pub fn about() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    if let Some(main) = MainThreadMarker::new() {
        NSApplication::sharedApplication(main).orderFrontStandardAboutPanel(None);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn about() {}

#[cfg(test)]
mod tests {
    use super::*;
    use althar_shell::system::icons::{APP_ICONS, christmas_ends};

    #[test]
    fn carries_a_picture_for_every_icon_the_person_can_choose() {
        for icon in APP_ICONS {
            assert!(
                picture(icon).is_some_and(|bytes| bytes.starts_with(b"\x89PNG")),
                "{icon}"
            );
        }
        assert_eq!(picture("nothing"), None);
    }

    #[test]
    fn gives_way_to_cobalt_the_moment_a_seasons_icon_is_over() {
        let ends = christmas_ends();
        let before = ends - jiff::SignedDuration::from_hours(1);
        let after = ends + jiff::SignedDuration::from_hours(1);
        assert_eq!(after_season("spruce", before), "spruce");
        assert_eq!(after_season("spruce", after), DEFAULT_APP_ICON);
        assert_eq!(after_season("cobalt", after), "cobalt");
        assert_eq!(
            until_it_ends("spruce", before),
            Some(std::time::Duration::from_secs(3600))
        );
        assert_eq!(until_it_ends("cobalt", before), None);
    }

    #[cfg(feature = "test-hooks")]
    /// What `wear_by` put on, through a season's end, `then` done an hour before it.
    fn worn(cx: &mut gpui_kit::TestAppContext, first: &str, then: Option<&str>) -> Vec<String> {
        let shown = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let clock = std::rc::Rc::new(std::cell::Cell::new(
            christmas_ends() - jiff::SignedDuration::from_hours(2),
        ));
        let put = |icon: &str, cx: &mut gpui_kit::TestAppContext| {
            let (shown, clock) = (shown.clone(), clock.clone());
            cx.update(|cx| {
                wear_by(
                    icon,
                    move || clock.get(),
                    move |icon| {
                        shown.borrow_mut().push(icon.to_owned());
                        true
                    },
                    cx,
                );
            });
        };
        let hour = |cx: &mut gpui_kit::TestAppContext| {
            clock.set(clock.get() + jiff::SignedDuration::from_hours(1));
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(3600));
            cx.run_until_parked();
        };
        put(first, cx);
        hour(cx);
        if let Some(then) = then {
            put(then, cx);
        }
        hour(cx);
        hour(cx);
        shown.borrow().clone()
    }

    #[cfg(feature = "test-hooks")]
    #[gpui_kit::test]
    fn a_seasons_icon_gives_way_unless_another_was_chosen_and_one_chosen_later_does_too(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        assert_eq!(worn(cx, "spruce", None), ["spruce", "cobalt"]);
        assert_eq!(worn(cx, "spruce", Some("ink")), ["spruce", "ink"]);
        assert_eq!(worn(cx, "ink", Some("spruce")), ["ink", "spruce", "cobalt"]);
    }

    /// AppKit itself, on a Mac's runner.
    #[cfg(target_os = "macos")]
    #[test]
    fn appkit_reads_every_icon() {
        use objc2::AllocAnyThread as _;
        for icon in APP_ICONS {
            let data = objc2_foundation::NSData::with_bytes(picture(icon).unwrap());
            let image =
                objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &data);
            assert!(
                image.is_some_and(|image| image.size().width > 0.0),
                "{icon}"
            );
        }
    }
}
