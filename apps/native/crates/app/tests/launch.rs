//! The app itself, started as a person starts it, with Althar's real runtime: the built binary, its runtime started on
//! Node over the one pipe, its window opened and drawn, and what the window shows read from the runtime over that
//! pipe, then a clean quit. The app says each of these itself, through the driver a build with the tests' hooks
//! serves on its stdin (`ALTHAR_DRIVER=stdin`, hooks.rs), so nothing here is taken on trust: `ready` is answered only
//! once the window is connected to the runtime, its first screen has what it reads from it, and a frame is drawn.
//!
//! It needs a display (on Linux, `xvfb-run`), Node 24 on the PATH and apps/desktop's runtime bundle (`bunx vp build
//! --config vite.node.config.ts` in apps/desktop), so it runs only when asked:
//!
//! ```sh
//! xvfb-run -a cargo test --release -p althar-native --features test-hooks --test launch -- --ignored --nocapture
//! ```

#![cfg(feature = "test-hooks")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::Value;

/// How long the first screen may take: the runtime's start on a cold runner, and the app's own two minutes.
const READY: Duration = Duration::from_secs(150);
/// How long any other answer, and the app's quitting, may take.
const SOON: Duration = Duration::from_secs(45);

/// The app under test: its process, its driver, and where it keeps what it writes.
struct Launched {
    child: Child,
    stdin: ChildStdin,
    answers: Receiver<String>,
    home: PathBuf,
}

impl Launched {
    /// Ends the app and fails, saying why, with what the app and its runtime logged.
    fn fail(&mut self, why: &str) -> ! {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let tail = |path: PathBuf| {
            let said = fs::read_to_string(&path).unwrap_or_default();
            let lines: Vec<&str> = said.lines().collect();
            let from = lines.len().saturating_sub(40);
            format!("--- {}\n{}", path.display(), lines[from..].join("\n"))
        };
        panic!(
            "{why}\n{}\n{}\n{}",
            tail(self.home.join("app.log")),
            tail(self.home.join("profile/logs/main.log")),
            tail(self.home.join("profile/logs/runtime.log")),
        );
    }

    /// Says a command to the driver: its answer, which says it could, within `wait`.
    fn ask(&mut self, command: &str, wait: Duration) -> Value {
        if writeln!(self.stdin, "{command}")
            .and_then(|_| self.stdin.flush())
            .is_err()
        {
            self.fail(&format!("the app took no `{command}`: it has gone"));
        }
        let by = Instant::now() + wait;
        loop {
            let line = match self
                .answers
                .recv_timeout(by.saturating_duration_since(Instant::now()))
            {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => self.fail(&format!(
                    "the app didn't answer `{command}` within {wait:?}"
                )),
                Err(RecvTimeoutError::Disconnected) => {
                    self.fail(&format!("the app went before it answered `{command}`"))
                }
            };
            // Anything else the app prints isn't the driver's.
            let Ok(answer) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if answer["ok"] != true {
                self.fail(&format!("the app couldn't `{command}`: {answer}"));
            }
            return answer;
        }
    }

    /// Waits for the app to go, with nothing wrong, its one runtime having stopped itself.
    fn goes_clean(&mut self) {
        let by = Instant::now() + SOON;
        let status = loop {
            match self.child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < by => std::thread::sleep(Duration::from_millis(50)),
                Ok(None) => self.fail(&format!("the app didn't quit within {SOON:?}")),
                Err(error) => self.fail(&format!("the app couldn't be waited on: {error}")),
            }
        };
        if !status.success() {
            self.fail(&format!("the app quit with {status}"));
        }
        let runtime =
            fs::read_to_string(self.home.join("profile/logs/runtime.log")).unwrap_or_default();
        for said in [
            "The runtime started: launch=1",
            "The runtime exited: code=Some(0) killed=false",
        ] {
            if !runtime.contains(said) {
                self.fail(&format!("runtime.log doesn't say `{said}`"));
            }
        }
        if runtime.contains("launch=2") {
            self.fail("the runtime started more than once");
        }
    }
}

/// Starts the app on a home of the test's own, as the end-to-end specs start it (apps/desktop/e2e/support.ts,
/// `appEnv`): its profile and its tasks' folders there, the scripted agents, and Quit unasked.
fn launch(home: &Path) -> Launched {
    launch_with(home, &[])
}

/// The same, with these in its environment besides.
fn launch_with(home: &Path, given: &[(&str, &str)]) -> Launched {
    let _ = fs::remove_dir_all(home);
    fs::create_dir_all(home).expect("a home for the app");
    let log = fs::File::create(home.join("app.log")).expect("the app's output");
    let mut command = Command::new(env!("CARGO_BIN_EXE_althar-native"));
    command
        .env("HOME", home)
        .env("ALTHAR_PROFILE", home.join("profile"))
        .env("ALTHAR_WORKTREES", home.join("worktrees"))
        .env("ALTHAR_CODE_HOME", home)
        .env("ALTHAR_FAKE_AGENTS", "1")
        .env("ALTHAR_QUIT_WITHOUT_ASKING", "1")
        .env("ALTHAR_FAKE_TRAY", "0")
        .env("ALTHAR_FAKE_SPEECH", "1")
        .env("ALTHAR_DRIVER", "stdin")
        .envs(given.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(log);
    if cfg!(windows) {
        command
            .env("USERPROFILE", home)
            .env("APPDATA", home.join("AppData").join("Roaming"));
    }
    let mut child = command.spawn().expect("the app starts");
    let stdin = child.stdin.take().expect("the app's stdin");
    let stdout = child.stdout.take().expect("the app's stdout");
    let (said, answers) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if said.send(line).is_err() {
                break;
            }
        }
    });
    Launched {
        child,
        stdin,
        answers,
        home: home.to_owned(),
    }
}

#[test]
#[ignore = "starts the built app with the real runtime: needs a display, Node 24 and apps/desktop's runtime bundle"]
fn starts_its_runtime_draws_its_window_from_what_the_runtime_answers_and_quits_clean() {
    let home = std::env::temp_dir().join(format!("althar-native-launch-{}", std::process::id()));
    let mut app = launch(&home);

    // The first screen shows as itself, drawn: the window is connected to the runtime, and has what it read from it.
    let ready = app.ask("ready", READY);
    if ready["connected"] != true || ready["shown"].is_null() || ready["standing"].is_null() {
        app.fail(&format!(
            "the window isn't on this computer's workspace: {ready}"
        ));
    }
    println!("ready: {ready}");

    // The window is there, with a size, and a frame drawn for it has parts and lines of text.
    let window = app.ask("window", SOON);
    let (width, height) = (
        window["width"].as_f64().unwrap_or_default(),
        window["height"].as_f64().unwrap_or_default(),
    );
    if width < 100.0 || height < 100.0 {
        app.fail(&format!("the window has no size to speak of: {window}"));
    }
    let tree = app.ask("tree", SOON);
    let count = |name: &str| tree[name].as_array().map(Vec::len).unwrap_or_default();
    let (parts, lines) = (count("elements"), count("texts"));
    if parts == 0 || lines == 0 {
        app.fail(&format!(
            "the frame drawn shows nothing: {parts} part(s), {lines} line(s) of text"
        ));
    }
    println!("window {width}x{height}: {parts} part(s), {lines} line(s) of text drawn");

    // Its picture, as a report goes with it: the window's own pixels. A runner's X server has nothing compositing it, and
    // there it is left out.
    let taken = app.ask("picture", SOON);
    println!("picture: {taken}");
    if cfg!(not(target_os = "linux")) {
        let of = |name: &str| taken["picture"][name].as_f64().unwrap_or_default();
        if of("width") < width || of("height") < height || of("colours") < 16.0 {
            app.fail(&format!("the window's picture isn't of it: {taken}"));
        }
    }

    // What is said is written down by the app's speech process, on the Node it ships: the tests' own microphone and words.
    let dictated = app.ask("dictate 500", SOON);
    if dictated["words"] != "Also check the webhook retry path."
        || dictated["loudest"].as_f64().unwrap_or_default() < 0.15
    {
        app.fail(&format!("dictation wrote nothing down: {dictated}"));
    }
    println!("dictated: {dictated}");

    // Quit, as the menu's: the runtime is asked to stop, stops itself, and the app goes with nothing wrong.
    app.ask("quit", SOON);
    app.goes_clean();
    let _ = fs::remove_dir_all(&home);
}

/// The system asks Althar to end while it may have work under way: a Mac's Dock or logout, Windows' sign-out. It waits
/// for the person, who is asked. Cancelled, Althar goes on, and the system is told so, or the next ask would never come;
/// asked again and answered yes, Althar stops its runtime and goes by itself. (Elsewhere no system asks: there it is the
/// menu's Quit, by the same steps.)
#[test]
#[ignore = "starts the built app with the real runtime: needs a display, Node 24 and apps/desktop's runtime bundle"]
fn waits_for_the_person_as_the_system_asks_it_to_end_and_goes_on_or_quits_as_they_say() {
    let home = std::env::temp_dir().join(format!("althar-native-asked-{}", std::process::id()));
    // It asks, and its runtime doesn't say what is at work, so there may be some.
    let given = [
        ("ALTHAR_QUIT_WITHOUT_ASKING", "0"),
        ("ALTHAR_QUIT_UNANSWERED", "1"),
    ];
    let mut app = launch_with(&home, &given);
    app.ask("ready", READY);

    let system = System::of(&mut app);
    system.asks_to_end(&mut app);
    app.shows("Quit Althar?", true);
    system.waits(&mut app, true);
    app.press("Cancel");
    app.shows("Quit Althar?", false);
    system.waits(&mut app, false);
    app.ask("window", SOON);

    system.asks_to_end(&mut app);
    app.shows("Quit Althar?", true);
    app.press("Quit anyway");
    app.goes_clean();
    let _ = fs::remove_dir_all(&home);
}

impl Launched {
    /// The part of the window that shows by this name.
    fn part(&mut self, label: &str) -> Option<Value> {
        let tree = self.ask("tree", SOON);
        (tree["elements"].as_array().into_iter().flatten())
            .find(|part| part["label"] == label && part["visible"] == true)
            .cloned()
    }

    /// Waits until a part by this name shows, or none does.
    fn shows(&mut self, label: &str, wanted: bool) {
        let by = Instant::now() + SOON;
        while self.part(label).is_some() != wanted {
            if Instant::now() > by {
                let shows = if wanted { "never shows" } else { "still shows" };
                self.fail(&format!("the window {shows} “{label}”"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Presses the part by this name, once nothing moves.
    fn press(&mut self, label: &str) {
        self.shows(label, true);
        self.ask("still", SOON);
        let Some(part) = self.part(label) else {
            self.fail(&format!("“{label}” went before it was pressed"));
        };
        let middle = |at: &str, size: &str| {
            let side = |name: &str| part["bounds"][name].as_f64().unwrap_or_default();
            side(at) + side(size) / 2.0
        };
        let at = format!("click {} {}", middle("x", "width"), middle("y", "height"));
        self.ask(&at, SOON);
    }
}

/// The system as it asks the app to end.
#[cfg(target_os = "macos")]
struct System;

#[cfg(target_os = "macos")]
impl System {
    fn of(_: &mut Launched) -> System {
        System
    }

    /// As the Dock's Quit and a logout: the quit Apple event, sent by AppKit's own call for it to this very process.
    fn asks_to_end(&self, app: &mut Launched) {
        let script = format!(
            "ObjC.import('AppKit'); $.NSRunningApplication.runningApplicationWithProcessIdentifier({}).terminate",
            app.child.id()
        );
        let said = Command::new("osascript")
            .args(["-l", "JavaScript", "-e", &script])
            .output()
            .expect("osascript runs");
        let answer = String::from_utf8_lossy(&said.stdout).trim().to_owned();
        if answer != "true" {
            let why = String::from_utf8_lossy(&said.stderr).into_owned();
            app.fail(&format!(
                "the system couldn't ask the app to end: {answer} {why}"
            ));
        }
    }

    /// AppKit says nothing of its waiting: that it asks again after a Cancel shows it was answered.
    fn waits(&self, _: &mut Launched, _: bool) {}
}

/// The window of the app's that Windows asks first, which answers for the whole of it.
#[cfg(windows)]
struct System(windows_sys::Win32::Foundation::HWND);

#[cfg(windows)]
impl System {
    fn of(app: &mut Launched) -> System {
        System(window_of(app, windows_sys::core::w!("Zed::PlatformWindow")))
    }

    fn asks_to_end(&self, app: &mut Launched) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            ENDSESSION_LOGOFF, SendMessageW, WM_QUERYENDSESSION,
        };
        // SAFETY: a window's handle, and a message with no pointers in it.
        let may_end =
            unsafe { SendMessageW(self.0, WM_QUERYENDSESSION, 0, ENDSESSION_LOGOFF as isize) };
        if may_end != 0 {
            app.fail("the app let the session end with work under way");
        }
    }

    /// Whether Windows has a reason to show for the app's holding the session's end.
    fn waits(&self, app: &mut Launched, wanted: bool) {
        use windows_sys::Win32::System::Shutdown::ShutdownBlockReasonQuery;

        let by = Instant::now() + SOON;
        loop {
            let (mut words, mut long) = ([0u16; 512], 512u32);
            // SAFETY: a window's handle, and a buffer as long as it is said to be.
            let held =
                unsafe { ShutdownBlockReasonQuery(self.0, words.as_mut_ptr(), &mut long) } != 0;
            if held == wanted {
                if held {
                    let reason = String::from_utf16_lossy(&words);
                    let reason = reason.trim_end_matches('\0').to_owned();
                    println!("Windows shows: {reason}");
                    if reason != "Quitting may stop work that is under way." {
                        app.fail(&format!("Windows would show another reason: {reason}"));
                    }
                }
                return;
            }
            if Instant::now() > by {
                app.fail(&format!("the session's end is held: {held}, not {wanted}"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
struct System;

#[cfg(not(any(target_os = "macos", windows)))]
impl System {
    fn of(_: &mut Launched) -> System {
        System
    }

    fn asks_to_end(&self, app: &mut Launched) {
        app.ask("quit", SOON);
    }

    fn waits(&self, _: &mut Launched, _: bool) {}
}

/// On a Mac, as the system asks with nothing at work: the app goes by itself, its runtime stopped.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "starts the built app with the real runtime: needs a display, Node 24 and apps/desktop's runtime bundle"]
fn quits_clean_as_a_mac_asks_it_to() {
    let home = std::env::temp_dir().join(format!("althar-native-dock-{}", std::process::id()));
    let mut app = launch(&home);
    app.ask("ready", READY);
    System::of(&mut app).asks_to_end(&mut app);
    app.goes_clean();
    let _ = fs::remove_dir_all(&home);
}

/// This app's own window that hears the session end, among any other Althar's.
#[cfg(windows)]
fn session_window(app: &mut Launched) -> windows_sys::Win32::Foundation::HWND {
    window_of(app, windows_sys::core::w!("AltharSession"))
}

/// This app's own top-level window of a class, among any other Althar's.
#[cfg(windows)]
fn window_of(
    app: &mut Launched,
    class: windows_sys::core::PCWSTR,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};

    let mut window = std::ptr::null_mut();
    loop {
        let mut process = 0;
        // SAFETY: the class's name is a literal of the caller's, and a window that has gone since is answered with 0.
        unsafe {
            window = FindWindowExW(std::ptr::null_mut(), window, class, std::ptr::null());
            if window.is_null() {
                app.fail("the app has no such window");
            }
            GetWindowThreadProcessId(window, &mut process);
        }
        if process == app.child.id() {
            return window;
        }
    }
}

/// Windows ending the session, as it tells every top-level window: the app stops its runtime and quits by itself,
/// before the system would end it.
#[cfg(windows)]
#[test]
#[ignore = "starts the built app with the real runtime: needs a display, Node 24 and apps/desktop's runtime bundle"]
fn quits_clean_as_windows_ends_the_session() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, SendMessageW, WM_ENDSESSION, WM_QUERYENDSESSION,
    };

    let home = std::env::temp_dir().join(format!("althar-native-session-{}", std::process::id()));
    let mut app = launch(&home);
    app.ask("ready", READY);
    let window = session_window(&mut app);
    // SAFETY: a window's handle, and messages with no pointers in them.
    let may_end = unsafe { SendMessageW(window, WM_QUERYENDSESSION, 0, 0) };
    if may_end != 1 {
        app.fail("the app wouldn't let the session end");
    }
    // SAFETY: as above; posted, as the window holds whoever tells it until the app has quit.
    unsafe { PostMessageW(window, WM_ENDSESSION, 1, 0) };
    app.goes_clean();
    let _ = fs::remove_dir_all(&home);
}

/// As `taskkill` and an installer ask: whichever window of the process they pick, this hidden one among them.
#[cfg(windows)]
#[test]
#[ignore = "starts the built app with the real runtime: needs a display, Node 24 and apps/desktop's runtime bundle"]
fn quits_clean_as_a_program_asks_its_hidden_window_to_close() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

    let home = std::env::temp_dir().join(format!("althar-native-closed-{}", std::process::id()));
    let mut app = launch(&home);
    app.ask("ready", READY);
    let window = session_window(&mut app);
    // SAFETY: a window's handle, and a message with no pointers in it.
    unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    app.goes_clean();
    let _ = fs::remove_dir_all(&home);
}
