//! The server frame by frame against what Effect's RPC server says (`tests/vectors/frames.json`, recorded by the
//! TypeScript runtime's `tests/api/clients/rpcFrames.test.ts`): each scenario a connection of its own, each step what
//! the client sends and all the server says before it falls quiet, or that it closed the connection. The handlers are
//! the recording's: `Status`, `OpenProject` refused, `GetThread` never answering, `AbandonTask`, `Watch` in chunks of two
//! and `WatchAttention` refused, every other call dying.

// A test may start a bare task: the rule is the runtime's, whose work a test waits for by name.
#![allow(clippy::disallowed_methods)]

use std::future::pending;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use althar_protocol::frames::{MAX_FRAME, read_frame, write_frame};
use althar_protocol::{Behind, Caller, Connection, Workspace, serve};
use althar_wire::generated::calls;
use althar_wire::rpc::{Call, StreamCall};
use althar_wire::server::{Answered, Failure, Routed, Router, answer, stream, unanswered};
use althar_wire::{API_VERSION, ApiError, wire};
use futures_core::Stream;
use serde_json::{Value, json};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

struct Recorded;

fn typed<C: Call>(value: Value) -> C::Success {
    serde_json::from_value(value).unwrap()
}

fn changed(at: u64) -> <calls::Watch as StreamCall>::Chunk {
    serde_json::from_value(json!({
        "_tag": "Changed",
        "cursor": at,
        "log": format!("proj_{}", "3".repeat(32)),
        "sequence": at,
        "checkpoint": "4".repeat(32),
        "aggregateType": "task",
        "aggregateId": format!("task_{at}"),
        "projectId": null,
        "threadId": null,
    }))
    .unwrap()
}

impl Router<Caller> for Recorded {
    fn route(&self, _cx: &Arc<Caller>, tag: &str, payload: Value) -> Option<Routed> {
        Some(match tag {
            "Status" => answer::<calls::Status, _>(payload, |_| async {
                Ok(typed::<calls::Status>(
                    json!({ "apiVersion": API_VERSION, "appVersion": "vectors", "agents": [] }),
                ))
            }),
            "OpenProject" => answer::<calls::OpenProject, _>(payload, |_| async {
                Err(Failure::Fail(ApiError::version_mismatch(API_VERSION + 1)))
            }),
            "GetThread" => answer::<calls::GetThread, _>(payload, |_| pending()),
            "AbandonTask" => answer::<calls::AbandonTask, _>(payload, |_| async { Ok(()) }),
            "Watch" => stream::<calls::Watch, _>(payload, |_| {
                Chunks(vec![Ok(vec![changed(1), changed(2)]), Ok(vec![changed(3)])].into_iter())
            }),
            "WatchAttention" => stream::<calls::WatchAttention, _>(payload, |_| {
                Chunks(
                    vec![Err(Failure::Fail(ApiError::version_mismatch(
                        API_VERSION + 1,
                    )))]
                    .into_iter(),
                )
            }),
            _ => return unanswered(tag, payload),
        })
    }
}

struct Chunks<I>(I);

impl<T, I: Iterator<Item = Answered<Vec<T>>> + Unpin> Stream for Chunks<I> {
    type Item = Answered<Vec<T>>;

    fn poll_next(mut self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Poll::Ready(self.0.next())
    }
}

/// A client's end of a connection served by the recording's handlers.
struct Client {
    reader: ReadHalf<DuplexStream>,
    writer: WriteHalf<DuplexStream>,
}

fn served() -> Client {
    let (client, server) = tokio::io::duplex(1 << 20);
    let (server_reader, server_writer) = tokio::io::split(server);
    let connection = Connection {
        id: "one".into(),
        identity: serde_json::from_value(json!({
            "workspaceId": "home_test",
            "actorId": "act_person",
            "deviceId": "dev_here",
            "role": "window",
        }))
        .unwrap(),
        workspace: Workspace {
            person_id: "act_person".into(),
            device_id: "dev_here".into(),
        },
        admin_listener: true,
        command_line: false,
        behind: Behind::default(),
        authority: None,
    };
    tokio::spawn(serve(
        server_reader,
        server_writer,
        connection,
        Arc::new(Recorded),
    ));
    let (reader, writer) = tokio::io::split(client);
    Client { reader, writer }
}

/// What the server said next: its message, `None` where it closed the connection, or nothing within `wait`.
async fn next(client: &mut Client, wait: Duration) -> Option<Option<Value>> {
    let read = tokio::time::timeout(wait, read_frame(&mut client.reader, MAX_FRAME))
        .await
        .ok()?;
    Some(match read {
        Ok(Some(body)) => Some(unnumbered(wire::decode_json(&body).unwrap())),
        Ok(None) | Err(_) => None,
    })
}

/// A fiber's id said as 0, as the recording says it.
fn unnumbered(mut value: Value) -> Value {
    match &mut value {
        Value::Object(fields) => {
            for (key, field) in fields.iter_mut() {
                *field = if key == "fiberId" {
                    json!(0)
                } else {
                    unnumbered(field.take())
                };
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                *item = unnumbered(item.take());
            }
        }
        _ => {}
    }
    value
}

#[tokio::test]
async fn says_what_effects_server_says() {
    let vectors: Value = serde_json::from_str(include_str!("vectors/frames.json")).unwrap();
    assert_eq!(vectors["apiVersion"], json!(API_VERSION));
    let soon = Duration::from_secs(5);
    let quiet = Duration::from_millis(150);
    for scenario in vectors["scenarios"].as_array().unwrap() {
        let name = scenario["name"].as_str().unwrap();
        let mut client = served();
        for ready in scenario["ready"].as_array().unwrap() {
            assert_eq!(
                next(&mut client, soon).await,
                Some(Some(ready.clone())),
                "{name}: ready"
            );
        }
        for (at, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            let sent = &step["send"];
            let body = wire::encode_json(sent).unwrap();
            write_frame(&mut client.writer, &body).await.unwrap();
            for said in step["then"].as_array().unwrap() {
                assert_eq!(
                    next(&mut client, soon).await,
                    Some(Some(said.clone())),
                    "{name}, step {at}: {sent}"
                );
            }
            let closed = step["closed"].as_bool().unwrap();
            let after = next(&mut client, if closed { soon } else { quiet }).await;
            if closed {
                assert_eq!(after, Some(None), "{name}, step {at}: closed after {sent}");
                break;
            }
            // Nothing more, or the stream's end where the client closed it.
            let closing = sent == &json!([1]);
            assert!(
                after.is_none() || (closing && after == Some(None)),
                "{name}, step {at}: more after {sent}: {after:?}"
            );
        }
    }
}
