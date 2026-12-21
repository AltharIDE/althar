//! Althar's real runtime, hosted as the native app hosts it: started on Node with a profile of the test's own and the
//! fake agents, a window's connection opened over the one pipe, the API read through it, nothing of the app's or the
//! pipe reaching what the runtime starts, a crash survived with the runtime told again what the app said before it,
//! and a clean stop. It needs Node 24 and apps/desktop's runtime bundle with the tests' hooks (`bunx vp build --config
//! vite.node.config.ts` in apps/desktop), so it runs only when asked:
//!
//! ```sh
//! ALTHAR_NODE=/path/to/node24 cargo test --release -p althar-shell --test runtime -- --ignored --nocapture
//! ```
//!
//! Unix only: it reads what each process has open from `/proc`, stands a shell script in for git, and stops and kills
//! the runtime with signals. The host itself is held on every platform, Windows among them, by `tests/host.rs`, with a
//! stand-in for the runtime.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use althar_contract::{Client, ClientRole, Connection, Handshake};
use althar_shell::runtime::frames::{read_message, write_message};
use althar_shell::runtime::{
    AfterExit, FromRuntime, Runtime, RuntimeEvent, RuntimeOptions, Stream, ToRuntime,
};
use serde_json::{Value, json};

/// The API version the runtime serves, which every request says (`x-althar-api-version`).
const API_VERSION: &str = "2";

/// A window's connection, spoken to as Effect RPC's worker protocol has it: `[0, request]` out, `[1, response]` back.
/// No Hello: the pipe the shell opened it on is the app's alone, so the server's ready, `[0]`, comes first.
struct Window {
    stream: Stream,
    next: u64,
}

impl Window {
    fn open(stream: Stream) -> io::Result<Window> {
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
fn api_client(stream: Stream) -> Client {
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

/// What happened to the runtime, as the app hears it, kept as it passes.
struct Heard {
    events: Receiver<RuntimeEvent>,
    all: Vec<RuntimeEvent>,
}

impl Heard {
    /// The next event that `matches`, waiting at most `wait`; the rest are printed as they pass.
    fn next(&mut self, wait: Duration, matches: impl Fn(&RuntimeEvent) -> bool) -> RuntimeEvent {
        let by = Instant::now() + wait;
        loop {
            let left = by.saturating_duration_since(Instant::now());
            let event = self
                .events
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("no such event within {wait:?}"));
            self.all.push(event.clone());
            if matches(&event) {
                return event;
            }
            println!("  event: {event:?}");
        }
    }

    /// Everything heard, to the last event come so far.
    fn all(&mut self) -> &[RuntimeEvent] {
        self.all.extend(self.events.try_iter());
        &self.all
    }
}

/// What a process has open, by descriptor.
fn open_in(pid: u32) -> BTreeMap<String, String> {
    fs::read_dir(format!("/proc/{pid}/fd"))
        .map(|fds| {
            fds.flatten()
                .filter_map(|fd| {
                    let link = fs::read_link(fd.path()).ok()?;
                    Some((
                        fd.file_name().to_string_lossy().into_owned(),
                        link.display().to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The lines of runtime.log after the first that holds `after`.
fn logged_after(root: &Path, after: &str) -> Vec<String> {
    let log = fs::read_to_string(root.join("logs/runtime.log")).unwrap_or_default();
    log.lines()
        .skip_while(|line| !line.contains(after))
        .map(str::to_owned)
        .collect()
}

/// Waits at most `wait` for a line after `after` in runtime.log that holds each of `holds`.
fn wait_for_line(root: &Path, after: &str, holds: &[&str], wait: Duration) -> String {
    let by = Instant::now() + wait;
    loop {
        if let Some(line) = logged_after(root, after)
            .into_iter()
            .find(|line| holds.iter().all(|part| line.contains(part)))
        {
            return line;
        }
        assert!(
            Instant::now() < by,
            "no line holding {holds:?} after {after:?} within {wait:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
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

/// A stand-in for git, first on the runtime's PATH: before git runs, a process of its own, the runtime's grandchild,
/// writes to `record` what it has open and what it inherited of the variables the shell sets or takes away.
fn git_that_records(root: &Path, record: &Path) -> PathBuf {
    let git = std::process::Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .expect("sh");
    let git = String::from_utf8(git.stdout).unwrap().trim().to_owned();
    assert!(!git.is_empty(), "git is on the PATH");
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let script = format!(
        r#"#!/bin/sh
sh -c 'echo "env $$ parent=${{ALTHAR_PARENT-unset}} certs=${{NODE_EXTRA_CA_CERTS-unset}} tls=${{NODE_TLS_REJECT_UNAUTHORIZED-unset}}"; for fd in /proc/$$/fd/*; do echo "fd $$ ${{fd##*/}} $(readlink "$fd")"; done' >> '{record}' 2>/dev/null
exec '{git}' "$@"
"#,
        record = record.display(),
    );
    fs::write(bin.join("git"), script).unwrap();
    fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn options(root: &Path, bin: &Path) -> RuntimeOptions {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![bin.to_owned()];
    paths.extend(std::env::split_paths(&path));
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
        // git as it records what the runtime's grandchildren have.
        env: vec![
            ("ALTHAR_FAKE_AGENTS".into(), "1".into()),
            ("PATH".into(), std::env::join_paths(paths).unwrap()),
        ],
    }
}

#[test]
#[ignore = "starts the real runtime: needs Node 24 and apps/desktop's runtime bundle"]
fn hosts_the_real_runtime_and_serves_its_windows_over_the_one_pipe() {
    let root = temporary_root();
    let record = root.join("grandchildren.txt");
    let bin = git_that_records(&root, &record);
    // The person's environment, as the app inherits it: Node's options that must not steer the runtime, and a company's
    // certificates, which what the runtime starts must have still.
    let certificates = root.join("company.pem");
    // SAFETY: before this test starts a thread that reads the environment.
    unsafe {
        std::env::set_var("NODE_EXTRA_CA_CERTS", &certificates);
        std::env::set_var("NODE_TLS_REJECT_UNAUTHORIZED", "0");
        std::env::set_var("NODE_OPTIONS", "--title=steered");
    }
    // Something the app opened without saying it closes on exec, as a library's descriptor may be.
    let leaked = fs::File::create(root.join("leaked")).unwrap();
    unsafe { libc::fcntl(leaked.as_raw_fd(), libc::F_SETFD, 0) };
    let leaked_path = root.join("leaked").display().to_string();

    let started = Instant::now();
    let launches = Arc::new(AtomicUsize::new(0));
    let (runtime, events) = {
        let launches = launches.clone();
        let (root, bin) = (root.clone(), bin.clone());
        Runtime::start(move || {
            launches.fetch_add(1, Ordering::Relaxed);
            options(&root, &bin)
        })
        .expect("the runtime starts")
    };
    let mut heard = Heard {
        events,
        all: Vec::new(),
    };
    let RuntimeEvent::Started { launch: 1, pid } = heard.next(Duration::from_secs(10), |event| {
        matches!(event, RuntimeEvent::Started { .. })
    }) else {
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
    // Its background work waits for the first screen: none has started by the time it's ready.
    heard.next(Duration::from_secs(30), |event| {
        matches!(event, RuntimeEvent::Said(FromRuntime::RuntimeReady))
    });
    assert!(
        logged_after(&root, "launch=1")
            .iter()
            .all(|line| !line.contains("stage=settled-pull-requests")),
        "background work started before the first screen"
    );
    assert!(runtime.post(ToRuntime::FirstScreen));
    wait_for_line(
        &root,
        "launch=1",
        &[
            "message=Startup",
            "stage=settled-pull-requests",
            "phase=start",
        ],
        Duration::from_secs(30),
    );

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
    let opened = open_in(pid);
    let pipe = opened.get("3").expect("the runtime has fd 3").clone();
    println!("runtime's descriptors: {opened:?}");
    assert!(
        !opened.values().any(|to| *to == leaked_path),
        "what the app left open crossed into the runtime"
    );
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

    // Nor anything those start, and what they inherit is what they would have under Electron.
    let recorded = fs::read_to_string(&record).expect("git ran, through the stand-in");
    let grandchildren: Vec<&str> = recorded
        .lines()
        .filter(|line| line.starts_with("env "))
        .collect();
    println!(
        "{} grandchild(ren) recorded, the first: {:?}",
        grandchildren.len(),
        grandchildren.first()
    );
    for line in recorded.lines().filter(|line| line.starts_with("fd ")) {
        assert!(
            !line.ends_with(&pipe),
            "a grandchild has the runtime's pipe: {line}"
        );
        assert!(
            !line.ends_with(&leaked_path),
            "a grandchild has what the app left open: {line}"
        );
    }
    for line in &grandchildren {
        assert!(line.contains("parent=unset"), "{line}");
        assert!(
            line.contains(&format!("certs={}", certificates.display())),
            "{line}"
        );
        assert!(line.contains("tls=unset"), "{line}");
    }
    assert!(!grandchildren.is_empty());
    let fds: Vec<&str> = recorded
        .lines()
        .filter(|line| line.starts_with("fd "))
        .take(8)
        .collect();
    println!("  what one has open: {fds:?}");

    // An ask in flight as the runtime crashes is answered all the same, as gone: it's stopped first, so it can't answer.
    std::process::Command::new("kill")
        .args(["-STOP", &pid.to_string()])
        .status()
        .unwrap();
    assert!(runtime.post(ToRuntime::Work {
        request_id: "before-the-crash".into()
    }));

    // A crash: the windows' streams end, a new runtime starts, and a window connects to it.
    std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .unwrap();
    let exited = heard.next(Duration::from_secs(10), |event| {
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
    let answered = heard.all().iter().find_map(|event| match event {
        RuntimeEvent::Said(FromRuntime::Work { request_id, answer })
            if request_id == "before-the-crash" =>
        {
            Some(answer.clone())
        }
        _ => None,
    });
    println!("the ask in flight as it crashed was answered: {answered:?}");
    assert_eq!(
        answered,
        Some(Default::default()),
        "answered as gone, with nothing"
    );
    let RuntimeEvent::Started {
        launch: 2,
        pid: restarted,
    } = heard.next(Duration::from_secs(10), |event| {
        matches!(event, RuntimeEvent::Started { .. })
    })
    else {
        unreachable!()
    };
    assert_eq!(
        launches.load(Ordering::Relaxed),
        2,
        "each launch's options are made for it"
    );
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

    // The new runtime was told the first screen is drawn, as the app told the last, and its background work starts: the
    // app said nothing again.
    let background = wait_for_line(
        &root,
        "The runtime started: launch=2",
        &[
            "message=Startup",
            "stage=settled-pull-requests",
            "phase=start",
        ],
        Duration::from_secs(30),
    );
    println!(
        "after the restart, background work started: {}",
        background.chars().take(160).collect::<String>()
    );
    let pipe = open_in(restarted).get("3").cloned().unwrap();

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
    let rest = heard.all();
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
    // Node never read the company's certificates itself: it would have said it couldn't load the file.
    assert!(
        !log.contains("extra certs"),
        "the runtime's Node read NODE_EXTRA_CA_CERTS"
    );
    let recorded = fs::read_to_string(&record).unwrap();
    for line in recorded.lines().filter(|line| line.starts_with("fd ")) {
        assert!(
            !line.ends_with(&pipe),
            "a grandchild has the restarted runtime's pipe: {line}"
        );
    }
    drop(leaked);
    let _ = fs::remove_dir_all(&root);
}
