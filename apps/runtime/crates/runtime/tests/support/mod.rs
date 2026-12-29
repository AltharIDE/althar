//! The app's end of the pipe, for the tests that run the program, and a profile to run it on.

#![allow(dead_code)]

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

pub const PROGRAM: &str = env!("CARGO_BIN_EXE_althar-runtime");

pub struct App {
    child: Child,
    pub pipe: UnixStream,
}

/// The program started on `profile`, as the app starts it.
pub fn start(profile: &Path) -> App {
    start_with(profile, &[])
}

/// The program started on `profile` with more in its environment.
pub fn start_with(profile: &Path, environment: &[(&str, &str)]) -> App {
    let (pipe, theirs) = UnixStream::pair().unwrap();
    pipe.set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut command = Command::new(PROGRAM);
    command
        .env("ALTHAR_PARENT", "pipe")
        .env("ALTHAR_PROFILE", profile)
        .env("ALTHAR_WORKTREES", profile.join("worktrees"))
        .envs(environment.iter().copied())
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
    pub fn post(&mut self, id: u32, message: Value) {
        let body = wire::encode_json(&message).unwrap();
        self.pipe.write_all(&id.to_be_bytes()).unwrap();
        self.pipe
            .write_all(&(body.len() as u32).to_be_bytes())
            .unwrap();
        self.pipe.write_all(&body).unwrap();
    }

    /// The next message on the control channel.
    pub fn said(&mut self) -> Value {
        let (id, message) = self.next();
        assert_eq!(id, 0);
        message
    }

    /// The next message, and the connection it is on.
    pub fn next(&mut self) -> (u32, Value) {
        let mut four = [0; 4];
        self.pipe.read_exact(&mut four).unwrap();
        let id = u32::from_be_bytes(four);
        self.pipe.read_exact(&mut four).unwrap();
        let mut body = vec![0; u32::from_be_bytes(four) as usize];
        self.pipe.read_exact(&mut body).unwrap();
        (id, wire::decode_json(&body).unwrap())
    }

    /// What it says as any start begins.
    pub fn begins(&mut self) {
        for stage in ["device", "data"] {
            assert_eq!(
                self.said(),
                json!({ "type": "startup-stage", "stage": stage })
            );
        }
    }

    pub fn ready(&mut self) {
        self.begins();
        assert_eq!(self.said(), json!({ "type": "runtime-ready" }));
        // The one its agents' tools are on, the computer's to give.
        let listening = self.said();
        assert_eq!(listening["type"], "listening");
        let ports = listening["ports"].as_array().unwrap();
        assert!(
            matches!(&ports[..], [port] if port.as_u64().is_some_and(|port| port > 0)),
            "{listening}"
        );
    }

    /// How it exited, within a few seconds, and what it wrote.
    pub fn ended(mut self) -> (Option<i32>, String, String) {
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
pub fn profile() -> TempDir {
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

/// A profile's store, opened beside the runtime or after it.
pub fn store(profile: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(profile.join("althar.sqlite")).unwrap()
}
