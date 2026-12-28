//! A workspace for the contract's clients' tests, served by Rust: the counterpart of
//! `apps/native/scripts/contractServer.ts`, answering the same few calls the same way, every other dying, over a private
//! socket as the runtime serves it. The native client's tests (`apps/native/crates/contract/tests/server.rs`, with
//! `ALTHAR_CONTRACT_SERVER` naming this program) and the TypeScript client's
//! (`packages/transport-node/tests/stream/rustServer.test.ts`) run against it.
//!
//!   cargo run -p althar-protocol --example contract_server -- <socket> <workspace id> <secret>
//!
//! It says `listening` once it takes connections, and ends when its input closes. Its thread is made of the contract's
//! schemas (`thread.json`: `ThreadSnapshot` sampled with the seed `thread`, and six `ThreadItem`s with `thread:items`, as
//! the TypeScript server samples its own).

// A test may start a bare task: the rule is the runtime's, whose work a test waits for by name.
#![allow(clippy::disallowed_methods)]

use std::io::{BufRead, Write};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use althar_protocol::handshake::{SecretDoor, accept_secret};
use althar_protocol::{Behind, Caller, Connection, Workspace, serve};
use althar_wire::generated::calls;
use althar_wire::rpc::{Call, StreamCall};
use althar_wire::server::{Answered, Failure, Routed, Router, answer, stream, unanswered};
use althar_wire::{API_VERSION, ApiError};
use futures_core::Stream;
use serde_json::{Value, json};
use tokio::net::UnixListener;

/// A call the workspace says it lacks, as one of an older release would: one a socket may make, so its age is why.
const LACKED: &str = "GetLoad";
const ACTOR: &str = "act_11111111111111111111111111111111";
const DEVICE: &str = "dev_22222222222222222222222222222222";
const THREAD: &str = include_str!("thread.json");

struct ContractServer {
    workspace_id: String,
    /// How many streams a client has stopped, which `Status` says.
    stopped: Arc<AtomicU64>,
    thread: Value,
}

/// A call's answer made of its JSON, as the TypeScript server's are.
fn typed<C: Call>(value: Value) -> C::Success {
    serde_json::from_value(value).expect("an answer of the contract's shape")
}

impl Router<Caller> for ContractServer {
    fn route(&self, cx: &Arc<Caller>, tag: &str, payload: Value) -> Option<Routed> {
        match tag {
            "GetConnectionInfo" => {
                let identity = serde_json::to_value(&cx.identity).ok()?;
                let calls = &althar_wire::generated::calls::CALLS;
                let info = typed::<calls::GetConnectionInfo>(json!({
                    "identity": identity,
                    "hostDeviceId": DEVICE,
                    "apiVersion": API_VERSION,
                    "appVersion": "contract-server",
                    "positions": { "workspaceId": self.workspace_id, "logs": [] },
                    "calls": calls.iter().filter(|rules| rules.socket).map(|rules| rules.tag).collect::<Vec<_>>(),
                    "has": calls.iter().map(|rules| rules.tag).filter(|tag| *tag != LACKED).collect::<Vec<_>>(),
                }));
                Some(answer::<calls::GetConnectionInfo, _>(
                    payload,
                    move |_| async move { Ok(info) },
                ))
            }
            "Status" => {
                let status = typed::<calls::Status>(json!({
                    "apiVersion": API_VERSION,
                    "appVersion": format!("stopped:{}", self.stopped.load(Ordering::SeqCst)),
                    "agents": [],
                }));
                Some(answer::<calls::Status, _>(payload, move |_| async move {
                    Ok(status)
                }))
            }
            // A thread named `slow` takes a second, so another asked after it is answered first.
            "GetThread" => {
                let thread = self.thread.clone();
                Some(answer::<calls::GetThread, _>(
                    payload,
                    move |payload| async move {
                        if payload.thread_id == "slow" {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                        let mut thread = thread;
                        thread["threadId"] = json!(payload.thread_id);
                        Ok(typed::<calls::GetThread>(thread))
                    },
                ))
            }
            // Refused with a code and its facts, as the runtime refuses a client of another version.
            "OpenProject" => Some(answer::<calls::OpenProject, _>(payload, |_| async {
                Err(Failure::Fail(ApiError::version_mismatch(API_VERSION + 1)))
            })),
            // Fifty changes, each its own chunk, then the end.
            "Watch" => Some(stream::<calls::Watch, _>(payload, |_| {
                Chunks((0..50).map(|at| {
                    Ok(vec![
                        serde_json::from_value::<<calls::Watch as StreamCall>::Chunk>(json!({
                            "_tag": "Changed",
                            "cursor": at,
                            "log": format!("proj_{}", "3".repeat(32)),
                            "sequence": at + 1,
                            "checkpoint": "4".repeat(32),
                            "aggregateType": "task",
                            "aggregateId": format!("task_{at}"),
                            "projectId": null,
                            "threadId": null,
                        }))
                        .expect("a change of the contract's shape"),
                    ])
                }))
            })),
            // What happens now, an event every 10 milliseconds, until the client stops it: each stop is counted.
            "WatchLive" => {
                let stopped = self.stopped.clone();
                Some(stream::<calls::WatchLive, _>(payload, move |_| Live {
                    tick: Box::pin(tokio::time::sleep(Duration::from_millis(10))),
                    stopped,
                }))
            }
            _ => unanswered(tag, payload),
        }
    }
}

/// A stream of what an iterator gives, a chunk an item.
struct Chunks<I>(I);

impl<T, I: Iterator<Item = Answered<Vec<T>>> + Unpin> Stream for Chunks<I> {
    type Item = Answered<Vec<T>>;

    fn poll_next(mut self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Poll::Ready(self.0.next())
    }
}

/// The live lane's context, every 10 milliseconds; counted as stopped once it goes.
struct Live {
    tick: Pin<Box<tokio::time::Sleep>>,
    stopped: Arc<AtomicU64>,
}

impl Stream for Live {
    type Item = Answered<Vec<<calls::WatchLive as StreamCall>::Chunk>>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.tick.as_mut().poll(context).is_pending() {
            return Poll::Pending;
        }
        self.tick = Box::pin(tokio::time::sleep(Duration::from_millis(10)));
        let event = serde_json::from_value(
            json!({ "_tag": "Context", "threadId": "th", "size": "Infinity", "used": 1 }),
        )
        .expect("an event of the contract's shape");
        Poll::Ready(Some(Ok(vec![event])))
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stopped.fetch_add(1, Ordering::SeqCst);
    }
}

use std::future::Future as _;

#[tokio::main]
async fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [address, workspace_id, secret] = arguments.as_slice() else {
        eprintln!("Give a socket, a workspace id and a secret.");
        std::process::exit(2);
    };
    let listener = UnixListener::bind(address).expect("the socket to listen on");
    let door = SecretDoor {
        workspace_id: workspace_id.clone(),
        secret: secret.clone(),
        person_id: ACTOR.into(),
        device_id: DEVICE.into(),
    };
    let router = Arc::new(ContractServer {
        workspace_id: workspace_id.clone(),
        stopped: Arc::new(AtomicU64::new(0)),
        thread: serde_json::from_str(THREAD).expect("the thread's JSON"),
    });
    let behind = Behind::default();
    // Ends when its input closes, as the TypeScript server does.
    std::thread::spawn(|| {
        let mut line = String::new();
        while std::io::stdin()
            .lock()
            .read_line(&mut line)
            .is_ok_and(|read| read > 0)
        {
            line.clear();
        }
        std::process::exit(0);
    });
    println!("listening");
    std::io::stdout().flush().expect("stdout");
    loop {
        let Ok((socket, _)) = listener.accept().await else {
            continue;
        };
        let (door, router, behind) = (door.clone(), router.clone(), behind.clone());
        tokio::spawn(async move {
            let (mut reader, mut writer) = socket.into_split();
            let Some(identity) = accept_secret(&mut reader, &mut writer, &door).await else {
                return;
            };
            let connection = Connection {
                identity,
                workspace: Workspace {
                    person_id: ACTOR.into(),
                    device_id: DEVICE.into(),
                },
                admin_listener: true,
                behind,
            };
            serve(reader, writer, connection, router).await;
        });
    }
}
