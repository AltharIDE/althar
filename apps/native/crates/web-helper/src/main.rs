//! The web content helper (docs/plans/native.md, Webviews): CEF, windowless, in a process of its own that the window
//! starts as a page is about to open and stops a little after the last one closes ([`althar_web::lifetime`]). Its
//! frames go to the window over shared memory ([`althar_web::frames`]); what the window asks and what the helper
//! answers are lines on its stdin and stdout ([`althar_web::protocol`]). The same program is each of CEF's
//! subprocesses (renderer, GPU, utility), as `browser_subprocess_path` names it.
//!
//! It is given, in its environment: `ALTHAR_CEF_DIR`, where CEF was unpacked ([`althar_web::install`]), and
//! `ALTHAR_WEB_CACHE`, the root every page's profile goes under.
//!
//! Not here yet, as the gate found (docs/research/native-gates.md): `<select>` popups are drawn by Chromium in a
//! widget of their own (`PET_POPUP`), which this helper doesn't composite; dialogs, file choosers, drag and drop,
//! context menus and accessibility through the helper; and the Linux sandbox (`no_sandbox`, as the gate ran).

mod cef_page;
mod pages;
mod schemes;

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Mutex;

use althar_web::protocol::{self, FromHelper, ToHelper};
use cef::*;

/// What the helper says, one line at a time, from whichever thread says it.
pub fn say(message: &FromHelper) {
    static OUT: Mutex<()> = Mutex::new(());
    let _held = OUT.lock();
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(protocol::line(message).as_bytes());
    let _ = out.flush();
}

wrap_app! {
    struct HelperApp;

    impl App {
        fn on_before_command_line_processing(&self, process_type: Option<&CefString>, command_line: Option<&mut CommandLine>) {
            // Only the browser process's own: its subprocesses are told by it.
            if process_type.map(|kind| !kind.to_string().is_empty()).unwrap_or(false) {
                return;
            }
            let Some(command_line) = command_line else { return };
            for switch in [
                // No GPU process: frames are painted in software into shared memory (a GPU texture comes later, per
                // platform, as the plan says).
                "disable-gpu",
                "disable-gpu-compositing",
                // A page's sound and video still play; nothing asks the system's keychain or shows a first-run page.
                "use-mock-keychain",
                "no-first-run",
                "no-default-browser-check",
                "disable-component-update",
                // A page in the background keeps its timers, as Electron's `backgroundThrottling: false` pages did.
                "disable-background-timer-throttling",
                "disable-renderer-backgrounding",
            ] {
                command_line.append_switch(Some(&CefString::from(switch)));
            }
            #[cfg(target_os = "linux")]
            command_line.append_switch_with_value(Some(&CefString::from("ozone-platform")), Some(&CefString::from("headless")));
        }

        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            if let Some(registrar) = registrar {
                schemes::register(registrar);
            }
        }
    }
}

fn main() {
    let args = cef::args::Args::new();
    #[cfg(target_os = "macos")]
    let _loader = {
        // On macOS CEF is a framework loaded by path: the one the download unpacked.
        let framework = std::env::var_os("ALTHAR_CEF_DIR")
            .map(PathBuf::from)
            .unwrap_or_default();
        let loader =
            cef::library_loader::LibraryLoader::new(&framework.join("Contents/MacOS/x"), false);
        assert!(loader.load(), "CEF's framework didn't load");
        loader
    };
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let mut app = HelperApp::new();
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if code >= 0 {
        // One of CEF's subprocesses, done.
        std::process::exit(code);
    }

    let cef_dir = std::env::var_os("ALTHAR_CEF_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(PathBuf::from))
                .unwrap_or_default()
        });
    let cache = std::env::var_os("ALTHAR_WEB_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("althar-web-cache"));
    let _ = std::fs::create_dir_all(&cache);
    let exe = std::env::current_exe().unwrap_or_default();
    let path = |p: &std::path::Path| CefString::from(p.to_string_lossy().as_ref());
    let settings = Settings {
        windowless_rendering_enabled: 1,
        no_sandbox: 1,
        multi_threaded_message_loop: 0,
        external_message_pump: 0,
        command_line_args_disabled: 0,
        browser_subprocess_path: path(&exe),
        root_cache_path: path(&cache),
        resources_dir_path: path(&cef_dir),
        locales_dir_path: path(&cef_dir.join("locales")),
        log_severity: LogSeverity::ERROR,
        log_file: path(&cache.join("cef.log")),
        background_color: 0xffff_ffff,
        ..Default::default()
    };
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    ) != 1
    {
        eprintln!("althar-web-helper: CEF didn't start");
        std::process::exit(2);
    }
    schemes::serve();
    pages::set_cache(cache);
    say(&FromHelper::Ready {
        version: althar_web::install::CEF_VERSION.to_owned(),
    });

    // The window's lines, read on a thread of their own and handed to CEF's UI thread, where every page lives.
    std::thread::spawn(|| {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            match protocol::read::<ToHelper>(&line) {
                Ok(message) => pages::post(message),
                Err(why) => eprintln!("althar-web-helper: a line it can't read: {why}"),
            }
        }
        // The window went: nothing is left to draw for.
        pages::post(ToHelper::Quit);
    });

    run_message_loop();
    shutdown();
}
