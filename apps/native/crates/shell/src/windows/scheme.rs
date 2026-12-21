//! The desktop's colour scheme, as the XDG Settings portal says it (apps/desktop/src/main/windows/colorScheme.ts):
//! `org.freedesktop.appearance` `color-scheme`, 0 no preference, 1 dark, 2 light. It decides whether the tray's panel is
//! dark ([`dark_panel`]) and what the window's theme follows ([`theme_source_for`]), and the last scheme the desktop said
//! is kept in the profile ([`kept_scheme_in`]) so the next start opens in it at once, with no wait on a slow portal.
//!
//! Only what is pure is here: reading what `gdbus` prints, telling the portal's change of a setting from other lines, how
//! long to wait before the monitor starts again, the kept file, and `reg query`'s answer on Windows. The TypeScript's
//! watchers (`watchPortalSetting`, `watchColorScheme`, `desktopScheme`, `followDesktopScheme`, `firstScheme`,
//! `openingScheme`, `readSystemUsesLightTheme`) spawn `gdbus` and `reg`; the native app reads the portal over D-Bus itself,
//! so they have no port.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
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

/// Settings › Appearance: light or dark, or as the system is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    /// Always light.
    Light,
    /// Always dark.
    Dark,
    /// As the system is.
    System,
}

/// The systems Althar runs on, as `process.platform` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// A Mac.
    Darwin,
    /// Windows.
    Win32,
    /// A Linux desktop.
    Linux,
}

/// The scheme in what gdbus prints for a read, `(<<uint32 1>>,)`, or for the change signal; nothing where it names no scheme.
pub fn parse_scheme(text: &str) -> Option<Scheme> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| Regex::new(r"uint32 ([012])\b").expect("a valid pattern"));
    let digit = pattern.captures(text)?.get(1)?.as_str();
    Scheme::from_number(digit.parse().ok()?)
}

/// Whether a line of `gdbus monitor` is the portal's change of one setting: its namespace and key, exactly.
pub fn is_setting_change(line: &str, namespace: &str, key: &str) -> bool {
    line.contains("SettingChanged") && line.contains(&format!("'{namespace}', '{key}'"))
}

/// Whether a line of `gdbus monitor` is the portal's change of the colour scheme: this setting's namespace and key, exactly.
pub fn is_scheme_change(line: &str) -> bool {
    is_setting_change(line, "org.freedesktop.appearance", "color-scheme")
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

/// What Electron's nativeTheme should follow for Settings › Appearance. Light and dark are themselves. As the system is,
/// a Mac's and Windows' own setting is what nativeTheme already follows; Linux's isn't, where Electron has no word from
/// the desktop, so the Settings portal's says it: dark or light where it names one, Chromium's own guess where it doesn't.
pub fn theme_source_for(
    appearance: Appearance,
    platform: Platform,
    scheme: Option<Scheme>,
) -> Appearance {
    if appearance != Appearance::System || platform != Platform::Linux {
        return appearance;
    }
    match scheme {
        Some(Scheme::Dark) => Appearance::Dark,
        Some(Scheme::Light) => Appearance::Light,
        _ => Appearance::System,
    }
}

/// Whether the system (taskbar) theme is light, from `reg query … /v SystemUsesLightTheme`; nothing where the value is not there.
pub fn parse_system_uses_light_theme(text: &str) -> Option<bool> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(r"(?i)SystemUsesLightTheme\s+REG_DWORD\s+0x([0-9a-f]+)")
            .expect("a valid pattern")
    });
    let digits = pattern.captures(text)?.get(1)?.as_str();
    Some(digits.bytes().any(|digit| digit != b'0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_portal_value_as_gdbus_prints_it_for_a_read_and_for_the_change_signal() {
        assert_eq!(parse_scheme("(<<uint32 1>>,)\n"), Some(Scheme::Dark));
        assert_eq!(parse_scheme("(<uint32 2>,)"), Some(Scheme::Light));
        let signal = "SettingChanged ('org.freedesktop.appearance', 'color-scheme', <uint32 0>)";
        let line =
            format!("/org/freedesktop/portal/desktop: org.freedesktop.portal.Settings.{signal}");
        assert_eq!(parse_scheme(&line), Some(Scheme::NoPreference));
        assert_eq!(parse_scheme("Error: no such interface"), None);
    }

    #[test]
    fn has_a_light_mark_on_a_dark_panel_unless_the_desktop_says_light() {
        assert!(dark_panel(Some(Scheme::Dark)));
        assert!(!dark_panel(Some(Scheme::Light)));
        assert!(dark_panel(Some(Scheme::NoPreference)));
        assert!(dark_panel(None));
    }

    #[test]
    fn takes_only_the_colour_scheme_change_of_the_appearance_namespace() {
        let line = |namespace: &str, key: &str| {
            format!(
                "/org/freedesktop/portal/desktop: org.freedesktop.portal.Settings.SettingChanged ('{namespace}', '{key}', <uint32 1>)"
            )
        };
        assert!(is_scheme_change(&line(
            "org.freedesktop.appearance",
            "color-scheme"
        )));
        assert!(!is_scheme_change(&line(
            "org.freedesktop.appearance",
            "accent-color"
        )));
        assert!(!is_scheme_change(&line(
            "org.gnome.desktop.interface",
            "color-scheme"
        )));
        assert!(!is_scheme_change(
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
    fn reads_the_taskbar_theme_from_the_registry_not_the_apps_one() {
        let query = |name: &str, value: &str| {
            format!(
                "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n    {name}    REG_DWORD    {value}\r\n"
            )
        };
        assert_eq!(
            parse_system_uses_light_theme(&query("SystemUsesLightTheme", "0x0")),
            Some(false)
        );
        assert_eq!(
            parse_system_uses_light_theme(&query("SystemUsesLightTheme", "0x1")),
            Some(true)
        );
        assert_eq!(
            parse_system_uses_light_theme(&query("AppsUseLightTheme", "0x1")),
            None
        );
        assert_eq!(
            parse_system_uses_light_theme(
                "ERROR: The system was unable to find the specified registry key or value."
            ),
            None
        );
    }

    #[test]
    fn is_light_or_dark_as_chosen_on_every_system() {
        for platform in [Platform::Darwin, Platform::Win32, Platform::Linux] {
            assert_eq!(
                theme_source_for(Appearance::Light, platform, Some(Scheme::Dark)),
                Appearance::Light
            );
            assert_eq!(
                theme_source_for(Appearance::Dark, platform, Some(Scheme::Light)),
                Appearance::Dark
            );
        }
    }

    #[test]
    fn is_the_systems_own_on_a_mac_and_on_windows_which_native_theme_follows_by_itself() {
        assert_eq!(
            theme_source_for(Appearance::System, Platform::Darwin, None),
            Appearance::System
        );
        assert_eq!(
            theme_source_for(Appearance::System, Platform::Win32, Some(Scheme::Dark)),
            Appearance::System
        );
    }

    #[test]
    fn is_the_linux_desktops_from_its_settings_portal_where_electron_has_no_word_of_it() {
        let source = |scheme| theme_source_for(Appearance::System, Platform::Linux, scheme);
        assert_eq!(source(Some(Scheme::Dark)), Appearance::Dark);
        assert_eq!(source(Some(Scheme::Light)), Appearance::Light);
        // no preference, or no portal: Chromium's own guess
        assert_eq!(source(Some(Scheme::NoPreference)), Appearance::System);
        assert_eq!(source(None), Appearance::System);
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
