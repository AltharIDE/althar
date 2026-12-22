//! A Mac's Dock, as Electron's main dresses it: the icon the person gave Althar shown on it while Althar runs
//! (apps/desktop/src/main/system/system.ts, `app.dock.setIcon`), a season's giving way to Cobalt the moment its season
//! ends; and how many things wait, as its badge while the count is on (main/attention/attention.ts,
//! `app.setBadgeCount`). Off a Mac there is no Dock: Linux's launcher count is the shell's (attention's bus), and
//! Windows shows none, as Electron's `setBadgeCount` does nothing there.
//!
//! Unverified: no Mac runner. The AppKit calls are checked to build for `aarch64-apple-darwin`.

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
pub fn after_season(icon: &'static str, now: Timestamp) -> &'static str {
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
}
