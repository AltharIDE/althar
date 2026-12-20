//! Althar's real runtime, hosted as the native app hosts it: started on Node with a profile of the test's own and the
//! fake agents, a window's connection opened over the one pipe, the API read through it, a crash survived, and a clean
//! stop. It needs Node 24 and apps/desktop's runtime bundle with the tests' hooks (`bunx vp build --config
//! vite.node.config.ts` in apps/desktop), so it runs only when asked:
//!
//! ```sh
//! ALTHAR_NODE=/path/to/node24 cargo test --release -p althar-shell --test runtime -- --ignored --nocapture
//! ```

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use althar_contract::{Client, ClientRole, Connection, Handshake};
use althar_shell::runtime::frames::{read_message, write_message};
use althar_shell::runtime::{
    AfterExit, FromRuntime, Runtime, RuntimeEvent, RuntimeOptions, ToRuntime,
};
use serde_json::{Value, json};

/// The API version the runtime serves, which every request says (`x-althar-api-version`).
const API_VERSION: &str = "2";

/// A window's connection, spoken to as Effect RPC's worker protocol has it: `[0, request]` out, `[1, response]` back.
/// No Hello: the pipe the shell opened it on is the app's alone, so the server's ready, `[0]`, comes first.
struct Window {
    stream: UnixStream,
    next: u64,
}

impl Window {
    fn open(stream: UnixStream) -> io::Result<Window> {
        stream.set_read_timeout(Some(Duration::from_secs(60)))?;
        let mut window = Window { stream, next: 1 };
        let ready = read_message(&mut window.stream)?;
        assert_eq!(ready, Some(json!([0])), "the server's ready comes first");
        Ok(window)
    }

    fn call(&mut self, tag: &str, payload: Value) -> Result<Value, String> {
        let id = self.next.to_string();
        self.next += 1;
        let request = json!([0, { "_tag": "Request", "id": id, "tag": tag, "payload": payload, "headers": [["x-althar-api-version", API_VERSION]] }]);
        write_message(&mut self.stream, &request).map_err(|error| error.to_string())?;
        loop {
            let message = read_message(&mut self.stream)
                .map_err(|error| error.to_string())?
                .ok_or("the connection ended")?;
            let body = &message[1];
            if message[0] != 1 || body["_tag"] != "Exit" || body["requestId"] != id.as_str() {
                continue;
            }
            return match body["exit"]["_tag"].as_str() {
                Some("Success") => Ok(body["exit"]["value"].clone()),
                _ => Err(format!("{tag} failed: {}", body["exit"])),
            };
        }
    }
}

/// A window's connection as the app's API client speaks it (`althar-contract`), over the stream the shell gave: no
/// handshake but the server's ready, then `GetConnectionInfo`, as a client of a workspace asks it first.
fn api_client(stream: UnixStream) -> Client {
    async_io::block_on(async {
        let (reader, writer) =
            futures_lite::io::split(async_io::Async::new(stream).expect("the stream"));
        let (connection, driver, identity) = Connection::open(reader, writer, Handshake::Trusted)
            .await
            .expect("the server is ready");
        assert!(
            identity.is_none(),
            "no handshake names anyone on the app's own pipe"
        );
        driver.run_on_thread("althar-window-driver").unwrap();
        Client::new(connection, None)
            .await
            .expect("the client asks what the workspace has")
    })
}

/// The next event that `matches`, waiting at most `wait`; the rest are printed as they pass.
fn next_event(
    events: &Receiver<RuntimeEvent>,
    wait: Duration,
    matches: impl Fn(&RuntimeEvent) -> bool,
) -> RuntimeEvent {
    let by = Instant::now() + wait;
    loop {
        let left = by.saturating_duration_since(Instant::now());
        let event = events
            .recv_timeout(left)
            .unwrap_or_else(|_| panic!("no such event within {wait:?}"));
        if matches(&event) {
            return event;
        }
        println!("  event: {event:?}");
    }
}

/// The processes whose parent is `pid` and that run a program of their own, by pid, with what each runs and what each
/// has open. One caught between fork and exec still runs the runtime's own command, with all it has open, until exec
/// closes what closes on exec: it is passed over, as is one whose command changed while its descriptors were read.
fn children_of(pid: u32) -> BTreeMap<u32, (String, Vec<String>)> {
    let mut children = BTreeMap::new();
    let runtime = fs::read_to_string(format!("/proc/{pid}/cmdline"))
        .unwrap_or_default()
        .replace('\0', " ");
    let Ok(entries) = fs::read_dir("/proc") else {
        return children;
    };
    for entry in entries.flatten() {
        let Some(child) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(format!("/proc/{child}/stat")) else {
            continue;
        };
        // The parent is the second field after the command's name, which is in parentheses and may hold spaces.
        let parent = stat
            .rsplit_once(") ")
            .and_then(|(_, rest)| rest.split(' ').nth(1))
            .and_then(|ppid| ppid.parse::<u32>().ok());
        if parent != Some(pid) {
            continue;
        }
        let command = || {
            fs::read_to_string(format!("/proc/{child}/cmdline"))
                .unwrap_or_default()
                .replace('\0', " ")
        };
        let before = command();
        let open = fs::read_dir(format!("/proc/{child}/fd"))
            .map(|fds| {
                fds.flatten()
                    .filter_map(|fd| fs::read_link(fd.path()).ok())
                    .map(|to| to.display().to_string())
                    .collect()
            })
            .unwrap_or_default();
        if before.is_empty() || before != command() || before == runtime {
            continue;
        }
        children.insert(child, (before.trim().to_owned(), open));
    }
    children
}

fn temporary_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("althar-shell-e2e-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn options(root: &Path) -> RuntimeOptions {
    RuntimeOptions {
        node: None,
        bundle: None,
        profile: root.join("profile"),
        worktrees: root.join("worktrees"),
        chosen_worktrees: None,
        logs: root.join("logs"),
        compile_cache: root.join("compile-cache"),
        app_version: "0.12.0".into(),
        locale: "en".into(),
        accounts: false,
        // The tests' scripted agents and fake code hosts, and secrets kept in memory: nothing of this computer's is read.
        env: vec![("ALTHAR_FAKE_AGENTS".into(), "1".into())],
    }
}

#[test]
#[ignore = "starts the real runtime: needs Node 24 and apps/desktop's runtime bundle"]
fn hosts_the_real_runtime_and_serves_its_windows_over_the_one_pipe() {
    let root = temporary_root();
    let started = Instant::now();
    let (runtime, events) = Runtime::start(options(&root)).expect("the runtime starts");
    let RuntimeEvent::Started { launch: 1, pid } =
        next_event(&events, Duration::from_secs(10), |event| {
            matches!(event, RuntimeEvent::Started { .. })
        })
    else {
        unreachable!()
    };
    println!("runtime started: pid {pid}");

    // What the runtime's children have open while it starts (git, making the place chats with no project go), watched
    // from the moment it starts until it is ready.
    let watching = Arc::new(AtomicBool::new(true));
    let watcher = {
        let watching = watching.clone();
        std::thread::spawn(move || {
            let mut seen = BTreeMap::new();
            while watching.load(Ordering::Relaxed) {
                seen.extend(children_of(pid));
                std::thread::sleep(Duration::from_millis(2));
            }
            seen
        })
    };
    runtime.post(ToRuntime::FirstScreen);

    let mut window = Window::open(runtime.connect_window().expect("a window connects"))
        .expect("the server is ready");
    println!("window connected and served after {:?}", started.elapsed());
    let info = window
        .call("GetConnectionInfo", json!({}))
        .expect("GetConnectionInfo");
    println!(
        "GetConnectionInfo: role={} workspace={} apiVersion={} appVersion={}",
        info["identity"]["role"],
        info["identity"]["workspaceId"],
        info["apiVersion"],
        info["appVersion"]
    );
    assert_eq!(info["identity"]["role"], "window");
    assert_eq!(info["apiVersion"], 2);
    let projects = window
        .call("ListProjects", Value::Null)
        .expect("ListProjects");
    let names: Vec<_> = projects["projects"]
        .as_array()
        .map(|all| all.iter().map(|one| one["name"].clone()).collect())
        .unwrap_or_default();
    println!("ListProjects: {} project(s): {names:?}", names.len());
    assert!(projects["projects"].is_array());

    // A second window at once, a connection of its own on the same pipe.
    let mut second =
        Window::open(runtime.connect_window().expect("a second window connects")).expect("served");
    let again = second
        .call("GetConnectionInfo", json!({}))
        .expect("GetConnectionInfo on the second");
    assert_eq!(again["identity"]["role"], "window");
    assert_eq!(
        window
            .call("GetConnectionInfo", json!({}))
            .expect("the first still answers")["identity"]["role"],
        "window"
    );
    println!("two windows served at once over the pipe");

    // The app's own API client, over a third.
    let client = api_client(runtime.connect_window().expect("a third window connects"));
    let info = client
        .info()
        .expect("the client read the connection's info");
    assert_eq!(info.identity.role, ClientRole::Window);
    let listed =
        async_io::block_on(client.list_projects(())).expect("ListProjects through althar-contract");
    println!(
        "althar-contract's client: role={:?}, {} project(s) listed",
        info.identity.role,
        listed.projects.len()
    );
    drop(client);

    // Nothing the runtime starts holds the pipe: Node made it close on exec as it started.
    watching.store(false, Ordering::Relaxed);
    let seen = watcher.join().unwrap();
    let pipe = fs::read_link(format!("/proc/{pid}/fd/3"))
        .expect("the runtime has fd 3")
        .display()
        .to_string();
    let flags = fs::read_to_string(format!("/proc/{pid}/fdinfo/3")).unwrap();
    let flags = flags
        .lines()
        .find_map(|line| line.strip_prefix("flags:"))
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    println!("runtime's fd 3: {pipe}, flags {flags} (O_CLOEXEC is 02000000)");
    assert!(
        u32::from_str_radix(&flags, 8).unwrap() & 0o2_000_000 != 0,
        "fd 3 closes on exec"
    );
    for (child, (command, open)) in &seen {
        println!("  child {child}: {command} has {open:?}");
        assert!(!open.contains(&pipe), "{command} has the runtime's pipe");
    }
    assert!(!seen.is_empty(), "the runtime started a child to look at");
    println!("{} child process(es) seen; none has the pipe", seen.len());

    // A crash: the windows' streams end, a new runtime starts, and a window connects to it.
    std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .unwrap();
    let exited = next_event(&events, Duration::from_secs(10), |event| {
        matches!(event, RuntimeEvent::Exited { .. })
    });
    println!("after kill -9: {exited:?}");
    assert!(matches!(
        exited,
        RuntimeEvent::Exited {
            launch: 1,
            code: None,
            next: AfterExit::Restart
        }
    ));
    assert!(
        window.call("GetConnectionInfo", json!({})).is_err(),
        "the crashed runtime's window ended"
    );
    let RuntimeEvent::Started {
        launch: 2,
        pid: restarted,
    } = next_event(&events, Duration::from_secs(10), |event| {
        matches!(event, RuntimeEvent::Started { .. })
    })
    else {
        unreachable!()
    };
    let mut window = Window::open(runtime.connect_window().expect("a window connects again"))
        .expect("served again");
    let info = window
        .call("GetConnectionInfo", json!({}))
        .expect("GetConnectionInfo after the restart");
    assert_eq!(info["identity"]["role"], "window");
    println!(
        "restarted as pid {restarted}; a window connects again, role={}",
        info["identity"]["role"]
    );

    // A window that closes says so; the runtime goes on serving the rest.
    drop(second);
    let closing = Window::open(runtime.connect_window().unwrap()).unwrap();
    drop(closing);
    let mut third = Window::open(runtime.connect_window().unwrap()).unwrap();
    assert_eq!(
        third
            .call("ListProjects", Value::Null)
            .map(|list| list["projects"].is_array()),
        Ok(true)
    );
    assert_eq!(
        window
            .call("GetConnectionInfo", json!({}))
            .map(|info| info["identity"]["role"].clone()),
        Ok(json!("window"))
    );

    let stopping = Instant::now();
    let stopped = runtime.shutdown();
    println!("shutdown: {stopped:?} in {:?}", stopping.elapsed());
    assert_eq!(
        stopped.map(|stopped| (stopped.code, stopped.killed)),
        Some((Some(0), false))
    );
    let mut rest = Vec::new();
    while let Ok(event) = events.try_recv() {
        rest.push(event);
    }
    assert!(rest.iter().any(|event| matches!(
        event,
        RuntimeEvent::Exited {
            launch: 2,
            code: Some(0),
            next: AfterExit::Stay
        }
    )));
    assert!(
        rest.iter()
            .any(|event| matches!(event, RuntimeEvent::Said(FromRuntime::RuntimeReady)))
    );

    let log = fs::read_to_string(root.join("logs/runtime.log")).unwrap();
    println!("runtime.log: {} lines; its last:", log.lines().count());
    for line in log
        .lines()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        println!("  {}", line.chars().take(150).collect::<String>());
    }
    assert!(log.contains("message=\"Runtime ready\""));
    assert!(log.contains("message=\"Runtime stopping\""));
    let _ = fs::remove_dir_all(&root);
}
