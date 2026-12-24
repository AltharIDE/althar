//! The desktop's colour scheme, as the XDG Settings portal says it: `org.freedesktop.appearance` `color-scheme`, 0 no
//! preference, 1 dark, 2 light. It decides whether the tray's panel is dark ([`dark_panel`]), and the last scheme the
//! desktop said is kept in the profile ([`kept_scheme_in`]), so the next start opens in it at once, with no wait on a
//! slow portal. The portal itself is read in [`super::portal`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

/// The XDG Settings portal's `org.freedesktop.appearance` `color-scheme`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// No preference (0).
    NoPreference,
    /// Dark (1).
    Dark,
    /// Light (2).
    Light,
}

impl Scheme {
    /// The scheme the portal's number names; none for any other.
    pub fn from_number(number: u64) -> Option<Scheme> {
        match number {
            0 => Some(Scheme::NoPreference),
            1 => Some(Scheme::Dark),
            2 => Some(Scheme::Light),
            _ => None,
        }
    }

    /// The portal's number for this scheme.
    pub fn number(self) -> u8 {
        match self {
            Scheme::NoPreference => 0,
            Scheme::Dark => 1,
            Scheme::Light => 2,
        }
    }
}

/// Whether a line of `gdbus monitor` is the portal's change of one setting: its namespace and key, exactly.
pub fn is_setting_change(line: &str, namespace: &str, key: &str) -> bool {
    line.contains("SettingChanged") && line.contains(&format!("'{namespace}', '{key}'"))
}

/// How long to wait before starting the monitor again after it ended `failures` times in a row: a second, doubling, at most a minute.
pub fn restart_after(failures: u32) -> Duration {
    // 2^6 seconds is past the minute already; the cap keeps the shift from overflowing.
    Duration::from_millis((1000u64 << failures.min(6)).min(60_000))
}

/// Whether the panel is dark. Chromium cannot say on Linux, and most panels are dark: light only where the desktop says light.
pub fn dark_panel(scheme: Option<Scheme>) -> bool {
    scheme != Some(Scheme::Light)
}

/// How long the first window waits for the desktop's first word on its scheme: the portal answers in a blink, or not at all.
pub const FIRST_SCHEME_WAIT: Duration = Duration::from_millis(1500);

/// The file the scheme is kept in, in the profile.
pub const SCHEME_CACHE: &str = "window-scheme.json";

/// The desktop's scheme as last heard, kept for the next start: read, and kept again as it changes.
#[derive(Clone, Debug)]
pub struct KeptScheme {
    profile: PathBuf,
}

/// The scheme kept in `profile`'s file; nothing where none was kept, or what was isn't one.
pub fn kept_scheme_in(profile: impl Into<PathBuf>) -> KeptScheme {
    KeptScheme {
        profile: profile.into(),
    }
}

impl KeptScheme {
    /// The scheme kept, or nothing where there is no file, it isn't JSON, or its `scheme` isn't 0, 1 or 2.
    pub fn read(&self) -> Option<Scheme> {
        let text = fs::read_to_string(self.profile.join(SCHEME_CACHE)).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        let number = value.as_object()?.get("scheme")?.as_f64()?;
        if number.fract() != 0.0 || number < 0.0 {
            return None;
        }
        Scheme::from_number(number as u64)
    }

    /// Keeps `scheme`, through a temporary file renamed over the kept one so a reader never sees half of it.
    pub fn write(&self, scheme: Scheme) -> io::Result<()> {
        fs::create_dir_all(&self.profile)?;
        let temporary = self
            .profile
            .join(format!("{SCHEME_CACHE}.{}.tmp", std::process::id()));
        fs::write(&temporary, json!({ "scheme": scheme.number() }).to_string())?;
        fs::rename(&temporary, self.profile.join(SCHEME_CACHE))
    }

    /// The profile folder the file is kept in.
    pub fn profile(&self) -> &Path {
        &self.profile
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_a_light_mark_on_a_dark_panel_unless_the_desktop_says_light() {
        assert!(dark_panel(Some(Scheme::Dark)));
        assert!(!dark_panel(Some(Scheme::Light)));
        assert!(dark_panel(Some(Scheme::NoPreference)));
        assert!(dark_panel(None));
    }

    #[test]
    fn takes_only_the_colour_scheme_change_of_the_appearance_namespace() {
        let is_theirs =
            |line: &str| is_setting_change(line, "org.freedesktop.appearance", "color-scheme");
        let line = |namespace: &str, key: &str| {
            format!(
                "/org/freedesktop/portal/desktop: org.freedesktop.portal.Settings.SettingChanged ('{namespace}', '{key}', <uint32 1>)"
            )
        };
        assert!(is_theirs(&line(
            "org.freedesktop.appearance",
            "color-scheme"
        )));
        assert!(!is_theirs(&line(
            "org.freedesktop.appearance",
            "accent-color"
        )));
        assert!(!is_theirs(&line(
            "org.gnome.desktop.interface",
            "color-scheme"
        )));
        assert!(!is_theirs(
            "Monitoring signals on object /org/freedesktop/portal/desktop"
        ));
    }

    #[test]
    fn waits_longer_each_time_the_monitor_ends_again_up_to_a_minute() {
        let waits: Vec<Duration> = (0..4).map(restart_after).collect();
        let millis = [1000, 2000, 4000, 8000].map(Duration::from_millis);
        assert_eq!(waits, millis);
        assert_eq!(restart_after(20), Duration::from_millis(60_000));
        assert_eq!(restart_after(u32::MAX), Duration::from_millis(60_000));
    }

    #[test]
    fn keeps_the_scheme_in_the_profile_and_reads_back_only_a_scheme() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("profile");
        let kept = kept_scheme_in(&profile);
        assert_eq!(kept.read(), None);
        kept.write(Scheme::Dark).unwrap();
        let text = fs::read_to_string(profile.join(SCHEME_CACHE)).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            json!({ "scheme": 1 })
        );
        assert_eq!(kept.read(), Some(Scheme::Dark));
        for text in ["{\"scheme\": 3}", "{\"scheme\": \"1\"}", "not json"] {
            fs::write(profile.join(SCHEME_CACHE), text).unwrap();
            assert_eq!(kept.read(), None);
        }
    }

    #[test]
    fn waits_a_second_and_a_half_for_the_first_word() {
        assert_eq!(FIRST_SCHEME_WAIT, Duration::from_millis(1500));
    }
}
