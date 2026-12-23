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
/// in the event that opens the app, so there it is asked on the main thread as the app has finished launching, before
/// anything else is heard.
pub fn opened_at_login(argv: &[String]) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = argv;
        platform::opened_at_login()
    }
    #[cfg(not(target_os = "macos"))]
    {
        cfg!(windows) && argv.iter().any(|arg| arg == HIDDEN)
    }
}

/// Tells the system the person's switch, from a packaged app.
pub fn start_at_login(on: bool, packaged: bool) -> std::io::Result<()> {
    if !packaged || !opens_at_login() {
        return Ok(());
    }
    platform::start_at_login(on)
}

/// Whether the system has Althar to open at login, as it says now: what `scripts/moves/login.ts` reads back.
pub fn starts_at_login() -> bool {
    platform::starts_at_login()
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    pub fn start_at_login(_on: bool) -> std::io::Result<()> {
        Ok(())
    }

    pub fn starts_at_login() -> bool {
        false
    }
}

/// Windows: the value Electron's `setLoginItemSettings` writes under the person's Run key, by the name Electron gives
/// it (its default AppUserModelID, `electron.app.Althar`, as Althar sets none), so a person moving from the Electron app
/// keeps theirs, now opening this one; and marked enabled beside it, as Electron
/// marks it, since Windows opens none its Startup settings turned off, whatever the Run key says.
#[cfg(windows)]
mod platform {
    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const APPROVED: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
    const NAME: &str = "electron.app.Althar";
    /// What Windows' own settings write for one that is on; an odd first byte is one turned off.
    const ENABLED: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    pub fn start_at_login(on: bool) -> std::io::Result<()> {
        let open = |path: &str| {
            windows_registry::CURRENT_USER
                .create(path)
                .map_err(std::io::Error::other)
        };
        let (key, approved) = (open(RUN)?, open(APPROVED)?);
        if !on {
            let _ = key.remove_value(NAME);
            let _ = approved.remove_value(NAME);
            return Ok(());
        }
        let program = std::env::current_exe()?;
        key.set_string(NAME, format!("\"{}\" {}", program.display(), super::HIDDEN))
            .and_then(|()| approved.set_bytes(NAME, windows_registry::Type::Bytes, &ENABLED))
            .map_err(std::io::Error::other)
    }

    pub fn starts_at_login() -> bool {
        let read = |path: &str| windows_registry::CURRENT_USER.open(path);
        let run = read(RUN).and_then(|key| key.get_string(NAME));
        let approved = read(APPROVED).and_then(|key| key.get_value(NAME));
        // Nothing said of it is on, as Windows takes it.
        let off = approved.is_ok_and(|mark| mark.first().is_some_and(|first| first % 2 == 1));
        run.is_ok() && !off
    }
}

/// macOS: the app itself as a login item, `SMAppService.mainAppService` (macOS 13 and later), as Electron registers it, so
/// the person's switch from the Electron app, the same app to the system, stays theirs; and what opened this launch, as
/// Electron's `wasOpenedAtLogin` reads it.
#[cfg(target_os = "macos")]
mod platform {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{class, msg_send};

    #[link(name = "ServiceManagement", kind = "framework")]
    unsafe extern "C" {}

    /// `SMAppServiceStatus`'s `notRegistered`, and `notFound`: what there is nothing to take away from.
    const NOT_REGISTERED: isize = 0;
    const NOT_FOUND: isize = 3;
    /// And `enabled`; between them `requiresApproval`, for one the person turned off in System Settings.
    const ENABLED: isize = 1;

    pub fn starts_at_login() -> bool {
        // SAFETY: as below: `status` is an NSInteger of an object of the class's own.
        AnyClass::get(c"SMAppService").is_some_and(|services| unsafe {
            let app: Retained<AnyObject> = msg_send![services, mainAppService];
            let status: isize = msg_send![&*app, status];
            status == ENABLED
        })
    }

    pub fn start_at_login(on: bool) -> std::io::Result<()> {
        let Some(services) = AnyClass::get(c"SMAppService") else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "opening at login needs macOS 13",
            ));
        };
        // SAFETY: the class's own methods, as Apple declares them: `mainAppService` is an object, `status` an
        // NSInteger, and each of the two takes an NSError's place and answers whether it could.
        unsafe {
            let app: Retained<AnyObject> = msg_send![services, mainAppService];
            let mut error: *mut AnyObject = std::ptr::null_mut();
            let done: Bool = if on {
                msg_send![&*app, registerAndReturnError: &mut error]
            } else {
                let status: isize = msg_send![&*app, status];
                if status == NOT_REGISTERED || status == NOT_FOUND {
                    return Ok(());
                }
                msg_send![&*app, unregisterAndReturnError: &mut error]
            };
            if done.as_bool() {
                return Ok(());
            }
            Err(std::io::Error::other(said(error)))
        }
    }

    /// What an NSError says.
    unsafe fn said(error: *mut AnyObject) -> String {
        if error.is_null() {
            return "macOS wouldn't change the login item".to_owned();
        }
        // SAFETY: an NSError's description is an NSString, whose UTF-8 lives as long as it does.
        unsafe {
            let description: Retained<AnyObject> = msg_send![error, localizedDescription];
            let utf8: *const std::ffi::c_char = msg_send![&*description, UTF8String];
            std::ffi::CStr::from_ptr(utf8)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// A four-character code, as Apple events name things.
    const fn code(name: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*name)
    }

    /// Whether the event being heard is the one that opens an app, saying it is opened as a login item.
    pub fn opened_at_login() -> bool {
        // SAFETY: AppKit's own objects, each nil where there is none; the codes are the types they are declared with.
        unsafe {
            let manager: Option<Retained<AnyObject>> =
                msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
            let Some(manager) = manager else { return false };
            let event: Option<Retained<AnyObject>> = msg_send![&*manager, currentAppleEvent];
            let Some(event) = event else { return false };
            let id: u32 = msg_send![&*event, eventID];
            // kAEOpenApplication, and its keyAEPropData, keyAELaunchedAsLogInItem.
            if id != code(b"oapp") {
                return false;
            }
            let data: Option<Retained<AnyObject>> =
                msg_send![&*event, paramDescriptorForKeyword: code(b"prdt")];
            data.is_some_and(|data| {
                let kind: u32 = msg_send![&*data, enumCodeValue];
                kind == code(b"lgit")
            })
        }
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
