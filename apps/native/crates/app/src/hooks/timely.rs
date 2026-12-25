//! While the driver's hand moves, its timers are kept to: macOS stretches those of an app it takes to be idle, as one no one
//! looks at on a runner, by 30 ms and up to a second, and a wheel's notches 16 ms apart then left as late with the window's
//! thread asleep. What came of them was read as the app's own frames.

/// Kept while it matters when this app's timers fire.
pub(super) struct Timely {
    #[cfg(target_os = "macos")]
    activity: objc2::rc::Retained<objc2::runtime::AnyObject>,
}

impl Timely {
    pub(super) fn new() -> Timely {
        Timely {
            #[cfg(target_os = "macos")]
            activity: mac::begin(),
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for Timely {
    fn drop(&mut self) {
        mac::end(&self.activity);
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    /// `NSActivityUserInitiated` and `NSActivityLatencyCritical`.
    const TIMELY: u64 = 0x00FF_FFFF | 0xFF_0000_0000;

    fn process() -> Retained<AnyObject> {
        // SAFETY: the process's own information, there for as long as it is.
        unsafe { msg_send![class!(NSProcessInfo), processInfo] }
    }

    pub(super) fn begin() -> Retained<AnyObject> {
        let why = NSString::from_str("a movement timed by the specs' driver");
        // SAFETY: the options are Foundation's own, and what it answers is ended once, as its keeper is dropped.
        unsafe { msg_send![&*process(), beginActivityWithOptions: TIMELY, reason: &*why] }
    }

    pub(super) fn end(activity: &AnyObject) {
        // SAFETY: what `begin` answered, not ended before.
        let () = unsafe { msg_send![&*process(), endActivity: activity] };
    }
}
