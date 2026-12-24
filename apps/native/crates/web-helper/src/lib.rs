//! The web content helper (docs/plans/native.md, Webviews): CEF, windowless, in a process of its own that the window
//! starts as a page is about to open and stops a little after the last one closes ([`althar_web::lifetime`]). Its
//! frames go to the window over shared memory ([`althar_web::frames`]); what the window asks and what the helper
//! answers are lines on its stdin and stdout ([`althar_web::protocol`]). The same program is each of CEF's
//! subprocesses (renderer, GPU, utility), as `browser_subprocess_path` names it; on macOS, where the helper is in an
//! app bundle, Chromium starts each kind from a bundle beside it that holds a copy (`macos/bundles.sh`).
//!
//! It is given, in its environment: `ALTHAR_CEF_DIR`, where CEF was unpacked ([`althar_web::install`]), and
//! `ALTHAR_WEB_CACHE`, the root every page's profile goes under.
//!
//! Not here yet: a drag out of the page into another app, or the cursor's custom images.

#[cfg(target_os = "macos")]
mod application;
mod cef_page;
mod dragging;
mod pages;
mod sandbox;
mod schemes;

use std::ffi::c_void;
use std::fs::{File, TryLockError};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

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

/// Whether the helper says what Chromium tells it on its error stream, for finding a fault (`ALTHAR_WEB_DEBUG`, which
/// the live tests read too).
pub fn debugging() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ALTHAR_WEB_DEBUG").is_some())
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
                // Nor puts a box of the system's up for a fault of its own, as Chrome does: no one sees it behind Althar, and on
                // Windows every page waits for it to be answered.
                "noerrdialogs",
                "disable-component-update",
                // Chrome's own extensions, whose hidden pages each took a process and nothing here uses.
                "disable-component-extensions-with-background-pages",
                // A page in the background keeps its timers, as Electron's `backgroundThrottling: false` pages did.
                "disable-background-timer-throttling",
                "disable-renderer-backgrounding",
                // A page that didn't answer waits for the person to load it again, as Electron's does: Chrome loads it
                // again by itself, which took away the line saying so.
                "disable-auto-reload",
            ] {
                command_line.append_switch(Some(&CefString::from(switch)));
            }
            // No process is kept ready for a page that may come: the next one takes no longer to show. The network's stays
            // apart: in the browser's own, what a page kept wasn't cleared as it closed.
            let list = CefString::from("disable-features");
            let mut features = CefString::from(&command_line.switch_value(Some(&list))).to_string();
            if !features.is_empty() {
                features.push(',');
            }
            features.push_str("SpareRendererForSitePerProcess");
            // On Wayland Chromium takes a page's scale from the surface it is on, and a page drawn windowless has none: it
            // would be drawn at 1 and stretched. Without these it takes the one it is given.
            #[cfg(target_os = "linux")]
            features.push_str(",WaylandFractionalScaleV1,WaylandPerSurfaceScale");
            command_line.append_switch_with_value(Some(&list), Some(&CefString::from(features.as_str())));
            // Chromium's own camera and microphone, there on any machine, for a spec that asks a page for one.
            if std::env::var_os("ALTHAR_WEB_FAKE_MEDIA").is_some() {
                command_line.append_switch(Some(&CefString::from("use-fake-device-for-media-stream")));
            }
            // Chromium's platform on Linux: the session's own where it has one, so what a page copies is on the
            // system's clipboard and what another app copied pastes in (the headless platform keeps a clipboard of its
            // own); headless only where there is no display at all (a server, CI). Pages draw windowless either way.
            #[cfg(target_os = "linux")]
            command_line.append_switch_with_value(Some(&CefString::from("ozone-platform")), Some(&CefString::from(linux_platform())));
        }

        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            if let Some(registrar) = registrar {
                schemes::register(registrar);
            }
        }
    }
}

/// The port the specs ask for Chromium's debugging on, on this computer alone; none (0) where they ask for none.
#[cfg(feature = "test-hooks")]
fn debugging_port() -> std::os::raw::c_int {
    let asked = std::env::var("ALTHAR_WEB_DEVTOOLS_PORT").ok();
    asked.and_then(|port| port.parse().ok()).unwrap_or(0)
}

/// The Ozone platform for this session: Wayland's or X11's where the session has a display, else headless.
#[cfg(target_os = "linux")]
fn linux_platform() -> &'static str {
    let has = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    // The app names one where the session's own failed to start before (`althar_web::web`).
    if std::env::var("ALTHAR_WEB_PLATFORM").as_deref() == Ok("headless") {
        return "headless";
    }
    if has("WAYLAND_DISPLAY") {
        "wayland"
    } else if has("DISPLAY") {
        "x11"
    } else {
        "headless"
    }
}

/// How long a helper waits for the one before it, which has three seconds to keep its cookies (`pages::ENDS`) and is ended
/// by the app a second after, or, its app gone, ends itself ([`OUTLIVES`]): longer than either, or two would have the folder.
const OWNED_WITHIN: Duration = OUTLIVES.saturating_add(Duration::from_secs(2));

/// How long it then waits for what the last one started to let go of the cookies ([`left_open`]). Pages wait with it, and
/// open without them after.
const CLOSED_WITHIN: Duration = Duration::from_secs(5);

/// Makes `cache` this process's alone, once the helper that has it is gone: one started as the last ends, for a page opened
/// just then or by the app starting again. Chromium opens a cache in one process at a time, and a second on it would hand
/// its command line to the first and end, its pages never loading. None where it can't be had in time, or at all: Chromium
/// then has its own say.
fn own(cache: &Path, within: Duration) -> Option<File> {
    let file = File::create(cache.join("helper.lock")).ok()?;
    let deadline = Instant::now() + within;
    loop {
        match file.try_lock() {
            Ok(()) => {
                let deadline = Instant::now() + CLOSED_WITHIN;
                while left_open(cache) {
                    if Instant::now() >= deadline {
                        eprintln!("althar-web-helper: something still has a page's cookies open");
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                return Some(file);
            }
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(_) => return None,
        }
    }
}

/// Whether something still has a profile's cookies open: the process that does its requests outlives a helper ended hard for
/// a moment, and Windows then lets no other open them. The next helper's pages were signed out of everything for as long as
/// it ran, and kept nothing they were signed in to.
#[cfg(windows)]
fn left_open(cache: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let folders = std::fs::read_dir(cache).into_iter().flatten().flatten();
    folders.into_iter().any(|profile| {
        // Where Chromium keeps them, or did before its requests had a folder of their own.
        ["Cookies", "Network/Cookies"].iter().any(|cookies| {
            // Shared with nobody, so refused while anyone has it.
            let opened = File::options()
                .read(true)
                .share_mode(0)
                .open(profile.path().join(cookies));
            opened.is_err_and(|why| why.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
        })
    })
}

/// Elsewhere a file is anyone's to open, and its locks go with who had them.
#[cfg(not(windows))]
fn left_open(_: &Path) -> bool {
    false
}

/// Has the system write no dump of this process, nor of the pages' it starts, as one crashes. A dump holds what the page
/// did, and while a system's own handler takes one of a page's process, gigabytes of it reserved, the process isn't over:
/// for half a minute and more the page stood there, never said to be gone.
#[cfg(target_os = "linux")]
fn dumps_nothing() {
    // One byte and not none: Linux still gives a dump to a handler (`core_pattern`'s `|`) where the limit is 0, and takes
    // 1 to say it mustn't (fs/coredump.c).
    let least = libc::rlimit {
        rlim_cur: 1,
        rlim_max: 1,
    };
    // SAFETY: reads the struct it is given.
    if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &least) } != 0 {
        eprintln!(
            "althar-web-helper: a crash may be dumped: {}",
            std::io::Error::last_os_error()
        );
    }
}

/// Runs the helper, or whichever of CEF's processes this one was started as, and gives how it ended. `sandbox` is what
/// CEF's own starter program made on Windows for it to be shut in with ([`windows_starter`]); null everywhere else.
pub fn run(sandbox: *mut c_void) -> i32 {
    #[cfg(target_os = "linux")]
    dumps_nothing();
    let args = cef::args::Args::new();
    // On macOS CEF is a framework loaded by path, before any CEF call: the one the download unpacked
    // (`<data>/web/cef-…/Chromium Embedded Framework.framework`), in this process and each subprocess, which inherit
    // `ALTHAR_CEF_DIR`.
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let cef_dir = std::env::var_os("ALTHAR_CEF_DIR")
            .map(PathBuf::from)
            .unwrap_or_default();
        if let Err(why) = sandbox::enter(&cef_dir, args.as_main_args()) {
            eprintln!("althar-web-helper: a page's process couldn't be shut in its sandbox: {why}");
            return 2;
        }
        let framework =
            cef_dir.join("Chromium Embedded Framework.framework/Chromium Embedded Framework");
        let path = std::ffi::CString::new(framework.as_os_str().as_bytes()).unwrap_or_default();
        // SAFETY: a NUL-terminated path, read by CEF's loader during the call.
        if load_library(Some(unsafe { &*path.as_ptr() })) != 1 {
            eprintln!(
                "althar-web-helper: CEF's framework didn't load from {}",
                framework.display()
            );
            return 2;
        }
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let mut app = HelperApp::new();
    let code = execute_process(Some(args.as_main_args()), Some(&mut app), sandbox.cast());
    if code >= 0 {
        // One of CEF's subprocesses, done.
        return code;
    }
    // The browser process from here. On macOS CEF asks its application what a plain `NSApplication` can't answer.
    #[cfg(target_os = "macos")]
    application::share();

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
    // Held until this process is gone, whichever way it goes.
    std::mem::forget(own(&cache, OWNED_WITHIN));
    #[cfg(not(windows))]
    let exe = std::env::current_exe().unwrap_or_default();
    let sandboxed = sandbox::usable(&cef_dir, sandbox);
    #[cfg(target_os = "macos")]
    if sandboxed {
        sandbox::let_in(&cef_dir);
    }
    if !sandboxed {
        eprintln!(
            "althar-web-helper: this system gives Chromium no sandbox: pages run without one"
        );
    }
    let path = |p: &std::path::Path| CefString::from(p.to_string_lossy().as_ref());
    let settings = Settings {
        windowless_rendering_enabled: 1,
        no_sandbox: i32::from(!sandboxed),
        multi_threaded_message_loop: 0,
        external_message_pump: 0,
        command_line_args_disabled: 0,
        // Not on Windows, where it is this program unless said, and saying it has CEF go without its sandbox.
        #[cfg(not(windows))]
        browser_subprocess_path: path(&exe),
        #[cfg(target_os = "macos")]
        framework_dir_path: path(&cef_dir.join("Chromium Embedded Framework.framework")),
        // Each process opens it as it starts, from inside its sandbox, and stops where it can't: Althar's own bundle, which
        // it would be, is out of reach there ([`sandbox::let_in`]).
        #[cfg(target_os = "macos")]
        main_bundle_path: path(&cef_dir),
        root_cache_path: path(&cache),
        resources_dir_path: path(&cef_dir),
        locales_dir_path: path(&cef_dir.join("locales")),
        log_severity: LogSeverity::ERROR,
        log_file: path(&cache.join("cef.log")),
        background_color: 0xffff_ffff,
        #[cfg(feature = "test-hooks")]
        remote_debugging_port: debugging_port(),
        ..Default::default()
    };
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        sandbox.cast(),
    ) != 1
    {
        eprintln!("althar-web-helper: CEF didn't start");
        return 2;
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
        // Told so on CEF's thread, which a helper that hangs never hears; and whoever would end it from outside has gone.
        std::thread::sleep(OUTLIVES);
        if std::env::var_os("ALTHAR_WEB_STAYS").is_none() {
            eprintln!("althar-web-helper: it didn't end once its window had gone, and is ended");
            ends_at_once();
        }
    });

    run_message_loop();
    shutdown();
    0
}

/// How long a helper whose window went may take to end: its pages' cookies' three seconds (`pages::ENDS`), and as long again for
/// CEF to stop. One that hangs is kept for whoever looks into it by `ALTHAR_WEB_STAYS`.
const OUTLIVES: Duration = Duration::from_secs(10);

/// Ends this process with nothing run on the way out, where a thread that hangs may hold what that needs.
fn ends_at_once() -> ! {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn TerminateProcess(process: *mut std::ffi::c_void, code: u32) -> i32;
        }
        // SAFETY: this process's own handle, which needs no closing.
        unsafe { TerminateProcess(GetCurrentProcess(), 3) };
    }
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn _exit(code: i32) -> !;
        }
        // SAFETY: it takes a number and doesn't come back.
        unsafe { _exit(3) }
    }
    #[cfg(not(unix))]
    std::process::abort()
}

/// What CEF's starter program calls on Windows (`bootstrap.exe`, shipped as `althar-web-helper.exe` beside this library):
/// Chromium's sandbox there wants the program that starts its processes to have it built in, and only CEF's own can
/// (cef_sandbox_win.h).
#[cfg(windows)]
mod windows_starter {
    use std::ffi::c_void;

    /// # Safety
    /// Called by CEF's starter alone, with the sandbox it made, which outlives the call.
    #[unsafe(no_mangle)]
    #[allow(non_snake_case)]
    unsafe extern "C" fn RunWinMain(
        _instance: *mut c_void,
        _line: *mut u16,
        _show: i32,
        sandbox: *mut c_void,
        _version: *mut c_void,
    ) -> i32 {
        super::run(sandbox)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cache_is_one_helpers_at_a_time() {
        let cache = tempfile::tempdir().unwrap();
        let first = own(cache.path(), Duration::ZERO).expect("no one has it");
        assert!(own(cache.path(), Duration::from_millis(50)).is_none());
        let ends = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        assert!(own(cache.path(), Duration::from_secs(10)).is_some());
        ends.join().unwrap();
    }
}
