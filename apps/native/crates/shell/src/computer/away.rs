//! Whether the person has left this computer to itself: its screen locked, or another's session on it. No task uses it
//! then (Electron's `lock-screen` and `user-did-resign-active`). It is asked each second while there is a session, rather
//! than heard, which each system would need a window or a run loop for. And what a Mac lets Althar do.

/// Why nobody is here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Away {
    Locked,
    /// Another person's session has the screen, or none does.
    Elsewhere,
}

/// Whether the person is away; none where they are here, or the system doesn't say.
pub fn away() -> Option<Away> {
    system::away()
}

/// What the system lets Althar do with other apps, where it has a say.
pub fn grants() -> Option<super::sessions::Grants> {
    #[cfg(target_os = "macos")]
    return Some(system::grants());
    #[cfg(not(target_os = "macos"))]
    None
}

fn read(locked: Option<bool>, here: Option<bool>) -> Option<Away> {
    if locked == Some(true) {
        Some(Away::Locked)
    } else if here == Some(false) {
        Some(Away::Elsewhere)
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use zbus::{Connection, OwnedVariant};

    use super::{Away, read};

    static BUS: Mutex<Option<Connection>> = Mutex::new(None);

    pub fn away() -> Option<Away> {
        let mut bus = BUS.lock().unwrap_or_else(|poison| poison.into_inner());
        let said = zbus::block_on(async {
            let connection = match &*bus {
                Some(connection) => connection.clone(),
                None => Connection::system().await.ok()?,
            };
            let answer = connection
                .call_method(
                    Some("org.freedesktop.login1"),
                    "/org/freedesktop/login1/session/auto",
                    Some("org.freedesktop.DBus.Properties"),
                    "GetAll",
                    &"org.freedesktop.login1.Session",
                )
                .await
                .ok()?;
            let said: HashMap<String, OwnedVariant> = answer.body().deserialize().ok()?;
            Some((connection, said))
        });
        let Some((connection, said)) = said else {
            *bus = None;
            return None;
        };
        *bus = Some(connection);
        let is = |name: &str| said.get(name).and_then(|value| bool::try_from(value).ok());
        read(is("LockedHint"), is("Active"))
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::{CStr, c_char, c_void};

    use super::super::sessions::Grants;
    use super::{Away, read};

    type Ref = *const c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> Ref;
        fn CGPreflightScreenCaptureAccess() -> bool;
    }
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(allocator: Ref, text: *const c_char, encoding: u32) -> Ref;
        fn CFDictionaryGetValue(dictionary: Ref, key: Ref) -> Ref;
        fn CFGetTypeID(value: Ref) -> usize;
        fn CFBooleanGetTypeID() -> usize;
        fn CFBooleanGetValue(value: Ref) -> u8;
        fn CFRelease(value: Ref);
    }
    const UTF8: u32 = 0x0800_0100;

    /// A yes or no the session's dictionary has by a name.
    fn is(session: Ref, name: &CStr) -> Option<bool> {
        // SAFETY: `session` is a dictionary its caller holds; the key made is let go of here, and the value, the
        // dictionary's own, is read only once it is known to be a boolean.
        unsafe {
            let key = CFStringCreateWithCString(std::ptr::null(), name.as_ptr(), UTF8);
            if key.is_null() {
                return None;
            }
            let value = CFDictionaryGetValue(session, key);
            CFRelease(key);
            (!value.is_null() && CFGetTypeID(value) == CFBooleanGetTypeID())
                .then(|| CFBooleanGetValue(value) != 0)
        }
    }

    pub fn away() -> Option<Away> {
        // SAFETY: gives a dictionary the caller lets go of, or none where there is no session with a screen.
        let session = unsafe { CGSessionCopyCurrentDictionary() };
        if session.is_null() {
            return None;
        }
        let found = read(
            is(session, c"CGSSessionScreenIsLocked"),
            is(session, c"kCGSSessionOnConsoleKey"),
        );
        // SAFETY: made above, and not used again.
        unsafe { CFRelease(session) };
        found
    }

    pub fn grants() -> Grants {
        // SAFETY: neither takes anything, asks the person anything, or changes anything.
        unsafe {
            Grants {
                screen: CGPreflightScreenCaptureAccess(),
                access: AXIsProcessTrusted() != 0,
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSActive, WTSFreeMemory, WTSINFOEXW,
        WTSQuerySessionInformationW, WTSSessionInfoEx,
    };

    use super::{Away, read};

    /// `WTS_SESSIONSTATE_LOCK` and `WTS_SESSIONSTATE_UNLOCK`, as every Windows since 8 says them.
    const LOCK: i32 = 0;
    const UNLOCK: i32 = 1;

    pub fn away() -> Option<Away> {
        let mut said: *mut u16 = std::ptr::null_mut();
        let mut length = 0u32;
        // SAFETY: on success `said` is memory of `length` bytes this lets go of below.
        let asked = unsafe {
            WTSQuerySessionInformationW(
                WTS_CURRENT_SERVER_HANDLE,
                WTS_CURRENT_SESSION,
                WTSSessionInfoEx,
                &mut said,
                &mut length,
            )
        };
        if asked == 0 || said.is_null() {
            return None;
        }
        let found = (length as usize >= size_of::<WTSINFOEXW>()).then(|| {
            // SAFETY: it holds a `WTSINFOEXW`, by its length, read without asking it to be aligned.
            let info = unsafe { std::ptr::read_unaligned(said.cast::<WTSINFOEXW>()) };
            // SAFETY: level 1 is the only one there is.
            let session = unsafe { info.Data.WTSInfoExLevel1 };
            let locked = match session.SessionFlags {
                LOCK => Some(true),
                UNLOCK => Some(false),
                _ => None,
            };
            read(locked, Some(session.SessionState == WTSActive))
        });
        // SAFETY: what the call above gave.
        unsafe { WTSFreeMemory(said.cast()) };
        found.flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_is_said_before_elsewhere_and_what_isnt_known_is_here() {
        assert_eq!(read(Some(true), Some(false)), Some(Away::Locked));
        assert_eq!(read(Some(false), Some(false)), Some(Away::Elsewhere));
        assert_eq!(read(None, Some(true)), None);
        assert_eq!(read(None, None), None);
    }

    #[test]
    fn it_can_be_asked_on_any_computer() {
        // A runner's session may have no screen: only that asking harms nothing is known here.
        let _ = away();
        assert_eq!(grants().is_some(), cfg!(target_os = "macos"));
    }
}
