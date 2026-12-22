//! The system's accent on a Mac and Windows, as Electron's `systemPreferences` reads and follows it
//! (`getAccentColor`, `accent-color-changed`). Linux's is its desktop portal's ([`super::chrome`]).

use super::chrome::Stop;
use super::desktop::Rgb;

/// The accent now; none where the system has none, and on Linux.
pub fn system_accent() -> Option<Rgb> {
    #[cfg(target_os = "macos")]
    return mac::accent();
    #[cfg(windows)]
    return win::accent();
    #[cfg(not(any(target_os = "macos", windows)))]
    None
}

/// Listens for the accent's changes; none where it can't be, and on Linux.
pub fn on_system_accent(listener: Box<dyn Fn() + Send>) -> Option<Stop> {
    #[cfg(target_os = "macos")]
    return mac::follow(listener);
    #[cfg(windows)]
    return win::follow(listener);
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        drop(listener);
        None
    }
}

/// The registry's `AccentColor`, written `0xAABBGGRR`.
#[cfg(any(windows, test))]
fn of_abgr(value: u32) -> Rgb {
    let [r, g, b, _] = value.to_le_bytes();
    Rgb { r, g, b }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2_app_kit::{NSColor, NSColorSpace, NSSystemColorsDidChangeNotification};
    use objc2_foundation::{NSNotification, NSNotificationCenter};

    use super::{Rgb, Stop};

    pub fn accent() -> Option<Rgb> {
        let colour =
            NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
        let channel = |share: f64| (share.clamp(0., 1.) * 255.).round() as u8;
        Some(Rgb {
            r: channel(colour.redComponent()),
            g: channel(colour.greenComponent()),
            b: channel(colour.blueComponent()),
        })
    }

    /// What was given to listen with, given back to stop: the notification centre may be asked from any thread.
    struct Observer(Retained<ProtocolObject<dyn NSObjectProtocol>>);

    // SAFETY: only ever given back to `removeObserver`, which any thread may call.
    unsafe impl Send for Observer {}

    impl Observer {
        fn stop(self) {
            // SAFETY: the observer is the one the centre gave.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.0.as_ref()) };
        }
    }

    pub fn follow(listener: Box<dyn Fn() + Send>) -> Option<Stop> {
        let heard = RcBlock::new(move |_: NonNull<NSNotification>| listener());
        // SAFETY: the name is AppKit's own, and the block takes the notification it is given. With no queue, it runs on
        // the thread the notification is posted on, the app's own.
        let observer = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSSystemColorsDidChangeNotification),
                None,
                None,
                &heard,
            )
        };
        let observer = Observer(observer);
        Some(Box::new(move || observer.stop()))
    }
}

#[cfg(windows)]
mod win {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows_sys::Win32::System::Registry::{
        HKEY, REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue,
    };

    use super::{Rgb, Stop, of_abgr};

    const DWM: &str = r"Software\Microsoft\Windows\DWM";

    pub fn accent() -> Option<Rgb> {
        let key = windows_registry::CURRENT_USER.open(DWM).ok()?;
        key.get_u32("AccentColor").ok().map(of_abgr)
    }

    /// Waits on the key the accent is kept in, on a thread of its own, which goes with the app: a wait on the registry
    /// can't be called off, so once stopped it hears one more change and ends.
    pub fn follow(listener: Box<dyn Fn() + Send>) -> Option<Stop> {
        let stopped = Arc::new(AtomicBool::new(false));
        let stops = stopped.clone();
        std::thread::Builder::new()
            .name("accent".to_owned())
            .spawn(move || {
                let Ok(key) = windows_registry::CURRENT_USER.open(DWM) else {
                    return;
                };
                let mut last = accent();
                loop {
                    // SAFETY: the key is open for as long as the wait.
                    let heard = unsafe {
                        RegNotifyChangeKeyValue(
                            key.as_raw() as HKEY,
                            0,
                            REG_NOTIFY_CHANGE_LAST_SET,
                            std::ptr::null_mut(),
                            0,
                        )
                    };
                    if heard != 0 || stopped.load(Ordering::Relaxed) {
                        return;
                    }
                    let now = accent();
                    if now != last {
                        last = now;
                        listener();
                    }
                }
            })
            .ok()?;
        Some(Box::new(move || stops.store(true, Ordering::Relaxed)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_registrys_accent() {
        // Windows' own blue, #0078d4.
        let blue = Rgb {
            r: 0,
            g: 0x78,
            b: 0xd4,
        };
        assert_eq!(of_abgr(0xffd4_7800), blue);
    }
}
