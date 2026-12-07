//! The binary as a deploy runs it: what its arguments ask, `--check` reading the configuration and every file it
//! names, and the signals that drain the node and then stop it.

mod common;

use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use common::*;
use serde_json::{Value, json};

const BINARY: &str = env!("CARGO_BIN_EXE_althar-relay");

/// The binary run to its end with `args`: its exit code, what it wrote and what it said was wrong.
fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(BINARY)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("{BINARY}: {error}"));
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The next log line that says `message`, read as the JSON line it is written as.
fn said(lines: &Receiver<String>, message: &str) -> Option<Value> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while let Ok(line) = lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        let entry: Value = serde_json::from_str(&line)
            .unwrap_or_else(|error| panic!("a JSON line: {error}: {line}"));
        if entry["message"] == message {
            return Some(entry);
        }
    }
    None
}

/// Sends the node `SIGTERM`, as its service manager does.
fn terminate(node: &Child) {
    let sent = Command::new("/bin/kill")
        .args(["-TERM", &node.id().to_string()])
        .status();
    assert!(sent.is_ok_and(|status| status.success()), "kill");
}

#[test]
fn says_its_version_and_usage_and_refuses_an_argument_it_doesnt_know() {
    let (code, out, _) = run(&["--version"]);
    assert_eq!(code, Some(0));
    assert_eq!(out, format!("althar-relay {}\n", env!("CARGO_PKG_VERSION")));
    let (code, out, _) = run(&["--help"]);
    assert_eq!(code, Some(0));
    assert!(out.starts_with("Usage: althar-relay"), "{out}");
    let (code, _, err) = run(&["--fly"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("unknown argument \"--fly\""), "{err}");
    // Without a configuration there's nothing to check or run.
    let (code, _, err) = run(&["--check"]);
    assert_eq!(code, Some(2));
    assert!(err.starts_with("Usage: althar-relay"), "{err}");
}

#[test]
fn checks_the_configuration_and_every_file_it_names_then_exits() {
    let world = World::new();
    let config = world.write("relay.toml", world.config_text(&NodeOptions::named("eu-1")));
    let config = path_of(&config);
    let (code, out, err) = run(&["--check", "--config", &config]);
    assert_eq!(code, Some(0), "{err}");
    assert!(
        out.contains("the configuration and every file it names are usable"),
        "{out}"
    );
    // A key the configuration names that isn't there stops the node before it binds anything.
    let _ = std::fs::remove_file(world.path("eu-1-link.key"));
    let (code, _, err) = run(&["--check", "--config", &config]);
    assert_eq!(code, Some(2));
    assert!(err.starts_with("althar-relay: "), "{err}");
    // So does a configuration that isn't there, named as it was given.
    let missing = path_of(&world.path("missing.toml"));
    let (code, _, err) = run(&["--config", &missing]);
    assert_eq!(code, Some(2));
    assert!(
        err.starts_with(&format!("althar-relay: {missing}: ")),
        "{err}"
    );
}

#[test]
fn a_signal_drains_the_node_and_a_second_stops_it_at_once() {
    let world = World::new();
    // JSON lines, as in production, and a grace period the test never waits out.
    let text = world
        .config_text(&NodeOptions::named("eu-1"))
        .replace("format = \"text\"", "format = \"json\"")
        .replace("level = \"debug\"", "level = \"info\"")
        .replace("grace_seconds = 1", "grace_seconds = 600");
    let config = world.write("relay.toml", text);
    let mut node = Command::new(BINARY)
        .args(["--config", &path_of(&config)])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("{BINARY}: {error}"));
    let Some(stdout) = node.stdout.take() else {
        panic!("the node's output");
    };
    let (send, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = send.send(line);
        }
    });
    let started = said(&lines, "relay node started");
    assert_eq!(
        started.map(|entry| entry["node"].clone()),
        Some(json!("eu-1"))
    );
    terminate(&node);
    let leaving = "leaving: readiness fails; still serving for the grace period";
    let left = said(&lines, leaving).is_some();
    if left {
        terminate(&node);
    }
    let stopped = said(&lines, "relay node stopped").is_some();
    if !stopped {
        let _ = node.kill();
    }
    let status = node.wait();
    assert!(left, "the first signal drains the node: {status:?}");
    assert!(stopped, "the second stops it");
    assert!(
        status.is_ok_and(|status| status.success()),
        "it exits cleanly"
    );
}
