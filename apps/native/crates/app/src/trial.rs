//! Althar tried before it takes another's place: the app that would be replaced by this one runs it once with
//! [`ASKED`], and keeps itself where this one can't open here (the Electron app's `main/updates/trial.ts`; on Windows
//! the installer, `scripts/package/installer.nsh`). It opens a window on this computer's graphics, as the app does,
//! which nobody sees, and ends. It reads and writes nothing of the person's, starts no runtime, and is no second Althar
//! to one that is open.
//!
//! How it ends says how it went: 0 where the window opened; [`SLOW`] where it was still at it after two minutes, which
//! says nothing of whether it can, and says what it was at; anything else, a crash too, where it can't.

use std::process::exit;
use std::sync::Mutex;
use std::time::Duration;

use gpui_kit::{
    ActivationPolicy, App, AppContext as _, AsyncApp, Bounds, Context, IntoElement, Render, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point, px, size,
};

/// What a trial is asked by. The Electron app and the installer say the same.
pub const ASKED: &str = "--althar-trial";

/// `EX_TEMPFAIL`: not now, which isn't never.
const SLOW: i32 = 75;
const LONGEST: Duration = Duration::from_secs(120);

/// What it is at, for one that is still at it then.
static AT: Mutex<&str> = Mutex::new("connecting to the display");

fn at(step: &'static str) {
    if let Ok(mut at) = AT.lock() {
        *at = step;
    }
}

struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Nothing>) -> impl IntoElement {
        div()
    }
}

/// What electron-builder's AppImage starts any app with first, where the system lets a person's programs make no namespaces, as
/// Ubuntu does since 23.10.
const UNSANDBOXED: &str = "--no-sandbox";

/// Whether this launch is a trial.
pub fn asked() -> bool {
    asked_in(std::env::args().skip(1))
}

fn asked_in(mut args: impl Iterator<Item = String>) -> bool {
    args.find(|one| one != UNSANDBOXED)
        .is_some_and(|first| first == ASKED)
}

/// Tries, and ends the process.
pub fn run() -> ! {
    // A package made to fail, for what is then done about it to be tried (e2e/updatesToNative.spec.ts); no release is.
    if option_env!("ALTHAR_TRIAL_FAILS").is_some() {
        eprintln!("Althar was built to fail its trial");
        exit(1);
    }
    std::thread::spawn(|| {
        std::thread::sleep(LONGEST);
        let at = AT.lock().map_or("", |at| *at);
        eprintln!("Althar was still {at} after {} seconds", LONGEST.as_secs());
        exit(SLOW);
    });
    gpui_kit::application().run(|cx: &mut App| {
        at("opening a window");
        // No place on a Mac's Dock.
        cx.set_activation_policy(ActivationPolicy::Accessory);
        // With no display to connect to, GPUI opens windows nobody could see.
        if cx.compositor_name() == "headless" {
            eprintln!("Althar finds no display here");
            exit(1);
        }
        let bounds = Bounds::new(point(px(-32000.), px(-32000.)), size(px(1.), px(1.)));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let opening = cx.open_window(options, |_, cx| cx.new(|_| Nothing));
        cx.spawn(async move |_: &mut AsyncApp| match opening.await {
            // Before anything is drawn in it: its surface and what draws on it are made as it opens.
            Ok(_) => exit(0),
            Err(error) => {
                eprintln!("Althar can't open a window here: {error:#}");
                exit(1);
            }
        })
        .detach();
    });
    // The app's own run ended with no answer: there is nothing here to open a window on.
    exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trial_is_one_whatever_its_package_says_before_it() {
        let asked = |args: &[&str]| asked_in(args.iter().map(|one| (*one).to_owned()));
        assert!(asked(&[ASKED]));
        assert!(asked(&[UNSANDBOXED, ASKED]));
        assert!(!asked(&[]));
        assert!(!asked(&[UNSANDBOXED]));
        assert!(!asked(&["althar://task/1", ASKED]));
    }
}
