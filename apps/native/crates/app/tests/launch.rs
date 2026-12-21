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
}

/// Starts the app on a home of the test's own, as the end-to-end specs start it (apps/desktop/e2e/support.ts,
/// `appEnv`): its profile and its tasks' folders there, the scripted agents, and Quit unasked.
fn launch(home: &Path) -> Launched {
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
        .env("ALTHAR_DRIVER", "stdin")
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

    // Quit, as the menu's: the runtime is asked to stop, stops itself, and the app goes with nothing wrong.
    app.ask("quit", SOON);
    let by = Instant::now() + SOON;
    let status = loop {
        match app.child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < by => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => app.fail(&format!("the app didn't quit within {SOON:?}")),
            Err(error) => app.fail(&format!("the app couldn't be waited on: {error}")),
        }
    };
    if !status.success() {
        app.fail(&format!("the app quit with {status}"));
    }
    let runtime = fs::read_to_string(home.join("profile/logs/runtime.log")).unwrap_or_default();
    for said in [
        "The runtime started: launch=1",
        "The runtime exited: code=Some(0) killed=false",
    ] {
        if !runtime.contains(said) {
            app.fail(&format!("runtime.log doesn't say `{said}`"));
        }
    }
    if runtime.contains("launch=2") {
        app.fail("the runtime started more than once");
    }
    let _ = fs::remove_dir_all(&home);
}
