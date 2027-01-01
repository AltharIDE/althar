//! The app's end of the pipe, for the tests that run the program, and a profile to run it on.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::mem::ManuallyDrop;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use althar_wire::{API_VERSION, wire};
use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "../../../store/tests/support/migrated.rs"]
mod migrated;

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
    drop(migrated::open(&database));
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

/// Asks calls as a window's connection does.
pub struct Window {
    app: App,
    asked: u64,
    /// What was answered, by the request, before anyone waited for it.
    answered: HashMap<String, Value>,
    /// What its streams gave, taken in as it waits for an answer.
    pub heard: Vec<Value>,
    /// What the runtime told the app beside its answers.
    pub told: Vec<Value>,
}

impl Window {
    /// The app's first window, on a runtime that is ready.
    pub fn open(app: App) -> Self {
        let mut window = Self::drawing(app);
        window.app.post(0, json!({ "type": "first-screen" }));
        window
    }

    /// The same, its first screen not shown yet.
    pub fn drawing(mut app: App) -> Self {
        app.post(0, json!({ "type": "open-window", "c": 1 }));
        Self {
            app,
            asked: 0,
            answered: HashMap::new(),
            heard: Vec::new(),
            told: Vec::new(),
        }
    }

    pub fn pid(&self) -> u32 {
        self.app.child.id()
    }

    /// Asks a call, its id for its answer; a command's is of its own.
    pub fn ask(&mut self, tag: &str, mut payload: Value) -> String {
        self.asked += 1;
        let id = self.asked;
        payload["commandId"] = format!("cmd_{id:032}").into();
        let headers = [["x-althar-api-version", &API_VERSION.to_string()]];
        let asked = json!([0, { "_tag": "Request", "id": id, "tag": tag, "payload": payload, "headers": headers }]);
        self.app.post(1, asked);
        id.to_string()
    }

    /// What one was answered: what it gives, or what its refusal says.
    pub fn answer(&mut self, id: &str) -> Result<Value, Value> {
        loop {
            if let Some(exit) = self.answered.remove(id) {
                return match exit["_tag"].as_str() {
                    Some("Success") => Ok(exit["value"].clone()),
                    _ => Err(exit["cause"][0]["error"].clone()),
                };
            }
            let (on, said) = self.app.next();
            if on == 0 {
                self.told.push(said);
                continue;
            }
            if on == 1 && said[1]["_tag"] == "Chunk" {
                let values = said[1]["values"].as_array().unwrap();
                self.heard.extend(values.iter().cloned());
                let took = json!([0, { "_tag": "Ack", "requestId": said[1]["requestId"] }]);
                self.app.post(1, took);
            }
            if on == 1 && said[1]["_tag"] == "Exit" {
                let of = &said[1]["requestId"];
                let of = of.as_str().map_or_else(|| of.to_string(), str::to_owned);
                self.answered.insert(of, said[1]["exit"].clone());
            }
        }
    }

    pub fn call(&mut self, tag: &str, payload: Value) -> Result<Value, Value> {
        let id = self.ask(tag, payload);
        self.answer(&id)
    }

    /// Tells the runtime what the app does.
    pub fn post(&mut self, message: Value) {
        self.app.post(0, message);
    }

    /// Asks the runtime what a harness does (`ALTHAR_TEST_CONTROL`), and waits until it is done.
    pub fn control(&mut self, mut ask: Value) {
        self.asked += 1;
        let id = self.asked.to_string();
        ask["type"] = "test".into();
        ask["requestId"] = id.as_str().into();
        self.app.post(0, ask);
        loop {
            let (on, said) = self.app.next();
            if on == 0 && said["type"] == "tested" && said["requestId"] == id.as_str() {
                assert!(said.get("error").is_none(), "{said}");
                return;
            }
            if on == 0 {
                self.told.push(said);
            }
        }
    }

    /// Tells the runtime to stop, and waits until it has.
    pub fn stop(mut self) {
        self.app.post(0, json!({ "type": "shutdown" }));
        assert_eq!(self.app.ended().0, Some(0));
    }

    /// Kills the runtime where it is, as a crash does.
    pub fn crash(mut self) {
        self.app.child.kill().unwrap();
        self.app.child.wait().unwrap();
    }
}

/// Waits until something is so, as what is started by the runtime takes its own time.
#[track_caller]
pub fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let began = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(began.elapsed() < Duration::from_secs(60), "never {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
