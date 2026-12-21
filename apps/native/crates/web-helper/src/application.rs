//! The helper's `NSApplication` on macOS. CEF's browser process must have one that answers `CrAppProtocol`'s and
//! `CrAppControlProtocol`'s messages (CEF's `CefAppProtocol`): Chromium asks the application whether it is handling an
//! event before it runs a nested loop, and a plain `NSApplication` doesn't know the message. It is made before CEF
//! starts, in the browser process alone: a subprocess makes no application.
//!
//! The class is made through the Objective-C runtime, so the helper needs nothing of AppKit's at build time.

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};

/// Whether the application is inside `sendEvent:`; there is one application in a process.
static SENDING: AtomicBool = AtomicBool::new(false);

extern "C-unwind" fn is_handling_send_event(_this: &AnyObject, _sel: Sel) -> Bool {
    Bool::new(SENDING.load(Ordering::Relaxed))
}

extern "C-unwind" fn set_handling_send_event(_this: &AnyObject, _sel: Sel, handling: Bool) {
    SENDING.store(handling.as_bool(), Ordering::Relaxed);
}

extern "C-unwind" fn send_event(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    let was = SENDING.swap(true, Ordering::Relaxed);
    // SAFETY: `NSApplication`'s own `sendEvent:`, given the event this one was sent.
    let _: () = unsafe { msg_send![super(this, class!(NSApplication)), sendEvent: event] };
    SENDING.store(was, Ordering::Relaxed);
}

/// Makes the process's application, of a class CEF can ask. Called once, on the main thread, after CEF's framework
/// is loaded (its protocols are known to the runtime from then) and before CEF starts.
pub fn share() {
    let Some(mut builder) = ClassBuilder::new(c"AltharWebApplication", class!(NSApplication))
    else {
        return;
    };
    // SAFETY: each function takes what its selector is sent with and answers what it is read as.
    unsafe {
        builder.add_method(
            sel!(isHandlingSendEvent),
            is_handling_send_event as extern "C-unwind" fn(_, _) -> _,
        );
        builder.add_method(
            sel!(setHandlingSendEvent:),
            set_handling_send_event as extern "C-unwind" fn(_, _, _),
        );
        builder.add_method(
            sel!(sendEvent:),
            send_event as extern "C-unwind" fn(_, _, _),
        );
    }
    for name in [c"CrAppProtocol", c"CrAppControlProtocol", c"CefAppProtocol"] {
        if let Some(protocol) = AnyProtocol::get(name) {
            builder.add_protocol(protocol);
        }
    }
    let class: &AnyClass = builder.register();
    // SAFETY: `sharedApplication` sent to a subclass of `NSApplication` before anything else made the application.
    let _: *mut AnyObject = unsafe { msg_send![class, sharedApplication] };
}
