//! The binary as the runtime runs it, over its pipes, with shell scripts in the place of `xcrun` and `baguette` that keep
//! a simulator's state in files and write down what they were asked.
#![cfg(unix)]

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use serde_json::{Value, json};
use tempfile::TempDir;

const BINARY: &str = env!("CARGO_BIN_EXE_althar-device");

const XCRUN: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/asked"
set=$3
shift 3
state() { cat "$set/state" 2>/dev/null; }
case "$1 $2" in
  'list runtimes') echo '{"runtimes":[{"identifier":"ios-26","version":"26.5","platform":"iOS","isAvailable":true,"supportedDeviceTypes":[{"identifier":"phone-17","name":"iPhone 17 Pro"}]}]}' ;;
  'list devices') if [ -f "$set/name" ]; then echo "{\"devices\":{\"ios-26\":[{\"udid\":\"U1\",\"name\":\"$(cat "$set/name")\",\"state\":\"$(state)\"}]}}"; else echo '{"devices":{}}'; fi ;;
  create*) echo "$2" > "$set/name"; echo Shutdown > "$set/state"; echo U1 ;;
  bootstatus*) echo Booted > "$set/state" ;;
  shutdown*) [ "$(state)" = Booted ] || { echo 'current state: Shutdown' >&2; exit 149; }; echo Shutdown > "$set/state" ;;
  delete*) rm "$set/name" "$set/state" ;;
  install*) [ -d "$3" ] || { echo 'no such app' >&2; exit 1; } ;;
  io*) echo picture > "$4" ;;
esac
"#;

const BAGUETTE: &str = r#"#!/bin/sh
here=$(dirname "$0")
case "$1" in
  launch) echo '{"ok":true,"text":["1 to buy"]}' ;;
  input) while read -r line; do
      echo "$line" >> "$here/lines"
      case "$line" in
        *crash*) exit 1 ;;
        *nowhere*) echo '{"ok":false,"error":"no element","visible":["Add item"]}' ;;
        *) echo '{"ok":true,"text":["2 to buy"]}' ;;
      esac
    done ;;
esac
"#;

struct Running {
    folder: TempDir,
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

fn put(path: &Path, script: &str) {
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn begin(folder: &TempDir) -> Child {
    let path = format!(
        "{}:{}",
        folder.path().display(),
        std::env::var("PATH").unwrap()
    );
    Command::new(BINARY)
        .arg("--set")
        .arg(folder.path().join("set"))
        .env("PATH", path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

impl Running {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        put(&folder.path().join("xcrun"), XCRUN);
        put(&folder.path().join("baguette"), BAGUETTE);
        let mut child = begin(&folder);
        let (input, output) = (
            child.stdin.take(),
            BufReader::new(child.stdout.take().unwrap()),
        );
        Self {
            folder,
            child,
            input,
            output,
        }
    }

    fn ask(&mut self, line: &str) -> Value {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
        let mut answer = String::new();
        self.output.read_line(&mut answer).unwrap();
        serde_json::from_str(&answer).unwrap_or_else(|error| panic!("{error}: {answer}"))
    }

    fn kept(&self, file: &str) -> String {
        fs::read_to_string(self.folder.path().join(file)).unwrap_or_default()
    }
}

#[test]
fn a_task_gets_a_phone_uses_it_and_leaves_nothing_running() {
    let mut run = Running::new();
    let app = run.folder.path().join("Trial.app");
    fs::create_dir(&app).unwrap();
    let shot = run.folder.path().join("shot.png");

    assert_eq!(
        run.ask(r#"{"id":1,"call":"start","task":"t1"}"#),
        json!({ "id": 1, "ok": { "made": true } })
    );
    let install = json!({ "id": 2, "call": "install", "task": "t1", "app": app }).to_string();
    assert_eq!(run.ask(&install), json!({ "id": 2, "ok": {} }));
    let opened = run.ask(r#"{"id":3,"call":"open","task":"t1","app":"dev.althar.trial"}"#);
    assert_eq!(opened["ok"]["text"][0], "1 to buy");
    let tapped =
        run.ask(r#"{"id":4,"call":"act","task":"t1","act":{"do":"tap","name":"Add item"}}"#);
    assert_eq!(tapped["ok"]["text"][0], "2 to buy");
    let missed =
        run.ask(r#"{"id":5,"call":"act","task":"t1","act":{"do":"tap","name":"nowhere"}}"#);
    assert_eq!(missed["ok"]["visible"][0], "Add item");
    let picture = json!({ "id": 6, "call": "screenshot", "task": "t1", "to": shot }).to_string();
    assert_eq!(run.ask(&picture)["ok"]["to"], json!(shot));
    assert!(shot.exists());

    // Its asker goes, as Althar's end closes however it ends.
    drop(run.input.take());
    assert!(run.child.wait().unwrap().success());
    assert_eq!(run.kept("set/state"), "Shutdown\n");
    assert_eq!(run.kept("set/name"), "althar-t1\n");
    let set = format!("simctl --set {} ", run.folder.path().join("set").display());
    assert!(
        run.kept("asked").lines().all(|line| line.starts_with(&set)),
        "{}",
        run.kept("asked")
    );
}

#[test]
fn a_press_that_broke_baguette_is_not_made_twice() {
    let mut run = Running::new();
    run.ask(r#"{"id":1,"call":"start","task":"t1"}"#);
    let broke = run.ask(r#"{"id":2,"call":"act","task":"t1","act":{"do":"tap","name":"crash"}}"#);
    assert_eq!(broke["error"]["code"], "failed");
    assert_eq!(run.kept("lines").lines().count(), 1);
    let looked = run.ask(r#"{"id":3,"call":"act","task":"t1","act":{"do":"look"}}"#);
    assert_eq!(looked["ok"]["ok"], true);
}

#[test]
fn says_why_it_refuses() {
    let mut run = Running::new();
    let code = |answer: Value| (answer["id"].clone(), answer["error"]["code"].clone());
    assert_eq!(
        code(run.ask("not json")),
        (Value::Null, json!("unreadable"))
    );
    assert_eq!(
        code(run.ask(r#"{"id":2,"call":"start","task":"../up"}"#)),
        (json!(2), json!("unreadable"))
    );
    assert_eq!(
        code(run.ask(r#"{"id":3,"call":"open","task":"t1","app":"x"}"#)),
        (json!(3), json!("notRunning"))
    );
    run.ask(r#"{"id":4,"call":"start","task":"t1"}"#);
    let install = run.ask(r#"{"id":5,"call":"install","task":"t1","app":"/no/such.app"}"#);
    assert_eq!(install["error"]["message"], "xcrun failed: no such app");
    assert_eq!(
        run.ask(r#"{"id":6,"call":"remove","task":"t1"}"#)["ok"]["removed"],
        true
    );
    assert_eq!(run.kept("set/name"), "");
}

#[test]
fn a_second_one_on_the_same_simulators_is_refused() {
    let mut run = Running::new();
    run.ask(r#"{"id":1,"call":"start","task":"t1"}"#);
    let second = begin(&run.folder).wait_with_output().unwrap();
    assert!(!second.status.success());
    assert_eq!(run.kept("set/state"), "Booted\n");
}

#[test]
fn asks_for_what_it_needs_to_start() {
    let out = |args: &[&str]| Command::new(BINARY).args(args).output().unwrap();
    assert!(out(&["--version"]).status.success());
    for args in [
        &[][..],
        &["--set", "relative"],
        &["--set", "/tmp/x", "--cap", "0"],
        &["--set", "/tmp/x", "--what"],
    ] {
        assert_eq!(out(args).status.code(), Some(2), "{args:?}");
    }
}
