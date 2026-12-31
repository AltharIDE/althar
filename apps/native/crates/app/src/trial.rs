//! Althar tried before it takes another's place: the app that would be replaced by this one runs it once with
//! [`ASKED`], and keeps itself where this one can't open here (the Electron app's `main/updates/trial.ts`; on Windows
//! the installer, `scripts/package/installer.nsh`). It opens a window on this computer's graphics, as the app does,
//! which nobody sees, starts its runtime on an empty folder of its own and has it answer as it answers a window, and
//! ends. It reads nothing of the person's but how git is set up, writes nothing
//! of theirs, and is no second Althar to one that is open.
//!
//! How it ends says how it went: 0 where the window opened and the runtime answered; [`SLOW`] where it was still at
//! either after two minutes, or had no folder to try the runtime on, which says nothing of whether it can, and says what
//! it was at; anything else, a crash too, where it can't.

use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::Mutex;
use std::time::Duration;

use althar_shell::runtime::frames::read_frame;
use althar_shell::runtime::{AfterExit, FromRuntime, Runtime, RuntimeEvent, RuntimeOptions};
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

/// How trying the runtime went.
#[derive(Debug, PartialEq)]
enum Tried {
    Answers,
    /// It couldn't be tried, for a reason that is none of its own.
    Unknown(String),
    Fails(String),
}

/// The runtime on a profile of its own in `folder`, with nothing of the person's: their agents' settings are looked for
/// there too. It is never told that a first screen was drawn, which is what it looks for their agents after, and what it
/// goes to the network after.
fn options(folder: &Path) -> RuntimeOptions {
    RuntimeOptions {
        node: None,
        bundle: None,
        program: None,
        profile: folder.join("profile"),
        worktrees: folder.join("worktrees"),
        chosen_worktrees: None,
        logs: folder.join("logs"),
        compile_cache: folder.join("compile-cache"),
        app_version: althar_shell::VERSION.to_owned(),
        locale: "en".to_owned(),
        language: None,
        accounts: false,
        env: vec![("ALTHAR_AGENT_HOME".into(), folder.join("home").into())],
    }
}

/// Starts the runtime, started again after a crash as the app does, and waits until a window's connection is answered.
fn answers(options: RuntimeOptions) -> Tried {
    let (runtime, events) = match Runtime::start(move || options.clone()) {
        Ok(started) => started,
        Err(error) => return Tried::Fails(format!("Althar's runtime can't be started: {error}")),
    };
    loop {
        match events.recv() {
            Ok(RuntimeEvent::Said(FromRuntime::RuntimeReady)) => break,
            Ok(RuntimeEvent::Said(FromRuntime::StoreFailed { reason, .. })) => {
                return Tried::Fails(format!("Althar's runtime can't open a store: {reason}"));
            }
            Ok(RuntimeEvent::Exited { code, next, .. }) if next != AfterExit::Restart => {
                return Tried::Fails(match code {
                    Some(code) => format!("Althar's runtime ended with exit code {code}"),
                    None => "Althar's runtime was ended".to_owned(),
                });
            }
            Ok(_) => {}
            Err(_) => return Tried::Fails("Althar's runtime is gone".to_owned()),
        }
    }
    // The server's own first word to a window.
    match runtime
        .connect_window()
        .and_then(|mut stream| read_frame(&mut stream))
    {
        Ok(Some(_)) => Tried::Answers,
        Ok(None) => Tried::Fails("Althar's runtime closed the window's connection".to_owned()),
        Err(error) => Tried::Fails(format!("Althar's runtime doesn't answer: {error}")),
    }
}

/// [`answers`], on a folder made for it and taken away after: the runtime has stopped by then, as `answers` drops it.
fn runtime() -> Tried {
    let folder: PathBuf = std::env::temp_dir().join(format!("althar-trial-{}", std::process::id()));
    #[allow(unused_mut)]
    let mut own = std::fs::DirBuilder::new();
    // Theirs alone, where others share the folder it is in.
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut own, 0o700);
    if let Err(error) = own.create(&folder) {
        return Tried::Unknown(format!(
            "Althar has no folder to try its runtime on: {error}"
        ));
    }
    let tried = answers(options(&folder));
    let _ = std::fs::remove_dir_all(&folder);
    tried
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
    asked_in(althar_shell::arguments().into_iter().skip(1))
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
    // Both at once: either may take a while the first time, as a system looks through what it has never run.
    let (say, said) = async_channel::bounded(1);
    std::thread::spawn(move || say.send_blocking(runtime()));
    gpui_kit::application().run(move |cx: &mut App| {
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
            Ok(_) => {
                at("starting its runtime");
                match said.recv().await {
                    Ok(Tried::Answers) => exit(0),
                    Ok(Tried::Unknown(why)) => {
                        eprintln!("{why}");
                        exit(SLOW);
                    }
                    Ok(Tried::Fails(why)) => {
                        eprintln!("{why}");
                        exit(1);
                    }
                    Err(_) => {
                        eprintln!("Althar's runtime couldn't be tried");
                        exit(1);
                    }
                }
            }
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

    /// A trial of a runtime that runs `script`, on a folder of the test's own.
    fn tried(name: &str, script: &str) -> Tried {
        let folder =
            std::env::temp_dir().join(format!("althar-tried-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let bundle = folder.join("runtime.js");
        std::fs::write(&bundle, script).unwrap();
        let tried = answers(RuntimeOptions {
            bundle: Some(bundle),
            ..options(&folder)
        });
        let _ = std::fs::remove_dir_all(&folder);
        tried
    }

    #[test]
    fn a_runtime_that_keeps_ending_fails_its_trial_and_says_how() {
        assert_eq!(
            tried("ends", "process.exit(7)"),
            Tried::Fails("Althar's runtime ended with exit code 7".to_owned())
        );
    }

    #[test]
    fn a_runtime_that_isnt_there_fails_its_trial() {
        let gone = tried("gone", "require('./not-there.node')");
        assert_eq!(
            gone,
            Tried::Fails("Althar's runtime ended with exit code 1".to_owned())
        );
    }
}
