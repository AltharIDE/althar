//! The system's box a question is asked in: its words and its buttons. AppKit makes one on the main thread alone, which
//! no test of the usual harness runs on, so this one has a `main` of its own. It is never shown.

#[cfg(target_os = "macos")]
fn main() {
    use gpui::{PromptButton, PromptLevel};
    use objc2_app_kit::{NSAlertStyle, NSApplication};
    use objc2_foundation::MainThreadMarker;

    let main_thread = MainThreadMarker::new().expect("a program's main is on its main thread");
    let _app = NSApplication::sharedApplication(main_thread);
    let buttons = |level, msg: &str, detail: Option<&str>, answers: &[PromptButton]| {
        let alert = gpui_platform_macos::alert_of(main_thread, level, msg, detail, answers);
        assert_eq!(alert.messageText().to_string(), msg);
        assert_eq!(alert.informativeText().to_string(), detail.unwrap_or(""));
        let buttons = (alert.buttons().iter())
            .map(|one| (one.title().to_string(), one.keyEquivalent().to_string()))
            .collect::<Vec<_>>();
        // What the box answers with is a button's tag, its place among those asked for.
        let tags: Vec<_> = alert.buttons().iter().map(|one| one.tag()).collect();
        assert_eq!(tags, (0..answers.len() as isize).collect::<Vec<_>>());
        (alert.alertStyle(), buttons)
    };
    let named = |title: &str, key: &str| (title.to_owned(), key.to_owned());

    let (style, stopped) = buttons(
        PromptLevel::Critical,
        "Althar stopped",
        Some("Althar's runtime keeps stopping (code -1). Open Althar again to carry on."),
        &[PromptButton::ok("OK")],
    );
    assert_eq!(style, NSAlertStyle::Critical);
    assert_eq!(stopped, [named("OK", "\r")]);

    // Return is the first's, Escape Cancel's, wherever it is.
    let (style, asked) = buttons(
        PromptLevel::Info,
        "Add github to runner-1?",
        None,
        &[PromptButton::ok("Add"), PromptButton::cancel("Not now")],
    );
    assert_eq!(style, NSAlertStyle::Informational);
    assert_eq!(asked, [named("Add", "\r"), named("Not now", "\u{1b}")]);
    println!("the system's box asks as it is told");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
