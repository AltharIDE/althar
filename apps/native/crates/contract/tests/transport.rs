//! The transport against a workspace played here, over a socket pair, as the runtime's private socket and Effect's RPC
//! server speak (apiSocket.ts, RpcServer): the handshake, many calls in flight answered in any order, failures, streams
//! that go on only as their chunks are acknowledged, stopping one, and closing.

// Over a Unix socket pair, with a profile's permissions as Unix has them: not on Windows, where a profile's socket is a
// named pipe this client doesn't open yet (transport/local.rs).
#![cfg(unix)]

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use althar_contract::transport::Connection;
use althar_contract::wire;
use althar_contract::*;
use futures_lite::future::{block_on, poll_once};
use serde_json::{Value, json};

const HOME: &str = "home_00000000000000000000000000000001";
const SECRET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The workspace's end, read and written plainly: the tests say what it does.
struct Workspace {
    socket: UnixStream,
}

impl Workspace {
    fn read(&mut self) -> Option<Value> {
        let mut length = [0u8; 4];
        self.socket.read_exact(&mut length).ok()?;
        let mut body = vec![0u8; u32::from_be_bytes(length) as usize];
        self.socket.read_exact(&mut body).ok()?;
        Some(wire::decode_json(&body).expect("the client writes the wire's JSON"))
    }

    fn write(&mut self, message: &Value) {
        self.write_body(&wire::encode_json(message).unwrap());
    }

    /// A frame of whatever body, as a hostile workspace might send.
    fn write_body(&mut self, body: &[u8]) {
        let _ = self.socket.write_all(&(body.len() as u32).to_be_bytes());
        let _ = self.socket.write_all(body);
    }

    fn identity(role: &str) -> Value {
        json!({
            "workspaceId": HOME,
            "actorId": format!("act_{}", "1".repeat(32)),
            "deviceId": format!("dev_{}", "2".repeat(32)),
            "role": role,
        })
    }

    /// Takes the Hello, says who it took the connection for, and that the RPC server is ready.
    fn shake(&mut self) {
        let hello = self.read().unwrap();
        assert_eq!(hello["type"], "Hello");
        assert_eq!(hello["workspaceId"], HOME);
        assert_eq!(hello["apiVersion"], API_VERSION);
        assert_eq!(hello["auth"], json!({ "kind": "secret", "secret": SECRET }));
        self.write(&json!({ "type": "Authenticated", "identity": Workspace::identity("socket"), "apiVersion": API_VERSION }));
        self.write(&json!([0]));
    }

    /// The next request, its id and what it asked.
    fn request(&mut self) -> (u64, Value) {
        let message = self.read().expect("a request");
        assert_eq!(message[0], 0, "{message}");
        let request = message[1].clone();
        assert_eq!(request["_tag"], "Request", "{request}");
        assert_eq!(
            request["headers"][0],
            json!(["x-althar-api-version", API_VERSION.to_string()])
        );
        (request["id"].as_u64().unwrap(), request)
    }

    fn succeed(&mut self, id: u64, value: Value) {
        self.write(&json!([1, { "_tag": "Exit", "requestId": id, "exit": { "_tag": "Success", "value": value } }]));
    }

    fn fail(&mut self, id: u64, cause: Value) {
        self.write(&json!([1, { "_tag": "Exit", "requestId": id, "exit": { "_tag": "Failure", "cause": [cause] } }]));
    }
}

/// A connection to a workspace that does what `play` says, with its driver running on a thread of its own.
fn connect(play: impl FnOnce(Workspace) + Send + 'static) -> (Connection, thread::JoinHandle<()>) {
    let (client, workspace) = UnixStream::pair().unwrap();
    let played = thread::spawn(move || {
        let mut workspace = Workspace { socket: workspace };
        workspace.shake();
        play(workspace);
    });
    let socket = async_net::unix::UnixStream::try_from(client).unwrap();
    let handshake = Handshake::Secret {
        workspace_id: HOME.into(),
        secret: SECRET.into(),
    };
    let (connection, driver, identity) =
        block_on(Connection::open(socket.clone(), socket, handshake)).unwrap();
    assert_eq!(identity.unwrap().workspace_id, HOME);
    driver.run_on_thread("althar-test-connection").unwrap();
    (connection, played)
}

fn status(app: &str) -> Value {
    json!({ "apiVersion": API_VERSION, "appVersion": app, "agents": [] })
}

#[test]
fn answers_many_calls_in_flight_in_whatever_order_they_come() {
    let (connection, played) = connect(|mut workspace| {
        let requests: Vec<_> = (0..50).map(|_| workspace.request()).collect();
        // Last asked, first answered.
        for (id, request) in requests.into_iter().rev() {
            assert_eq!(request["tag"], "Status");
            workspace.succeed(id, status(&format!("app-{id}")));
        }
    });
    let client = Client::unchecked(connection);
    let answers: Vec<_> = (0..50)
        .map(|_| client.status(StatusPayload::default()))
        .collect();
    for (at, answer) in answers.into_iter().enumerate() {
        let status = block_on(answer).unwrap();
        assert_eq!(status.app_version, format!("app-{at}"));
        assert_eq!(status.api_version.get(), API_VERSION as f64);
    }
    played.join().unwrap();
}

#[test]
fn sends_a_call_as_it_is_made_whether_or_not_its_answer_is_waited_on() {
    let (asked, heard) = mpsc::channel();
    let (connection, played) = connect(move |mut workspace| {
        let (id, request) = workspace.request();
        asked.send(request["tag"].clone()).unwrap();
        workspace.succeed(id, Value::Null);
    });
    let client = Client::unchecked(connection);
    drop(client.stop_session(StopSessionPayload {
        command_id: format!("cmd_{}", "f".repeat(32)),
        thread_id: "th".into(),
        ..Default::default()
    }));
    assert_eq!(
        heard.recv_timeout(Duration::from_secs(5)).unwrap(),
        "StopSession"
    );
    played.join().unwrap();
}

#[test]
fn fails_with_the_workspace_s_error_and_its_code() {
    let (connection, played) = connect(|mut workspace| {
        let (id, _) = workspace.request();
        workspace.fail(
            id,
            json!({ "_tag": "Fail", "error": {
                "_tag": "ApiError", "reason": "ApiVersionMismatch", "message": "Update this one.",
                "code": { "_tag": "ApiVersionMismatch", "runtimeVersion": 3, "clientVersion": 2 },
                "runtimeVersion": 3, "clientVersion": 2,
            }}),
        );
        let (id, _) = workspace.request();
        workspace.fail(
            id,
            json!({ "_tag": "Die", "defect": { "name": "Error", "message": "unused" } }),
        );
        let (id, _) = workspace.request();
        workspace.fail(id, json!({ "_tag": "Interrupt", "fiberId": null }));
    });
    let client = Client::unchecked(connection);
    let refused = block_on(client.status(StatusPayload::default())).unwrap_err();
    assert_eq!(refused.reason, "ApiVersionMismatch");
    assert!(
        matches!(&refused.code, Some(ErrorCode::ApiVersionMismatch(code)) if code.runtime_version == 3)
    );
    let died = block_on(client.status(StatusPayload::default())).unwrap_err();
    assert_eq!(died.code_name().as_deref(), Some("RequestFailed"));
    assert!(died.detail.unwrap().contains("unused"));
    let interrupted = block_on(client.status(StatusPayload::default())).unwrap_err();
    assert_eq!(interrupted.reason, "Interrupted");
    played.join().unwrap();
}

#[test]
fn fails_a_call_whose_answer_does_not_read_and_goes_on() {
    let (connection, played) = connect(|mut workspace| {
        let (id, _) = workspace.request();
        workspace.succeed(id, json!({ "apiVersion": "two" }));
        let (id, _) = workspace.request();
        workspace.succeed(id, status("after"));
    });
    let client = Client::unchecked(connection);
    let unread = block_on(client.status(StatusPayload::default())).unwrap_err();
    assert_eq!(unread.code_name().as_deref(), Some("RequestFailed"));
    assert_eq!(
        block_on(client.status(StatusPayload::default()))
            .unwrap()
            .app_version,
        "after"
    );
    played.join().unwrap();
}

#[test]
fn streams_a_chunk_at_a_time_each_sent_only_once_the_last_was_taken() {
    let (connection, played) = connect(|mut workspace| {
        let (id, request) = workspace.request();
        assert_eq!(request["tag"], "WatchLive");
        for at in 0..5 {
            let event =
                json!({ "_tag": "Context", "threadId": format!("th{at}"), "size": at, "used": 1 });
            workspace.write(&json!([1, { "_tag": "Chunk", "requestId": id, "values": [event] }]));
            // The server sends nothing more until the client says it took this one.
            assert_eq!(
                workspace.read().unwrap(),
                json!([0, { "_tag": "Ack", "requestId": id }])
            );
        }
        workspace.succeed(id, Value::Null);
    });
    let client = Client::unchecked(connection);
    let mut live = client.watch_live(WatchLivePayload::default());
    let mut heard = Vec::new();
    while let Some(chunk) = block_on(live.next_chunk()) {
        for event in chunk.unwrap() {
            heard.push(event);
        }
    }
    assert_eq!(heard.len(), 5);
    assert!(
        matches!(&heard[4], HeardLiveLaneEvent::Context(context) if context.thread_id == "th4")
    );
    played.join().unwrap();
}

#[test]
fn stops_a_stream_when_it_is_dropped() {
    let (stopped, heard) = mpsc::channel();
    let (connection, played) = connect(move |mut workspace| {
        let (id, _) = workspace.request();
        let event = json!({ "_tag": "Context", "threadId": "th", "size": 1, "used": 1 });
        workspace.write(&json!([1, { "_tag": "Chunk", "requestId": id, "values": [event] }]));
        assert_eq!(workspace.read().unwrap()[1]["_tag"], "Ack");
        workspace.write(&json!([1, { "_tag": "Chunk", "requestId": id, "values": [event] }]));
        // Either the second's acknowledgement, then the interruption, or the interruption alone.
        let mut said = workspace.read().unwrap();
        if said[1]["_tag"] == "Ack" {
            said = workspace.read().unwrap();
        }
        stopped.send(said).unwrap();
        // The server ends a stream it's told to stop; the client no longer waits on it.
        workspace.fail(id, json!({ "_tag": "Interrupt", "fiberId": null }));
    });
    let client = Client::unchecked(connection);
    let mut live = client.watch_live(WatchLivePayload::default());
    assert_eq!(block_on(live.next_chunk()).unwrap().unwrap().len(), 1);
    drop(live);
    let said = heard.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(said[1]["_tag"], "Interrupt");
    played.join().unwrap();
}

#[test]
fn says_it_is_closing_and_fails_what_still_waits() {
    let (closing, heard) = mpsc::channel();
    let (connection, played) = connect(move |mut workspace| {
        let _ = workspace.request();
        // Never answered: the client closes.
        closing.send(workspace.read()).unwrap();
        // And then the stream ends.
        closing.send(workspace.read()).unwrap();
    });
    let waiting = Client::unchecked(connection.clone()).status(StatusPayload::default());
    connection.close();
    assert_eq!(
        heard.recv_timeout(Duration::from_secs(5)).unwrap(),
        Some(json!([1]))
    );
    assert_eq!(heard.recv_timeout(Duration::from_secs(5)).unwrap(), None);
    assert_eq!(
        block_on(waiting).unwrap_err().code_name().as_deref(),
        Some("ConnectionClosed")
    );
    let after =
        block_on(Client::unchecked(connection).status(StatusPayload::default())).unwrap_err();
    assert_eq!(after.code_name().as_deref(), Some("ConnectionClosed"));
    played.join().unwrap();
}

#[test]
fn closes_once_the_last_handle_is_gone() {
    let (closing, heard) = mpsc::channel();
    let (connection, played) =
        connect(move |mut workspace| closing.send(workspace.read()).unwrap());
    let client = Client::unchecked(connection);
    let clone = client.clone();
    drop(client);
    assert!(
        heard.recv_timeout(Duration::from_millis(200)).is_err(),
        "closed while a clone was held"
    );
    drop(clone);
    assert_eq!(
        heard.recv_timeout(Duration::from_secs(5)).unwrap(),
        Some(json!([1]))
    );
    played.join().unwrap();
}

#[test]
fn fails_what_waits_when_the_workspace_goes() {
    let (connection, played) = connect(|mut workspace| {
        let _ = workspace.request();
        drop(workspace);
    });
    let client = Client::unchecked(connection);
    let gone = block_on(client.status(StatusPayload::default())).unwrap_err();
    assert_eq!(gone.code_name().as_deref(), Some("ConnectionClosed"));
    played.join().unwrap();
    let mut changes = client.watch_live(WatchLivePayload::default());
    let refused = block_on(changes.next_chunk()).unwrap().unwrap_err();
    assert_eq!(refused.code_name().as_deref(), Some("ConnectionClosed"));
    assert!(block_on(changes.next_chunk()).is_none());
}

#[test]
fn closes_on_a_frame_past_its_limit() {
    let (connection, played) = connect(|mut workspace| {
        let _ = workspace.request();
        workspace
            .socket
            .write_all(&(200u32 * 1024 * 1024).to_be_bytes())
            .unwrap();
        // The client goes without reading it.
        let _ = workspace.read();
    });
    let client = Client::unchecked(connection);
    let refused = block_on(client.status(StatusPayload::default())).unwrap_err();
    assert_eq!(refused.code_name().as_deref(), Some("ConnectionClosed"));
    assert!(refused.detail.unwrap().contains("past"));
    played.join().unwrap();
}

#[test]
fn puts_a_read_nobody_waits_on_in_the_background_lane_where_its_rules_let_it() {
    let background = generated::calls::CALLS
        .iter()
        .find(|rules| rules.lane == Lane::Background)
        .unwrap();
    let (lanes, heard) = mpsc::channel();
    let (connection, played) = connect(move |mut workspace| {
        for _ in 0..2 {
            let (id, request) = workspace.request();
            lanes.send(request["headers"].clone()).unwrap();
            workspace.fail(id, json!({ "_tag": "Interrupt", "fiberId": null }));
        }
    });
    let answer: Answer<Value> = connection.request(background.tag, json!({}), Lane::Background);
    let _ = block_on(answer);
    let answer: Answer<Value> = connection.request(background.tag, json!({}), Lane::Immediate);
    let _ = block_on(answer);
    assert_eq!(
        heard.recv().unwrap()[1],
        json!(["x-althar-lane", "background"])
    );
    assert_eq!(heard.recv().unwrap().as_array().unwrap().len(), 1);
    played.join().unwrap();
}

#[test]
fn refuses_a_call_the_workspace_lacks_before_it_goes() {
    let (connection, played) = connect(|mut workspace| {
        let (id, request) = workspace.request();
        assert_eq!(request["tag"], "GetConnectionInfo");
        assert_eq!(request["payload"], json!({}));
        let socket_calls: Vec<_> = generated::calls::CALLS
            .iter()
            .filter(|rules| rules.socket)
            .map(|rules| rules.tag)
            .collect();
        let has: Vec<_> = generated::calls::CALLS
            .iter()
            .map(|rules| rules.tag)
            .filter(|tag| *tag != "Status")
            .collect();
        workspace.succeed(
            id,
            json!({
                "identity": Workspace::identity("socket"),
                "hostDeviceId": format!("dev_{}", "2".repeat(32)),
                "apiVersion": API_VERSION,
                "appVersion": "1.0.0",
                "positions": { "workspaceId": HOME, "logs": [] },
                "calls": socket_calls,
                "has": has,
            }),
        );
        // Nothing more is asked: the call it lacks never went.
        assert_eq!(workspace.read(), Some(json!([1])));
    });
    let identity = serde_json::from_value(Workspace::identity("socket")).unwrap();
    let client = block_on(Client::new(connection, Some(&identity))).unwrap();
    assert_eq!(client.info().unwrap().app_version, "1.0.0");
    let lacked = block_on(client.status(StatusPayload::default())).unwrap_err();
    assert_eq!(lacked.code_name().as_deref(), Some("WorkspaceLacks"));
    assert!(
        matches!(lacked.code, Some(ErrorCode::WorkspaceLacks(ref code)) if code.call == "Status")
    );
    drop(client);
    played.join().unwrap();
}

#[test]
fn refuses_a_workspace_that_takes_it_for_someone_else_or_speaks_another_version() {
    for (answer, refused) in [
        (
            json!({ "type": "Authenticated", "identity": Workspace::identity("window"), "apiVersion": API_VERSION }),
            "DeviceRefused",
        ),
        (
            json!({ "type": "Authenticated", "identity": Workspace::identity("socket"), "apiVersion": API_VERSION + 1 }),
            "ApiVersionMismatch",
        ),
        (json!({ "type": "Refused" }), "DeviceRefused"),
    ] {
        let (client, workspace) = UnixStream::pair().unwrap();
        let played = thread::spawn(move || {
            let mut workspace = Workspace { socket: workspace };
            workspace.read();
            workspace.write(&answer);
            workspace.write(&json!([0]));
        });
        let socket = async_net::unix::UnixStream::try_from(client).unwrap();
        let handshake = Handshake::Secret {
            workspace_id: HOME.into(),
            secret: SECRET.into(),
        };
        let error = block_on(Connection::open(socket.clone(), socket, handshake))
            .err()
            .unwrap();
        assert_eq!(error.code_name().as_deref(), Some(refused));
        played.join().unwrap();
    }
}

/// The client's end of a socket pair, and the workspace's.
fn pair() -> (async_net::unix::UnixStream, Workspace) {
    let (client, workspace) = UnixStream::pair().unwrap();
    (
        async_net::unix::UnixStream::try_from(client).unwrap(),
        Workspace { socket: workspace },
    )
}

#[test]
fn waits_for_a_runtime_the_app_started_as_long_as_its_stream_lasts() {
    // A workspace already running has ten seconds to be ready; a runtime the app starts, however long it takes to open.
    let secret = Handshake::Secret {
        workspace_id: HOME.into(),
        secret: SECRET.into(),
    };
    assert_eq!(secret.deadline(), Some(Duration::from_secs(10)));
    assert_eq!(Handshake::Trusted.deadline(), None);

    // Ready late, with nothing said before: the connection is the app's by how it was made, so it names nobody.
    let (socket, mut workspace) = pair();
    let played = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        workspace.write(&json!([0]));
        let (id, request) = workspace.request();
        assert_eq!(request["tag"], "Status");
        workspace.succeed(id, status("late"));
    });
    let (connection, driver, identity) =
        block_on(Connection::open(socket.clone(), socket, Handshake::Trusted)).unwrap();
    assert!(identity.is_none());
    driver.run_on_thread("althar-test-connection").unwrap();
    let status = block_on(Client::unchecked(connection).status(StatusPayload::default())).unwrap();
    assert_eq!(status.app_version, "late");
    played.join().unwrap();

    // A launch that dies ends its stream, and the wait with it.
    let (socket, workspace) = pair();
    drop(workspace);
    let error = block_on(Connection::open(socket.clone(), socket, Handshake::Trusted))
        .err()
        .unwrap();
    assert_eq!(error.code_name().as_deref(), Some("ConnectionClosed"));
}

#[test]
fn gives_up_on_a_workspace_not_ready_by_the_deadline_it_is_given() {
    let (socket, workspace) = pair();
    let deadline = Some(Duration::from_millis(100));
    let error = block_on(Connection::open_within(
        socket.clone(),
        socket,
        Handshake::Trusted,
        deadline,
    ))
    .err()
    .unwrap();
    assert_eq!(
        error.detail.as_deref(),
        Some("the workspace didn't answer in time")
    );
    drop(workspace);
}

#[test]
fn reads_a_profile_s_endpoint_only_where_nobody_else_could_have_written_it() {
    use std::os::unix::fs::PermissionsExt as _;

    let profile = tempfile::tempdir().unwrap();
    let api = profile.path().join("api");
    std::fs::create_dir(&api).unwrap();
    std::fs::set_permissions(profile.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::set_permissions(&api, std::fs::Permissions::from_mode(0o700)).unwrap();
    let endpoint = api.join("endpoint.json");
    let describe = |api_version: i64| json!({ "protocol": 1, "homeId": HOME, "apiVersion": api_version, "address": "/tmp/nowhere.sock", "secret": SECRET });
    let read = |expected: Option<&str>| transport::local::read_endpoint(profile.path(), expected);

    // Nothing written: nothing listens.
    assert_eq!(
        read(None).unwrap_err().why.as_deref(),
        Some("not_listening")
    );
    std::fs::write(&endpoint, describe(API_VERSION).to_string()).unwrap();
    std::fs::set_permissions(&endpoint, std::fs::Permissions::from_mode(0o600)).unwrap();
    let found = read(Some(HOME)).unwrap();
    assert_eq!(found.workspace_id, HOME);
    assert!(!format!("{found:?}").contains(SECRET));
    assert_eq!(
        read(Some("home_ffffffffffffffffffffffffffffffff"))
            .unwrap_err()
            .reason,
        "HomeMismatch"
    );

    // Another version is told apart from a description that isn't safe.
    std::fs::write(&endpoint, describe(API_VERSION + 1).to_string()).unwrap();
    assert_eq!(
        read(None).unwrap_err().code_name().as_deref(),
        Some("ApiVersionMismatch")
    );

    // Readable by others, a folder others may write in, or a link: refused.
    std::fs::write(&endpoint, describe(API_VERSION).to_string()).unwrap();
    std::fs::set_permissions(&endpoint, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(read(None).unwrap_err().reason, "UnsafeEndpoint");
    std::fs::set_permissions(&endpoint, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::set_permissions(&api, std::fs::Permissions::from_mode(0o750)).unwrap();
    assert_eq!(read(None).unwrap_err().reason, "UnsafeEndpoint");
    std::fs::set_permissions(&api, std::fs::Permissions::from_mode(0o700)).unwrap();
    let elsewhere = profile.path().join("elsewhere.json");
    std::fs::rename(&endpoint, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &endpoint).unwrap();
    assert_eq!(read(None).unwrap_err().reason, "UnsafeEndpoint");
    assert!(transport::local::read_endpoint(std::path::Path::new("relative"), None).is_err());
}

#[test]
fn says_nothing_listens_where_a_crashed_launch_left_its_description() {
    use std::os::unix::fs::PermissionsExt as _;

    let profile = tempfile::tempdir().unwrap();
    let api = profile.path().join("api");
    std::fs::create_dir(&api).unwrap();
    std::fs::set_permissions(profile.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::set_permissions(&api, std::fs::Permissions::from_mode(0o700)).unwrap();
    let gone = profile.path().join("gone.sock");
    let description = json!({ "protocol": 1, "homeId": HOME, "apiVersion": API_VERSION, "address": gone, "secret": SECRET });
    std::fs::write(api.join("endpoint.json"), description.to_string()).unwrap();
    std::fs::set_permissions(
        api.join("endpoint.json"),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let refused = block_on(Client::connect_local(
        profile.path(),
        None,
        |_| unreachable!(),
    ))
    .err()
    .unwrap();
    assert_eq!(refused.why.as_deref(), Some("not_listening"));
}

#[test]
fn ends_what_waits_when_its_driver_is_dropped() {
    // An executor shutting down drops what it runs: what waits on a connection nobody drives any more fails, rather than
    // waiting for ever.
    let (socket, mut workspace) = pair();
    workspace.write(&json!([0]));
    let (connection, mut driver, _) =
        block_on(Connection::open(socket.clone(), socket, Handshake::Trusted)).unwrap();
    let client = Client::unchecked(connection);
    let waiting = client.status(StatusPayload::default());
    let mut changes = client.watch_live(WatchLivePayload::default());
    // It runs a while, sending what was asked, and then it's dropped.
    assert!(block_on(poll_once(&mut driver)).is_none());
    drop(driver);
    let ended = block_on(waiting).unwrap_err();
    assert_eq!(ended.code_name().as_deref(), Some("ConnectionClosed"));
    assert_eq!(
        ended.detail.as_deref(),
        Some("the connection's driver was dropped")
    );
    assert!(block_on(changes.next_chunk()).unwrap().is_err());
    // And a call made after fails at once.
    assert!(block_on(client.status(StatusPayload::default())).is_err());
    assert_eq!(workspace.request().1["tag"], "Status");

    // Dropped before it ever ran, the same.
    let (socket, mut workspace) = pair();
    workspace.write(&json!([0]));
    let (connection, driver, _) =
        block_on(Connection::open(socket.clone(), socket, Handshake::Trusted)).unwrap();
    let waiting = Client::unchecked(connection).status(StatusPayload::default());
    drop(driver);
    assert_eq!(
        block_on(waiting).unwrap_err().code_name().as_deref(),
        Some("ConnectionClosed")
    );
}

#[test]
fn gives_up_on_a_workspace_that_does_not_say_what_it_has_in_time() {
    let (socket, mut workspace) = pair();
    workspace.write(&json!([0]));
    let (connection, driver, _) =
        block_on(Connection::open(socket.clone(), socket, Handshake::Trusted)).unwrap();
    driver.run_on_thread("althar-test-connection").unwrap();
    // It takes the question, and never answers it.
    let deadline = Some(Duration::from_millis(100));
    let refused = block_on(Client::new_within(connection, None, deadline))
        .err()
        .unwrap();
    assert_eq!(refused.reason, "HostUnavailable");
    assert_eq!(
        refused.message,
        "The authenticated workspace did not answer its API identity check."
    );
    assert_eq!(workspace.request().1["tag"], "GetConnectionInfo");
}

#[test]
fn refuses_to_send_a_number_json_would_carry_as_null() {
    let (connection, played) = connect(|mut workspace| {
        // Only the call after it arrives.
        let (id, request) = workspace.request();
        assert_eq!(request["tag"], "Status");
        workspace.succeed(id, status("after"));
    });
    #[derive(serde::Serialize)]
    struct Measured {
        size: f64,
    }
    let refused = block_on(connection.request::<Value, _>(
        "Status",
        Measured { size: f64::NAN },
        Lane::Immediate,
    ))
    .unwrap_err();
    assert_eq!(refused.code_name().as_deref(), Some("RequestFailed"));
    assert!(refused.detail.unwrap().contains("isn't finite"));
    let after = block_on(Client::unchecked(connection).status(StatusPayload::default())).unwrap();
    assert_eq!(after.app_version, "after");
    played.join().unwrap();
    // Where the contract lets a number be NaN, it says it as text; where it doesn't, it's refused.
    assert!(wire::check_finite(&wire::Float(f64::NAN)).is_ok());
    assert!(wire::check_finite(&CollectionPlaceItem::Number(f64::INFINITY)).is_err());
    assert!(wire::check_finite(&CollectionPlaceItem::Number(0.5)).is_ok());
}

#[test]
fn ends_the_connection_on_a_frame_nested_past_any_stack() {
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    // Said as the workspace's ready, the connection doesn't open.
    let ready = format!(r#"{{"version":{deep},"data":{{"type":"array","value":[0]}}}}"#);
    let (socket, mut workspace) = pair();
    let played = thread::spawn(move || workspace.write_body(ready.as_bytes()));
    assert!(block_on(Connection::open(socket.clone(), socket, Handshake::Trusted)).is_err());
    played.join().unwrap();
    // Said after, what waits fails and the connection ends.
    let frame = format!(r#"{{"version":{deep},"data":null}}"#);
    let (connection, played) = connect(move |mut workspace| {
        let _ = workspace.request();
        workspace.write_body(frame.as_bytes());
        let _ = workspace.read();
    });
    let refused =
        block_on(Client::unchecked(connection).status(StatusPayload::default())).unwrap_err();
    assert_eq!(refused.code_name().as_deref(), Some("ConnectionClosed"));
    played.join().unwrap();
}
