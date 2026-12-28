//! The program as the app runs it: its end of a socket pair on fd 3, the profile in its environment, and the messages of
//! apps/desktop/src/runtime/runtime.ts on the pipe's control channel, in the same words and order.

#![cfg(unix)]

use std::io::{Read, Write};
use std::mem::ManuallyDrop;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use althar_record::{Options, Store};
use althar_wire::wire;
use serde_json::{Value, json};
use tempfile::TempDir;

const PROGRAM: &str = env!("CARGO_BIN_EXE_althar-runtime");

struct App {
    child: Child,
    pipe: UnixStream,
}

/// The program started on `profile`, as the app starts it.
fn start(profile: &Path) -> App {
    let (pipe, theirs) = UnixStream::pair().unwrap();
    pipe.set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut command = Command::new(PROGRAM);
    command
        .env("ALTHAR_PARENT", "pipe")
        .env("ALTHAR_PROFILE", profile)
        .env("ALTHAR_WORKTREES", profile.join("worktrees"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let fd = theirs.as_raw_fd();
    // SAFETY: between fork and exec it only duplicates a descriptor, which is safe to do there; `theirs` is open until
    // after the spawn, and a copy made by `dup2` isn't closed as the program starts.
    unsafe {
        command.pre_exec(move || {
            let theirs = BorrowedFd::borrow_raw(fd);
            if fd == 3 {
                // Its own number: only what closes it on exec is taken off.
                rustix::io::fcntl_setfd(theirs, rustix::io::FdFlags::empty())?;
                return Ok(());
            }
            let mut third = ManuallyDrop::new(OwnedFd::from_raw_fd(3));
            rustix::io::dup2(theirs, &mut third)?;
            Ok(())
        });
    }
    let child = command.spawn().unwrap();
    App { child, pipe }
}

impl App {
    fn post(&mut self, id: u32, message: Value) {
        let body = wire::encode_json(&message).unwrap();
        self.pipe.write_all(&id.to_be_bytes()).unwrap();
        self.pipe
            .write_all(&(body.len() as u32).to_be_bytes())
            .unwrap();
        self.pipe.write_all(&body).unwrap();
    }

    /// The next message on the control channel.
    fn said(&mut self) -> Value {
        let mut four = [0; 4];
        self.pipe.read_exact(&mut four).unwrap();
        assert_eq!(u32::from_be_bytes(four), 0);
        self.pipe.read_exact(&mut four).unwrap();
        let mut body = vec![0; u32::from_be_bytes(four) as usize];
        self.pipe.read_exact(&mut body).unwrap();
        wire::decode_json(&body).unwrap()
    }

    /// What it says as any start begins.
    fn begins(&mut self) {
        for stage in ["device", "data"] {
            assert_eq!(
                self.said(),
                json!({ "type": "startup-stage", "stage": stage })
            );
        }
    }

    fn ready(&mut self) {
        self.begins();
        assert_eq!(self.said(), json!({ "type": "runtime-ready" }));
        assert_eq!(self.said(), json!({ "type": "listening", "ports": [] }));
    }

    /// How it exited, within a few seconds, and what it wrote.
    fn ended(mut self) -> (Option<i32>, String, String) {
        let began = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            if began.elapsed() > Duration::from_secs(10) {
                self.child.kill().unwrap();
                panic!("It didn't stop");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let output = self.child.wait_with_output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
        (
            output.status.code(),
            text(&output.stdout),
            text(&output.stderr),
        )
    }
}

/// A profile a runtime has opened: its store, and who the workspace is.
fn profile() -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let database = folder.path().join("althar.sqlite");
    drop(Store::open(Options::file(&database)).unwrap());
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "INSERT INTO actors (id, kind, display_name, agent_id, created_at) VALUES
               ('act_11111111111111111111111111111111', 'person', 'You', NULL, '2026-11-01T10:00:00.000Z'),
               ('act_22222222222222222222222222222222', 'system', 'Althar', NULL, '2026-11-01T10:00:00.000Z'),
               ('act_33333333333333333333333333333333', 'agent', 'Coordinator', 'coordinator', '2026-11-01T10:00:00.000Z');
             INSERT INTO devices (id, name, created_at) VALUES ('dev_11111111111111111111111111111111', 'Test Mac', '2026-11-01T10:00:00.000Z');
             INSERT INTO runtime_workspaces (singleton, id, device_id, person_id, created_at)
               VALUES (1, 'home_11111111111111111111111111111111', 'dev_11111111111111111111111111111111', 'act_11111111111111111111111111111111', '2026-11-01T10:00:00.000Z');",
        )
        .unwrap();
    folder
}

#[test]
fn serves_until_it_is_told_to_stop() {
    let profile = profile();
    let mut app = start(profile.path());
    app.ready();
    // Asked for a report and before a quit, it says what it can't tell, and that nothing of its own is kept.
    app.post(0, json!({ "type": "work", "requestId": "w" }));
    assert_eq!(
        app.said(),
        json!({ "type": "work", "requestId": "w", "error": "Althar’s new runtime doesn’t say this yet." })
    );
    app.post(0, json!({ "type": "own-skills", "requestId": "s" }));
    assert_eq!(
        app.said(),
        json!({ "type": "own-skills", "requestId": "s", "value": [] })
    );
    // A window open as it stops holds nothing up.
    app.post(0, json!({ "type": "open-window", "c": 5 }));
    app.post(0, json!({ "type": "shutdown" }));
    let (code, log, errors) = app.ended();
    assert_eq!((code, errors.as_str()), (Some(0), ""));
    let lines: Vec<&str> = log.lines().collect();
    // Between the first and the last, the store's own stages.
    let own = [lines[0], lines[lines.len() - 2], lines[lines.len() - 1]];
    for (line, begins) in own.iter().zip([
        "level=INFO message=Startup stage=runtime-entry elapsed_ms=",
        "level=INFO message=\"Runtime ready\" version=0.0.0 pid=",
        "level=INFO message=\"Runtime stopping\"",
    ]) {
        assert!(line.starts_with(begins), "{log}");
    }
}

#[test]
fn stops_as_its_app_goes() {
    let profile = profile();
    let mut app = start(profile.path());
    app.ready();
    app.pipe.shutdown(std::net::Shutdown::Both).unwrap();
    assert_eq!(app.ended().0, Some(0));
    // The profile is let go of: the next runtime has it.
    let mut next = start(profile.path());
    next.ready();
}

#[test]
fn says_the_profile_is_in_use_and_waits_to_be_told_to_stop() {
    let profile = profile();
    let mut first = start(profile.path());
    first.ready();
    let mut second = start(profile.path());
    second.begins();
    assert_eq!(
        second.said(),
        json!({ "type": "profile-in-use", "reason": "Another copy of Althar is using this profile." })
    );
    second.post(0, json!({ "type": "names", "requestId": "n" }));
    assert_eq!(
        second.said(),
        json!({ "type": "names", "requestId": "n", "error": "The store isn’t open." })
    );
    second.post(0, json!({ "type": "shutdown" }));
    assert_eq!(second.ended().0, Some(0));
    first.post(0, json!({ "type": "shutdown" }));
    assert_eq!(first.ended().0, Some(0));
}

#[test]
fn says_a_store_is_newer_than_it_knows() {
    let profile = profile();
    let opened_by = profile.path().join("opened-by.json");
    std::fs::write(opened_by, "{\"version\":\"9.1.0\"}\n").unwrap();
    let database = profile.path().join("althar.sqlite");
    rusqlite::Connection::open(database)
        .unwrap()
        .execute(
            "INSERT INTO schema_migrations (migration_id, name) VALUES (9999, 'later')",
            [],
        )
        .unwrap();
    let mut app = start(profile.path());
    app.begins();
    let said = app.said();
    assert_eq!(said["type"], "store-failed");
    assert_eq!(said["stopped"], "newer");
    assert_eq!(said["backup"], Value::Null);
    assert_eq!(said["version"], "9.1.0");
    let reason = said["reason"].as_str().unwrap();
    let begins = "The store is at migration 9999, and this Althar knows ";
    assert!(reason.starts_with(begins), "{reason}");
}

#[test]
fn refuses_a_profile_nothing_opened_and_a_start_that_isnt_the_apps() {
    let empty = tempfile::tempdir().unwrap();
    let mut app = start(empty.path());
    app.begins();
    let (code, _, errors) = app.ended();
    assert_eq!(code, Some(1));
    let begins = "Nothing of Althar's is kept in ";
    assert!(errors.starts_with(begins), "{errors}");
    assert!(!empty.path().join("althar.sqlite").exists());

    let output = Command::new(PROGRAM)
        .env_remove("ALTHAR_PARENT")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "Not started by Electron or the native app: no parent to serve\n"
    );
}
