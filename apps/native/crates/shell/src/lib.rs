//! The shell of Althar's native app: what Electron's main process does outside the window (docs/plans/native.md,
//! "Processes"), with no window of its own: the runtime's host ([`runtime`]), Althar's runtime started on the Node the
//! app ships, spoken to over a pipe, and each window's connection to its API; and the system's services the app and its
//! screens call directly: the app's preferences, attention outside the window, the keyring, the runtime's process as
//! main watches it, quitting, updates, diagnostics and Report a problem; and [`services`], which starts them around the
//! runtime as main does.

/// Althar's version, as updates compare it and logs, reports and the runtime name it: the one a package is built as
/// (`ALTHAR_APP_VERSION`, set by apps/native/scripts/package from apps/desktop's package.json), else this crate's,
/// which is no release's.
pub const VERSION: &str = match option_env!("ALTHAR_APP_VERSION") {
    Some(version) if !version.is_empty() => version,
    _ => env!("CARGO_PKG_VERSION"),
};

/// The app's id to macOS and Windows, as Electron's package names it (`appId`): a Mac's bundle, and the Start menu entry
/// Windows names Althar's notifications and its place in the taskbar by.
pub const APP_ID: &str = "dev.althar.app";

/// What a Linux desktop knows Althar's windows, notifications and count by: its entry's name, which in a Flatpak is the
/// app's id, as Flatpak has every app's.
pub fn desktop_id() -> &'static str {
    if std::env::var_os("FLATPAK_ID").is_some() {
        APP_ID
    } else {
        "althar"
    }
}

/// This process's environment. A variable that isn't Unicode is left out, where `std::env::vars` would end Althar.
pub fn environment() -> std::collections::HashMap<String, String> {
    (std::env::vars_os())
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

/// What Althar was started with, its program first. What isn't Unicode in one, as an old file's name, loses that letter,
/// where `std::env::args` would end Althar.
pub fn arguments() -> Vec<String> {
    let mut given: Vec<String> = std::env::args_os()
        .map(|one| one.to_string_lossy().into_owned())
        .collect();
    if given.is_empty() {
        given.push(String::new());
    }
    given
}

pub mod activation;
pub mod attention;
#[cfg(feature = "test-hooks")]
pub mod caught;
pub mod computer;
pub mod diagnostics;
pub mod dictation;
pub mod edge;
pub mod links;
pub mod net;
mod net_sign_in;
mod net_tls;
pub mod places;
pub mod preferences;
pub mod quit;
pub mod report;
pub mod resources;
pub mod runtime;
pub mod runtime_process;
pub mod services;
pub mod spelling;
pub mod system;
pub mod updates;
pub mod windows;
#[cfg(target_os = "macos")]
pub mod words;
pub mod workspaces;

#[cfg(test)]
mod tests {
    /// Runs itself again, in a process with what isn't Unicode in its environment.
    #[cfg(unix)]
    #[test]
    fn what_isnt_unicode_in_the_environment_ends_nothing() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;
        let bad = OsStr::from_bytes(b"caf\xe9");
        if std::env::var_os("ALTHAR_TEST_BAD").is_some_and(|one| one == bad) {
            assert!(!crate::environment().contains_key("ALTHAR_TEST_BAD"));
            assert!(crate::environment().contains_key("ALTHAR_TEST_GOOD"));
            return;
        }
        let named = "tests::what_isnt_unicode_in_the_environment_ends_nothing";
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args([named, "--exact"])
            .env("ALTHAR_TEST_BAD", bad)
            .env("ALTHAR_TEST_GOOD", "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success() && said.contains("1 passed"), "{said}");
    }
}
