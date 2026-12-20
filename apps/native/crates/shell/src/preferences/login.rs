//! Althar opening at login, in the background (apps/desktop/src/main/preferences/loginItem.ts): the person's switch,
//! `openAtLogin`, told to the system as they turn it on or off, so automations run after a restart with nobody opening
//! Althar. Opened so, it starts with no window. A Mac says it opened Althar at login itself; Windows starts it with an
//! argument of Althar's own, which says so. Linux has no such switch, so nothing is offered there.
//!
//! Only a packaged app tells the system, as only Electron's packaged app does: a build from source would open itself
//! at every login.

/// What Althar is started with at login on Windows, where the system can't say it opened it so.
pub const HIDDEN: &str = "--hidden";

/// The system can open Althar at login: a Mac, and Windows.
pub fn opens_at_login() -> bool {
    cfg!(any(target_os = "macos", windows))
}

/// Whether this launch is the system opening Althar at login: by the argument on Windows; never on Linux. A Mac says it
/// in the event that opened the app, which isn't read yet (below), so there it is never so.
pub fn opened_at_login(argv: &[String]) -> bool {
    cfg!(windows) && argv.iter().any(|arg| arg == HIDDEN)
}

/// Tells the system the person's switch, from a packaged app.
pub fn start_at_login(on: bool, packaged: bool) -> std::io::Result<()> {
    if !packaged || !opens_at_login() {
        return Ok(());
    }
    platform::start_at_login(on)
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    pub fn start_at_login(_on: bool) -> std::io::Result<()> {
        Ok(())
    }
}

/// Windows: the value Electron's `setLoginItemSettings` writes under the person's Run key, by the name Electron gives
/// it (its default AppUserModelID, `electron.app.Althar`, as Althar sets none), so a person moving from the Electron app
/// keeps theirs, now opening this one. Unverified: there is no Windows runner yet. Electron also marks the value
/// enabled under `Explorer\StartupApproved\Run`; that isn't written here.
#[cfg(windows)]
mod platform {
    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const NAME: &str = "electron.app.Althar";

    pub fn start_at_login(on: bool) -> std::io::Result<()> {
        let key = windows_registry::CURRENT_USER
            .create(RUN)
            .map_err(std::io::Error::other)?;
        if !on {
            let _ = key.remove_value(NAME);
            return Ok(());
        }
        let program = std::env::current_exe()?;
        key.set_string(
            NAME,
            &format!("\"{}\" {}", program.display(), super::HIDDEN),
        )
        .map_err(std::io::Error::other)
    }
}

/// macOS: Electron registers the app with `SMAppService.mainAppService` (macOS 13 and later). No crate in the lock binds
/// ServiceManagement, so this refuses, and the switch does nothing on a Mac yet. Unverified: there is no Mac runner.
#[cfg(target_os = "macos")]
mod platform {
    pub fn start_at_login(_on: bool) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "opening at login needs SMAppService, which the native app doesn't bind yet",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_offered_on_a_mac_and_windows_never_on_linux_and_never_from_a_build_from_source() {
        assert_eq!(opens_at_login(), cfg!(any(target_os = "macos", windows)));
        assert!(start_at_login(true, false).is_ok());
        assert_eq!(
            opened_at_login(&["althar".into(), HIDDEN.into()]),
            cfg!(windows)
        );
        assert!(!opened_at_login(&["althar".into()]));
    }
}
