//! A picker is a sheet of the window it is asked from, as a Mac's own apps have it. AppKit makes one on the main thread
//! alone, which no test of the usual harness runs on, so this one has a `main` of its own.

#[cfg(target_os = "macos")]
fn main() {
    use std::{cell::Cell, rc::Rc};

    use block2::RcBlock;
    use objc2::{AnyThread as _, MainThreadOnly as _};
    use objc2_app_kit::{
        NSApplication, NSBackingStoreType, NSModalResponse, NSModalResponseCancel, NSOpenPanel,
        NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{
        MainThreadMarker, NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSRunLoop, NSSize,
    };

    let main_thread = MainThreadMarker::new().expect("a program's main is on its main thread");
    let _app = NSApplication::sharedApplication(main_thread);
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main_thread),
            NSRect::new(NSPoint::new(100., 100.), NSSize::new(800., 600.)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: it is held here for as long as it is used.
    unsafe { window.setReleasedWhenClosed(false) };
    window.orderFront(None);

    let turn_until = |what: &str, holds: &dyn Fn() -> bool| {
        for _ in 0..200 {
            if holds() {
                return;
            }
            let soon = NSDate::initWithTimeIntervalSinceNow(NSDate::alloc(), 0.05);
            NSRunLoop::currentRunLoop()
                .runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &soon);
        }
        panic!("{what} within ten seconds");
    };
    let answer = Rc::new(Cell::new(None));
    let answered = RcBlock::new({
        let answer = answer.clone();
        move |response: NSModalResponse| answer.set(Some(response))
    });
    let panel = NSOpenPanel::openPanel(main_thread);
    gpui_platform_macos::show_panel(&panel, Some(&window), &answered);
    turn_until("no sheet over the window", &|| {
        window.attachedSheet().is_some()
    });
    window.endSheet_returnCode(&panel, NSModalResponseCancel);
    turn_until("no answer", &|| answer.get().is_some());
    assert_eq!(answer.get(), Some(NSModalResponseCancel));
    println!("a picker is a sheet of its window");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
