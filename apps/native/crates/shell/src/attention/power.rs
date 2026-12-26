//! When this computer is plugged in or goes on battery, as a Mac and Windows say it (Electron's `powerMonitor`'s `on-ac`
//! and `on-battery`). Linux says it to no one who hasn't UPower, so there it is only looked at each minute.

/// Calls `changed` as the power source changes, for as long as the app runs; the first call may be for how it is now.
#[cfg(target_os = "macos")]
pub fn follow(changed: impl Fn() + Send + Sync + 'static) {
    use std::ffi::c_void;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSNotificationCreateRunLoopSource(
            callback: extern "C" fn(*mut c_void),
            context: *mut c_void,
        ) -> *mut c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopGetCurrent() -> *mut c_void;
        fn CFRunLoopAddSource(into: *mut c_void, source: *mut c_void, mode: *const c_void);
        fn CFRunLoopRun();
    }
    type Changed = Box<dyn Fn() + Send>;
    extern "C" fn heard(context: *mut c_void) {
        // SAFETY: what `follow` left there for as long as the app runs, called on its thread alone.
        let changed = unsafe { &*context.cast::<Changed>() };
        changed();
    }

    let _ = std::thread::Builder::new()
        .name("althar-power-source".into())
        .spawn(move || {
            let changed: Changed = Box::new(changed);
            let context = Box::into_raw(Box::new(changed)).cast();
            // SAFETY: the context lives as long as the app; the source, made here, is given to this thread's own loop.
            unsafe {
                let source = IOPSNotificationCreateRunLoopSource(heard, context);
                if !source.is_null() {
                    CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopDefaultMode);
                    CFRunLoopRun();
                }
            }
        });
}

/// Calls `changed` as the power source changes, for as long as the app runs; the first call is for how it is now.
#[cfg(windows)]
pub fn follow(changed: impl Fn() + Send + Sync + 'static) {
    use std::ffi::c_void;

    use windows_sys::Win32::System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerSettingRegisterNotification,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;
    use windows_sys::core::GUID;

    /// `GUID_ACDC_POWER_SOURCE`.
    const POWER_SOURCE: GUID = GUID::from_u128(0x5d3e9a59_e9d5_4b00_a6bd_ff34ff516548);

    type Changed = Box<dyn Fn() + Send + Sync>;
    unsafe extern "system" fn heard(context: *const c_void, _: u32, _: *const c_void) -> u32 {
        // SAFETY: what `follow` left there for as long as the app runs, shared between threads.
        let changed = unsafe { &*context.cast::<Changed>() };
        changed();
        0
    }

    let changed: Changed = Box::new(changed);
    // Kept as long as the app runs, as the registration is.
    let asks = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(heard),
        Context: Box::into_raw(Box::new(changed)).cast(),
    }));
    let mut registered = std::ptr::null_mut();
    // SAFETY: each address is good for the call, and what is kept of them for as long as the app runs.
    unsafe {
        PowerSettingRegisterNotification(
            &POWER_SOURCE,
            DEVICE_NOTIFY_CALLBACK,
            std::ptr::from_mut(asks).cast(),
            &mut registered,
        )
    };
}

/// Nothing says it here.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn follow(_changed: impl Fn() + Send + Sync + 'static) {}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn windows_says_the_power_source_as_it_is_asked_to() {
        let (tell, told) = std::sync::mpsc::channel();
        super::follow(move || {
            let _ = tell.send(());
        });
        // Windows calls once with how it is now.
        assert!(
            told.recv_timeout(std::time::Duration::from_secs(10))
                .is_ok()
        );
    }
}
