//! The app's one pipe, held to what the TypeScript runtime's does (apps/desktop/tests/runtime/parent): a connection's
//! frames wait until it is served, and only so many; one closed by either end is closed at both; a number used twice, or
//! one past what the app may have, is refused; and the pipe out of step, or gone, ends it all.

// A test may start a bare task: the rule is the runtime's, whose work a test waits for by name.
#![allow(clippy::disallowed_methods)]

use std::time::Duration;

use althar_protocol::frames::{Incoming, MAX_FRAME, Outgoing};
use althar_protocol::pipe::{MOST_CONNECTIONS, Pipe, Role, pipe};
use althar_wire::wire;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::time::timeout;

struct App(DuplexStream);

impl App {
    async fn raw(&mut self, id: u32, length: u32, body: &[u8]) {
        self.0.write_u32(id).await.unwrap();
        self.0.write_u32(length).await.unwrap();
        self.0.write_all(body).await.unwrap();
    }

    async fn send(&mut self, id: u32, message: Value) {
        let body = wire::encode_json(&message).unwrap();
        self.raw(id, body.len() as u32, &body).await;
    }

    async fn next(&mut self) -> (u32, Value) {
        let read = async {
            let id = self.0.read_u32().await.unwrap();
            let mut body = vec![0; self.0.read_u32().await.unwrap() as usize];
            self.0.read_exact(&mut body).await.unwrap();
            (id, wire::decode_json(&body).unwrap())
        };
        timeout(Duration::from_secs(5), read).await.unwrap()
    }
}

fn started() -> (App, Pipe) {
    let (app, runtime) = tokio::io::duplex(1024 * 1024);
    let (reader, writer) = tokio::io::split(runtime);
    let (pipe, moving) = pipe(reader, writer);
    tokio::spawn(moving);
    (App(app), pipe)
}

fn closed(id: u32) -> (u32, Value) {
    (0, json!({ "type": "close-window", "c": id }))
}

#[tokio::test]
async fn hands_on_what_the_app_says_and_the_connections_it_opens() {
    let (mut app, mut pipe) = started();
    app.send(0, json!({ "type": "online", "online": true }))
        .await;
    app.send(0, json!({ "type": "open-window", "c": 7 })).await;
    app.send(7, json!([0, "one"])).await;
    app.send(7, json!([0, "two"])).await;
    app.send(
        0,
        json!({ "type": "open-window", "c": 8, "role": "internal" }),
    )
    .await;
    // For a connection that isn't open: it goes nowhere.
    app.send(9, json!([0])).await;
    assert_eq!(
        pipe.said.recv().await.unwrap(),
        json!({ "type": "online", "online": true })
    );
    let mut window = pipe.clients.recv().await.unwrap();
    assert_eq!(window.role, Role::Window);
    for said in ["one", "two"] {
        let body = window.incoming.next().await.unwrap().unwrap();
        assert_eq!(wire::decode_json(&body).unwrap(), json!([0, said]));
    }
    assert_eq!(pipe.clients.recv().await.unwrap().role, Role::Internal);
    window
        .outgoing
        .send(wire::encode_json(&json!([1, "answer"])).unwrap())
        .await
        .unwrap();
    // Connection 8 was let go of, which closes it.
    assert_eq!(app.next().await, closed(8));
    assert_eq!(app.next().await, (7, json!([1, "answer"])));
    // Closed by the app: it ends here, and nothing is said back.
    app.send(0, json!({ "type": "close-window", "c": 7 })).await;
    assert!(window.incoming.next().await.unwrap().is_none());
    assert!(window.outgoing.send(b"{}".to_vec()).await.is_err());
    drop(window);
    pipe.control.post(&json!({ "type": "runtime-ready" }));
    assert_eq!(app.next().await, (0, json!({ "type": "runtime-ready" })));
    // Its number may be used again.
    app.send(0, json!({ "type": "open-window", "c": 7 })).await;
    assert!(pipe.clients.recv().await.is_some());
}

#[tokio::test]
async fn refuses_a_number_in_use_and_one_connection_too_many() {
    let (mut app, mut pipe) = started();
    app.send(0, json!({ "type": "open-window", "c": 1 })).await;
    app.send(0, json!({ "type": "open-window", "c": 1 })).await;
    let mut first = pipe.clients.recv().await.unwrap();
    assert!(first.incoming.next().await.unwrap().is_none());
    assert_eq!(app.next().await, closed(1));
    let mut held = Vec::new();
    for c in 0..MOST_CONNECTIONS {
        app.send(0, json!({ "type": "open-window", "c": c + 10 }))
            .await;
        held.push(pipe.clients.recv().await.unwrap());
    }
    app.send(0, json!({ "type": "open-window", "c": 900 }))
        .await;
    assert_eq!(app.next().await, closed(900));
    // A number that isn't one is the runtime's to pass over, as any message it doesn't know.
    app.send(0, json!({ "type": "open-window", "c": 0 })).await;
    assert_eq!(pipe.said.recv().await.unwrap()["c"], json!(0));
}

#[tokio::test]
async fn holds_only_so_much_for_a_connection_nobody_serves_yet() {
    let (mut app, mut pipe) = started();
    app.send(0, json!({ "type": "open-window", "c": 3 })).await;
    app.send(0, json!({ "type": "open-window", "c": 4 })).await;
    let _three = pipe.clients.recv().await.unwrap();
    let mut four = pipe.clients.recv().await.unwrap();
    // Being served, it takes as many as come.
    app.send(4, json!([0])).await;
    assert!(four.incoming.next().await.unwrap().is_some());
    for _ in 0..40 {
        app.send(4, json!([0])).await;
    }
    for _ in 0..33 {
        app.send(3, json!([0])).await;
    }
    assert_eq!(app.next().await, closed(3));
    for _ in 0..40 {
        assert!(four.incoming.next().await.unwrap().is_some());
    }
}

#[tokio::test]
async fn a_frame_too_long_closes_its_connection_alone() {
    let (mut app, mut pipe) = started();
    app.send(0, json!({ "type": "open-window", "c": 5 })).await;
    let _five = pipe.clients.recv().await.unwrap();
    let length = MAX_FRAME as u32 + 1;
    app.raw(5, length, &[]).await;
    assert_eq!(app.next().await, closed(5));
    let mut left = length as usize;
    while left > 0 {
        let part = left.min(1024 * 1024);
        app.0.write_all(&vec![b' '; part]).await.unwrap();
        left -= part;
    }
    app.send(0, json!({ "type": "online" })).await;
    assert!(pipe.said.recv().await.is_some());
}

#[tokio::test]
async fn ends_with_the_app_or_out_of_step() {
    for broken in [None, Some((0u32, b"".as_slice())), Some((2, b"no"))] {
        let (mut app, mut pipe) = started();
        app.send(0, json!({ "type": "open-window", "c": 6 })).await;
        let mut six = pipe.clients.recv().await.unwrap();
        match broken {
            None => drop(app),
            Some((length, body)) => app.raw(0, length, body).await,
        }
        timeout(Duration::from_secs(5), pipe.control.gone())
            .await
            .unwrap();
        assert!(pipe.said.recv().await.is_none());
        assert!(six.incoming.next().await.unwrap().is_none());
    }
}
