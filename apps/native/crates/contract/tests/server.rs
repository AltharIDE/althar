//! The client against the contract's own server: the API served by Effect's RPC server over a private socket, as the
//! runtime serves it, with answers made of the contract's schemas (apps/native/scripts/contractServer.ts). Where Bun
//! isn't here to run it, these fail, unless ALTHAR_CONTRACT_WITHOUT_BUN says to go without. ALTHAR_CONTRACT_SERVER names
//! another program that serves the same, taking the same arguments, in place of it: the Rust runtime's protocol
//! (`cargo build -p althar-protocol --example contract_server` in the repository's root workspace).

// Over the server's Unix socket: not on Windows, where a profile's socket is a named pipe this client doesn't open yet
// (transport/local.rs).
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use althar_contract::*;
use futures_lite::future::{block_on, poll_once};

const HOME: &str = "home_00000000000000000000000000000001";
const SECRET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The server, stopped when this goes.
struct Served {
    child: Child,
    _directory: tempfile::TempDir,
    client: Client,
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn serve() -> Option<Served> {
    let program = std::env::var_os("ALTHAR_CONTRACT_SERVER");
    if program.is_none() && Command::new("bun").arg("--version").output().is_err() {
        // Passing without Bun is said, never assumed: CI has it, and a run without it says so.
        assert!(
            std::env::var_os("ALTHAR_CONTRACT_WITHOUT_BUN").is_some(),
            "Bun isn't here to serve the contract: install it, or set ALTHAR_CONTRACT_WITHOUT_BUN=1 to go without"
        );
        eprintln!("no bun here: the client isn't tried against the contract's own server");
        return None;
    }
    let directory = tempfile::tempdir().unwrap();
    let socket = directory.path().join("api.sock");
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/contractServer.ts"
    );
    let mut command = match &program {
        Some(program) => Command::new(program),
        None => {
            let mut bun = Command::new("bun");
            bun.arg(script);
            bun
        }
    };
    let mut child = command
        .arg(&socket)
        .arg(HOME)
        .arg(SECRET)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut said)
        .unwrap();
    assert_eq!(said.trim(), "listening", "the server didn't start");
    let client = block_on(async {
        let stream = async_net::unix::UnixStream::connect(&socket).await.unwrap();
        let handshake = Handshake::Secret {
            workspace_id: HOME.into(),
            secret: SECRET.into(),
        };
        let (connection, driver, identity) = Connection::open(stream.clone(), stream, handshake)
            .await
            .unwrap();
        driver.run_on_thread("althar-test-connection").unwrap();
        Client::new(connection, identity.as_ref()).await.unwrap()
    });
    Some(Served {
        child,
        _directory: directory,
        client,
    })
}

#[test]
fn reads_what_the_workspace_says_it_is_and_has() {
    let Some(served) = serve() else { return };
    let info = served.client.info().unwrap();
    assert_eq!(info.identity.workspace_id, HOME);
    assert_eq!(info.app_version, "contract-server");
    assert_eq!(info.api_version, API_VERSION);
}

#[test]
fn reads_a_thread_as_the_contract_makes_one() {
    let Some(served) = serve() else { return };
    let payload = GetThreadPayload {
        thread_id: "th_1".into(),
        limit: Some(100),
        ..Default::default()
    };
    let thread = block_on(served.client.get_thread(payload)).unwrap();
    assert_eq!(thread.thread_id, "th_1");
    assert!(!thread.earlier);
    assert_eq!(thread.items.len(), 6);
}

#[test]
fn answers_a_call_asked_later_first_where_it_is_ready_first() {
    let Some(served) = serve() else { return };
    // The slow one takes a second; the quick ones are all answered while it is still to come.
    let mut slow = served.client.get_thread(GetThreadPayload {
        thread_id: "slow".into(),
        ..Default::default()
    });
    let fast: Vec<_> = (0..20)
        .map(|at| {
            served.client.get_thread(GetThreadPayload {
                thread_id: format!("fast_{at}"),
                ..Default::default()
            })
        })
        .collect();
    for (at, answer) in fast.into_iter().enumerate() {
        assert_eq!(block_on(answer).unwrap().thread_id, format!("fast_{at}"));
    }
    assert!(
        block_on(poll_once(&mut slow)).is_none(),
        "the quick ones waited on the slow one"
    );
    assert_eq!(block_on(slow).unwrap().thread_id, "slow");
}

#[test]
fn fails_with_the_code_the_workspace_gives() {
    let Some(served) = serve() else { return };
    let payload = OpenProjectPayload {
        command_id: format!("cmd_{}", "a".repeat(32)),
        grant: "g".into(),
        ..Default::default()
    };
    let refused = block_on(served.client.open_project(payload)).unwrap_err();
    assert_eq!(refused.reason, "ApiVersionMismatch");
    assert!(
        matches!(&refused.code, Some(ErrorCode::ApiVersionMismatch(code)) if code.runtime_version == API_VERSION + 1)
    );
    assert_eq!(refused.runtime_version, Some(API_VERSION + 1));
    // A call its handler dies making fails, and the connection goes on.
    let died = block_on(served.client.get_machine()).unwrap_err();
    assert_eq!(died.code_name().as_deref(), Some("RequestFailed"));
    assert!(block_on(served.client.status(StatusPayload::default())).is_ok());
}

#[test]
fn refuses_a_call_the_workspace_lacks_before_it_goes() {
    let Some(served) = serve() else { return };
    let lacked = block_on(served.client.get_load()).unwrap_err();
    assert_eq!(lacked.code_name().as_deref(), Some("WorkspaceLacks"));
}

#[test]
fn streams_every_change_a_chunk_at_a_time() {
    let Some(served) = serve() else { return };
    let mut changes = served.client.watch(WatchPayload::default());
    let mut cursors = Vec::new();
    while let Some(chunk) = block_on(changes.next_chunk()) {
        for event in chunk.unwrap() {
            let HeardEvent::Changed(changed) = event else {
                panic!("{event:?}")
            };
            cursors.push(changed.cursor);
        }
    }
    assert_eq!(cursors, (0..50).collect::<Vec<_>>());
}

#[test]
fn stops_a_stream_it_drops() {
    let Some(served) = serve() else { return };
    let mut live = served.client.watch_live(WatchLivePayload::default());
    for _ in 0..3 {
        let chunk = block_on(live.next_chunk()).unwrap().unwrap();
        assert!(
            matches!(&chunk[0], HeardLiveLaneEvent::Context(context) if context.size.get() == f64::INFINITY)
        );
    }
    drop(live);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let status = block_on(served.client.status(StatusPayload::default())).unwrap();
        if status.app_version == "stopped:1" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the workspace never stopped the stream: {}",
            status.app_version
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
