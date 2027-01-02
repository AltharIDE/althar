//! The server with what its frames' vectors don't reach: each call held to its rules before its handler, by the client's
//! kind; reads nobody waits on taking turns in the background lane, two at a time across connections; a client of the
//! private socket saying who it is; and a handler that panics, which dies as one that fails would, the connection going
//! on.

// A test may start a bare task: the rule is the runtime's, whose work a test waits for by name.
#![allow(clippy::disallowed_methods)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_protocol::frames::{AUTH_FRAME_LIMIT, MAX_FRAME, read_frame, write_frame};
use althar_protocol::handshake::{SecretDoor, accept_secret};
use althar_protocol::lanes::{BEHIND_AT_ONCE, queues};
use althar_protocol::{Behind, Caller, Connection, Workspace, serve};
use althar_wire::generated::calls;
use althar_wire::rpc::{Call, CallKind, CallRules, Lane};
use althar_wire::server::{Routed, Router, answer, unanswered};
use althar_wire::{API_VERSION, wire};
use serde_json::{Value, json};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::Notify;

const PERSON: &str = "act_person";
const HERE: &str = "dev_here";

/// Answers `GetThread` once let go, counting how many wait at once; `Status` panics; every other call dies.
#[derive(Default)]
struct Turns {
    waiting: AtomicUsize,
    most: AtomicUsize,
    go: Notify,
    backgrounds: Mutex<Vec<bool>>,
}

/// The router handed to the server: one that its own handlers hold too.
struct Shared(Arc<Turns>);

impl Router<Caller> for Shared {
    fn route(&self, cx: &Arc<Caller>, tag: &str, payload: Value) -> Option<Routed> {
        match tag {
            "GetThread" => {}
            "Status" => {
                return Some(answer::<calls::Status, _>(payload, |_| async {
                    panic!("the handler broke")
                }));
            }
            _ => return unanswered(tag, payload),
        }
        self.0.backgrounds.lock().unwrap().push(cx.background);
        let turns = self.0.clone();
        Some(answer::<calls::GetThread, _>(
            payload,
            move |payload| async move {
                let now = turns.waiting.fetch_add(1, Ordering::SeqCst) + 1;
                turns.most.fetch_max(now, Ordering::SeqCst);
                turns.go.notified().await;
                turns.waiting.fetch_sub(1, Ordering::SeqCst);
                let mut thread: Value =
                    serde_json::from_str(include_str!("../examples/contract_server/thread.json"))
                        .unwrap();
                thread["threadId"] = json!(payload.thread_id);
                Ok(serde_json::from_value::<<calls::GetThread as Call>::Success>(thread).unwrap())
            },
        ))
    }
}

struct Client {
    reader: ReadHalf<DuplexStream>,
    writer: WriteHalf<DuplexStream>,
}

impl Client {
    async fn send(&mut self, message: Value) {
        write_frame(&mut self.writer, &wire::encode_json(&message).unwrap())
            .await
            .unwrap();
    }

    async fn request(&mut self, id: u64, tag: &str, payload: Value, lane: bool) {
        let mut headers = vec![json!(["x-althar-api-version", API_VERSION.to_string()])];
        if lane {
            headers.push(json!(["x-althar-lane", "background"]));
        }
        self.send(json!([0, { "_tag": "Request", "id": id, "tag": tag, "payload": payload, "headers": headers }]))
            .await;
    }

    /// The next message, within a few seconds.
    async fn next(&mut self) -> Value {
        let body = tokio::time::timeout(
            Duration::from_secs(5),
            read_frame(&mut self.reader, MAX_FRAME),
        )
        .await
        .expect("an answer in time")
        .unwrap()
        .expect("an answer before the end");
        wire::decode_json(&body).unwrap()
    }

    /// Whether the server says nothing for a while.
    async fn quiet(&mut self) -> bool {
        tokio::time::timeout(
            Duration::from_millis(150),
            read_frame(&mut self.reader, MAX_FRAME),
        )
        .await
        .is_err()
    }
}

fn identity(role: &str, device: &str) -> althar_wire::generated::ClientIdentity {
    serde_json::from_value(
        json!({ "workspaceId": "home_test", "actorId": PERSON, "deviceId": device, "role": role }),
    )
    .unwrap()
}

async fn served<R: Router<Caller>>(
    router: Arc<R>,
    role: &str,
    device: &str,
    behind: Behind,
) -> Client {
    let (client, server) = tokio::io::duplex(1 << 20);
    let (server_reader, server_writer) = tokio::io::split(server);
    let connection = Connection {
        id: "one".into(),
        identity: identity(role, device),
        workspace: Workspace {
            person_id: PERSON.into(),
            device_id: HERE.into(),
        },
        admin_listener: true,
        command_line: false,
        behind,
        authority: None,
    };
    tokio::spawn(serve(server_reader, server_writer, connection, router));
    let (reader, writer) = tokio::io::split(client);
    let mut client = Client { reader, writer };
    assert_eq!(client.next().await, json!([0]));
    client
}

/// The code an answer failed with, where it did.
fn code(answer: &Value) -> Option<&str> {
    answer[1]["exit"]["cause"][0]["error"]["code"]["_tag"].as_str()
}

#[tokio::test]
async fn holds_each_call_to_its_rules_before_its_handler() {
    let router = Arc::new(Shared(Arc::default()));
    // A socket from another computer: a call no socket may make, and one only the person's own clients may.
    let mut phone = served(router.clone(), "socket", "dev_phone", Behind::default()).await;
    phone.request(1, "ListEditors", json!({}), false).await;
    assert_eq!(code(&phone.next().await), Some("PersonRequired"));
    phone
        .request(2, "CreatePairingCode", json!({}), false)
        .await;
    let forbidden = phone.next().await;
    assert_eq!(code(&forbidden), Some("Forbidden"), "{forbidden}");
    // The person's window on another computer: what is the workspace's computer's own.
    let mut paired = served(
        router.clone(),
        "paired_device",
        "dev_window",
        Behind::default(),
    )
    .await;
    paired.request(3, "ListEditors", json!({}), false).await;
    let kept = paired.next().await;
    assert_eq!(code(&kept), Some("WorkspaceKeeps"));
    assert_eq!(
        kept[1]["exit"]["cause"][0]["error"]["detail"],
        json!("ListEditors")
    );
    // The same calls from the window on the workspace's own computer reach their handlers, which die.
    let mut window = served(router, "window", HERE, Behind::default()).await;
    window.request(4, "ListEditors", json!({}), false).await;
    assert_eq!(
        window.next().await,
        json!([1, { "_tag": "Defect", "defect": "unused" }])
    );
}

#[tokio::test]
async fn runs_reads_nobody_waits_on_two_at_a_time_across_connections() {
    let turns = Arc::new(Turns::default());
    let router = Arc::new(Shared(turns.clone()));
    let behind = Behind::default();
    let mut first = served(router.clone(), "window", HERE, behind.clone()).await;
    let mut second = served(router.clone(), "window", HERE, behind).await;
    for id in 0..3 {
        first
            .request(
                id,
                "GetThread",
                json!({ "threadId": format!("first_{id}") }),
                true,
            )
            .await;
        second
            .request(
                id,
                "GetThread",
                json!({ "threadId": format!("second_{id}") }),
                true,
            )
            .await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(turns.waiting.load(Ordering::SeqCst), BEHIND_AT_ONCE);
    // A read a screen waits on goes as it comes, whatever waits in the lane.
    first
        .request(9, "GetThread", json!({ "threadId": "now" }), false)
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(turns.waiting.load(Ordering::SeqCst), BEHIND_AT_ONCE + 1);
    // Let each go, until all seven are answered.
    let mut answered = 0;
    while answered < 7 {
        turns.go.notify_waiters();
        tokio::time::sleep(Duration::from_millis(20)).await;
        for client in [&mut first, &mut second] {
            while !client.quiet().await {
                answered += 1;
            }
        }
    }
    assert_eq!(turns.most.load(Ordering::SeqCst), BEHIND_AT_ONCE + 1);
    let backgrounds = turns.backgrounds.lock().unwrap().clone();
    assert_eq!(
        backgrounds.iter().filter(|background| **background).count(),
        6
    );
}

#[test]
fn never_queues_a_command_in_the_lane() {
    let rules = |kind| CallRules {
        tag: "Read",
        area: "tests",
        kind,
        socket: true,
        admin: false,
        here: false,
        lane: Lane::Background,
    };
    assert!(queues(&rules(CallKind::Call), true));
    assert!(!queues(&rules(CallKind::Command), true));
    assert!(!queues(&rules(CallKind::Call), false));
}

#[tokio::test]
async fn dies_where_a_handler_panics_and_goes_on() {
    let router = Arc::new(Shared(Arc::default()));
    let mut client = served(router, "window", HERE, Behind::default()).await;
    client.request(1, "Status", json!({}), false).await;
    assert_eq!(
        client.next().await,
        json!([1, { "_tag": "Defect", "defect": { "name": "Error", "message": "the handler broke" } }])
    );
    client.send(json!([0, { "_tag": "Ping" }])).await;
    assert_eq!(client.next().await, json!([1, { "_tag": "Pong" }]));
}

#[tokio::test]
async fn takes_a_client_that_says_the_secret_and_no_other() {
    let door = SecretDoor {
        workspace_id: "home_test".into(),
        secret: "0123456789abcdef".repeat(4),
        person_id: PERSON.into(),
        device_id: HERE.into(),
    };
    let hello = |secret: &str| {
        json!({
            "type": "Hello",
            "protocol": 1,
            "workspaceId": "home_test",
            "apiVersion": API_VERSION,
            "auth": { "kind": "secret", "secret": secret },
        })
    };
    for (said, taken) in [
        (hello(&door.secret), true),
        (hello(&"0123456789ABCDEF".repeat(4)), false),
        (hello(&"f".repeat(64)), false),
        (
            json!({ "type": "Hello", "protocol": 1, "workspaceId": "home_other", "apiVersion": API_VERSION, "auth": { "kind": "secret", "secret": door.secret } }),
            false,
        ),
        (
            json!({ "type": "Hello", "protocol": 1, "workspaceId": "home_test", "apiVersion": API_VERSION + 1, "auth": { "kind": "secret", "secret": door.secret } }),
            false,
        ),
    ] {
        let (client, server) = tokio::io::duplex(AUTH_FRAME_LIMIT * 2);
        let (mut client_reader, mut client_writer) = tokio::io::split(client);
        let (mut reader, mut writer) = tokio::io::split(server);
        write_frame(&mut client_writer, &wire::encode_json(&said).unwrap())
            .await
            .unwrap();
        let identity = accept_secret(&mut reader, &mut writer, &door).await;
        assert_eq!(identity.is_some(), taken, "{said}");
        if taken {
            let body = read_frame(&mut client_reader, AUTH_FRAME_LIMIT)
                .await
                .unwrap()
                .unwrap();
            let answer = wire::decode_json(&body).unwrap();
            assert_eq!(answer["type"], json!("Authenticated"));
            assert_eq!(answer["identity"]["role"], json!("socket"));
            assert_eq!(answer["identity"]["actorId"], json!(PERSON));
            assert_eq!(answer["apiVersion"], json!(API_VERSION));
        }
    }
}
