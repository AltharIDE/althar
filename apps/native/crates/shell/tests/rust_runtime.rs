//! The runtime in Rust, started by the app's host as people will have it, on every platform the app ships on: ready over
//! the one pipe, which on Windows is a handle it finds among those it was started with, a window served, a crash
//! survived, asked what Quit would stop, and stopped cleanly. It needs the program, `ALTHAR_RUNTIME_PROGRAM`, built from
//! the repository's root for the tests' agents, so it runs only when asked:
//!
//! ```sh
//! cargo build -p althar-runtime --features althar-runtime/testing
//! ALTHAR_RUNTIME_PROGRAM=/path/to/althar-runtime cargo test -p althar-shell --test rust_runtime -- --ignored
//! ```

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use althar_shell::runtime::frames::{read_message, write_message};
use althar_shell::runtime::{
    AfterExit, FromRuntime, Runtime, RuntimeEvent, RuntimeOptions, Stopped, Stream, ToRuntime,
};
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(60);

fn options(root: &Path) -> RuntimeOptions {
    RuntimeOptions {
        node: None,
        bundle: None,
        program: std::env::var_os("ALTHAR_RUNTIME_PROGRAM").map(Into::into),
        profile: root.join("profile"),
        worktrees: root.join("worktrees"),
        chosen_worktrees: None,
        logs: root.join("logs"),
        compile_cache: root.join("compile-cache"),
        app_version: "0.12.0".into(),
        locale: "en".into(),
        language: None,
        accounts: false,
        env: vec![("ALTHAR_FAKE_AGENTS".into(), "1".into())],
    }
}

/// The next event that `matches`, waiting at most [`WAIT`]; the rest pass.
fn next(
    (events, root): (&Receiver<RuntimeEvent>, &Path),
    matches: impl Fn(&RuntimeEvent) -> bool,
) -> RuntimeEvent {
    let by = Instant::now() + WAIT;
    loop {
        let left = by.saturating_duration_since(Instant::now());
        let event = events.recv_timeout(left).unwrap_or_else(|_| {
            let log = std::fs::read_to_string(root.join("logs/runtime.log")).unwrap_or_default();
            panic!("no such event within {WAIT:?}; runtime.log:\n{log}")
        });
        if matches(&event) {
            return event;
        }
        println!("  event: {event:?}");
    }
}

/// Which connection the runtime takes a new window's for, asked over it once it says it is ready.
fn role_of(stream: &mut Stream) -> Value {
    stream.set_read_timeout(Some(WAIT)).unwrap();
    assert_eq!(read_message(stream).unwrap(), Some(json!([0])));
    let request = json!([0, {
        "_tag": "Request", "id": "1", "tag": "GetConnectionInfo", "payload": {},
        "headers": [["x-althar-api-version", "2"]],
    }]);
    write_message(stream, &request).unwrap();
    loop {
        let said = read_message(stream).unwrap().expect("an answer");
        if said[1]["_tag"] == "Exit" {
            return said[1]["exit"]["value"]["identity"]["role"].clone();
        }
    }
}

#[test]
#[ignore = "starts the runtime in Rust: needs ALTHAR_RUNTIME_PROGRAM"]
fn hosts_the_runtime_in_rust_through_a_crash_to_a_clean_stop() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().to_owned();
    let (runtime, events) = {
        let root = root.clone();
        Runtime::start(move || options(&root)).expect("the runtime starts")
    };
    let heard = (&events, root.as_path());
    let is_ready =
        |event: &RuntimeEvent| matches!(event, RuntimeEvent::Said(FromRuntime::RuntimeReady));
    next(heard, is_ready);
    assert!(runtime.post(ToRuntime::FirstScreen));
    let mut window = runtime.connect_window().expect("a window connects");
    assert_eq!(role_of(&mut window), "window");

    assert!(runtime.post(ToRuntime::Work {
        request_id: "work".into()
    }));
    next(
        heard,
        |event| matches!(event, RuntimeEvent::Said(FromRuntime::Work { answer, .. }) if answer.value.is_some()),
    );

    // Ended by force, as a crash ends it: its window's stream ends, and the next one is served on the same store.
    end_by_force(runtime.pid().expect("it runs"));
    next(heard, |event| {
        matches!(
            event,
            RuntimeEvent::Exited {
                launch: 1,
                next: AfterExit::Restart,
                ..
            }
        )
    });
    assert!(!matches!(read_message(&mut window), Ok(Some(_))));
    next(heard, is_ready);
    let mut again = runtime.connect_window().expect("a window connects again");
    assert_eq!(role_of(&mut again), "window");

    let stopped = Stopped {
        code: Some(0),
        killed: false,
    };
    assert_eq!(runtime.shutdown(), Some(stopped));
}

fn end_by_force(pid: u32) {
    let pid = pid.to_string();
    let (command, args) = if cfg!(windows) {
        ("taskkill", vec!["/F", "/PID", &pid])
    } else {
        ("kill", vec!["-9", &pid])
    };
    let ended = std::process::Command::new(command).args(args).status();
    assert!(ended.unwrap().success());
}
