//! The runtime's host with a stand-in for the runtime, on every platform the app ships on: a script on real Node that
//! speaks the pipe as the runtime does (apps/desktop/src/runtime/parent/channels.ts), so the host's own part is held
//! where the real runtime isn't built: the launch with the pipe on fd 3, a window's stream each way while the host
//! waits to hear the runtime, its outputs in runtime.log, a crash survived with the next runtime told how things
//! stand, and a clean stop with its exit code. It needs Node on the PATH, or `ALTHAR_NODE`.

use std::fs;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use althar_shell::runtime::frames::{read_frame, write_frame};
use althar_shell::runtime::{
    AfterExit, FromRuntime, Runtime, RuntimeEvent, RuntimeOptions, Stopped, Stream, ToRuntime,
};

/// How long anything here waits for the stand-in: Node starts in well under it, on a busy runner too.
const WAIT: Duration = Duration::from_secs(60);

/// The runtime's part of the pipe, and no more: `[0]` to a window as it opens, a window's frames said back to it, the
/// last language it was told for a window that asks, an exit with a code of its own when a window says to crash, and
/// a clean one when the app says to stop.
const STAND_IN: &str = r#"
const { Socket } = require('net')
const socket = new Socket({ fd: 3, readable: true, writable: true, allowHalfOpen: false })
const send = (c, body) => {
  const head = Buffer.alloc(8)
  head.writeUInt32BE(c, 0)
  head.writeUInt32BE(body.length, 4)
  socket.write(Buffer.concat([head, body]))
}
// A control message as the wire says it (packages/contracts' encodeWire), for one whose fields are strings and numbers.
const say = (message) =>
  send(0, Buffer.from(JSON.stringify({ version: 1, data: { type: 'object', value: Object.entries(message) } })))
let locale = 'none'
let held = Buffer.alloc(0)
socket.on('data', (data) => {
  held = Buffer.concat([held, data])
  while (held.length >= 8 && held.length >= 8 + held.readUInt32BE(4)) {
    const c = held.readUInt32BE(0)
    const body = held.subarray(8, 8 + held.readUInt32BE(4))
    held = held.subarray(8 + body.length)
    if (c !== 0) {
      const text = body.length < 16 ? body.toString() : ''
      if (text === 'crash') process.exit(9)
      send(c, text === 'locale?' ? Buffer.from(locale) : body)
      continue
    }
    const said = Object.fromEntries(JSON.parse(body.toString()).data.value)
    if (said.type === 'open-window') send(said.c, Buffer.from('[0]'))
    if (said.type === 'language') locale = said.locale
    if (said.type === 'shutdown') process.exit(0)
  }
})
// The pipe closing is the app gone.
socket.on('close', () => process.exit(3))
socket.on('error', () => process.exit(3))
console.log('the stand-in is up')
console.error('and says so twice')
say({ type: 'runtime-ready' })
"#;

fn options(root: &Path) -> RuntimeOptions {
    RuntimeOptions {
        node: None,
        bundle: Some(root.join("runtime.js")),
        program: None,
        profile: root.join("profile"),
        worktrees: root.join("worktrees"),
        chosen_worktrees: None,
        logs: root.join("logs"),
        compile_cache: root.join("compile-cache"),
        app_version: "0.12.0".into(),
        locale: "en".into(),
        language: None,
        accounts: false,
        env: Vec::new(),
    }
}

/// The next event that `matches`, waiting at most [`WAIT`]; the rest pass.
fn next(events: &Receiver<RuntimeEvent>, matches: impl Fn(&RuntimeEvent) -> bool) -> RuntimeEvent {
    let by = Instant::now() + WAIT;
    loop {
        let left = by.saturating_duration_since(Instant::now());
        let event = events
            .recv_timeout(left)
            .unwrap_or_else(|_| panic!("no such event within {WAIT:?}"));
        if matches(&event) {
            return event;
        }
    }
}

/// A window's connection, from the server's ready: a read that waits too long fails the test rather than hanging it.
fn window(runtime: &Runtime) -> Stream {
    let mut stream = runtime.connect_window().expect("a window connects");
    stream.set_read_timeout(Some(WAIT)).unwrap();
    assert_eq!(
        read_frame(&mut stream).unwrap().as_deref(),
        Some(&b"[0]"[..]),
        "the server's ready comes first"
    );
    stream
}

/// What a window hears back for what it sent.
fn asked(stream: &mut Stream, body: &[u8]) -> Vec<u8> {
    write_frame(stream, body).unwrap();
    read_frame(stream).unwrap().expect("a frame back")
}

/// Waits for a line of runtime.log that holds each of `holds`.
fn logged(root: &Path, holds: &[&str]) -> String {
    let by = Instant::now() + WAIT;
    loop {
        let log = fs::read_to_string(root.join("logs/runtime.log")).unwrap_or_default();
        if let Some(line) = log
            .lines()
            .find(|line| holds.iter().all(|part| line.contains(part)))
        {
            return line.to_owned();
        }
        assert!(
            Instant::now() < by,
            "no line holding {holds:?} in runtime.log:\n{log}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn hosts_a_stand_in_for_the_runtime_over_the_one_pipe_through_a_crash_to_a_clean_stop() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().to_owned();
    fs::write(root.join("runtime.js"), STAND_IN).unwrap();
    let (runtime, events) = {
        let root = root.clone();
        Runtime::start(move || options(&root)).expect("the runtime starts: is Node on the PATH?")
    };
    let RuntimeEvent::Started { launch: 1, pid } = next(&events, |event| {
        matches!(event, RuntimeEvent::Started { .. })
    }) else {
        panic!("the first launch starts first");
    };
    assert_eq!(runtime.pid(), Some(pid));
    next(&events, |event| {
        matches!(event, RuntimeEvent::Said(FromRuntime::RuntimeReady))
    });
    // Its stdout and its stderr are kept, a line each.
    logged(&root, &["the stand-in is up"]);
    logged(&root, &["stderr", "and says so twice"]);

    // How things stand, which every launch hears.
    assert!(runtime.post(ToRuntime::Language {
        locale: "fr".into()
    }));

    // A window's frames go each way while the host waits to hear the runtime, small and far larger than the pipe
    // holds at once; two windows keep to their own.
    let mut first = window(&runtime);
    let mut second = window(&runtime);
    assert_eq!(asked(&mut first, b"locale?"), b"fr");
    let large: Vec<u8> = (0..4 * 1024 * 1024).map(|at| (at % 251) as u8).collect();
    assert_eq!(asked(&mut second, &large), large);
    assert_eq!(
        asked(&mut first, br#"{"to":"the first"}"#),
        br#"{"to":"the first"}"#
    );

    // A crash: its code is heard, every window's stream ends, and a runtime starts again, told the language again.
    write_frame(&mut first, b"crash").unwrap();
    let RuntimeEvent::Exited {
        launch,
        code,
        next: after,
    } = next(&events, |event| {
        matches!(event, RuntimeEvent::Exited { .. })
    })
    else {
        unreachable!()
    };
    assert_eq!((launch, code, after), (1, Some(9), AfterExit::Restart));
    for ended in [&mut first, &mut second] {
        assert!(
            !matches!(read_frame(ended), Ok(Some(_))),
            "a window's stream ends as its runtime does"
        );
    }
    let RuntimeEvent::Started {
        launch: 2,
        pid: next_pid,
    } = next(&events, |event| {
        matches!(event, RuntimeEvent::Started { .. })
    })
    else {
        panic!("a second launch follows the crash");
    };
    assert_ne!(next_pid, pid);
    let mut again = window(&runtime);
    assert_eq!(asked(&mut again, b"locale?"), b"fr");

    // Asked to stop, it stops itself, and its code says so.
    assert_eq!(
        runtime.shutdown(),
        Some(Stopped {
            code: Some(0),
            killed: false
        })
    );
    assert!(
        !matches!(read_frame(&mut again), Ok(Some(_))),
        "a window's stream ends as the runtime stops"
    );
    let RuntimeEvent::Exited {
        launch,
        code,
        next: after,
    } = next(&events, |event| {
        matches!(event, RuntimeEvent::Exited { .. })
    })
    else {
        unreachable!()
    };
    assert_eq!((launch, code, after), (2, Some(0), AfterExit::Stay));
    logged(
        &root,
        &["The runtime exited", "code=Some(0)", "killed=false"],
    );
}

/// The stand-in, whose first launch finds the profile held, and then does as `then` says.
fn held_at_first(then: &str) -> String {
    let ready = "say({ type: 'runtime-ready' })\n";
    assert!(STAND_IN.ends_with(ready));
    let rest = STAND_IN.strip_suffix(ready).unwrap();
    format!(
        "{rest}const {{ existsSync, writeFileSync }} = require('fs')
const told = __dirname + '/told'
if (existsSync(told)) {ready}else {{
  writeFileSync(told, '')
  say({{ type: 'profile-in-use', reason: 'held' }})
  {then}
}}
"
    )
}

#[test]
fn tries_a_profile_in_use_again_though_the_runtime_that_found_it_so_has_gone() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().to_owned();
    fs::write(
        root.join("runtime.js"),
        held_at_first("setTimeout(() => process.exit(0), 50)"),
    )
    .unwrap();
    let (runtime, events) = Runtime::start(move || options(&root)).unwrap();
    next(&events, |event| {
        matches!(event, RuntimeEvent::Said(FromRuntime::ProfileInUse { .. }))
    });
    next(&events, |event| {
        matches!(
            event,
            RuntimeEvent::Exited {
                launch: 1,
                next: AfterExit::Stay,
                ..
            }
        )
    });
    runtime.try_again();
    next(&events, |event| {
        matches!(event, RuntimeEvent::Started { launch: 2, .. })
    });
    next(&events, |event| {
        matches!(event, RuntimeEvent::Said(FromRuntime::RuntimeReady))
    });
    window(&runtime);
}

#[test]
fn waits_for_the_runtime_an_althar_that_was_killed_left_stopping() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().to_owned();
    fs::write(root.join("runtime.js"), held_at_first("")).unwrap();
    // This test's own process stands for that runtime: it runs.
    fs::create_dir_all(root.join("profile")).unwrap();
    fs::write(
        root.join("profile/runtime.pid"),
        std::process::id().to_string(),
    )
    .unwrap();
    let (runtime, events) = {
        let root = root.clone();
        Runtime::start(move || options(&root)).unwrap()
    };
    let said = next(&events, |event| {
        matches!(
            event,
            RuntimeEvent::Said(FromRuntime::ProfileInUse { .. } | FromRuntime::RuntimeReady)
        )
    });
    assert!(matches!(
        said,
        RuntimeEvent::Said(FromRuntime::RuntimeReady)
    ));
    let kept = fs::read_to_string(root.join("profile/runtime.pid")).unwrap();
    assert_eq!(kept.parse().ok(), runtime.pid());
}
