//! What the server does over time, which its answers alone don't show: who is let in and until when, calls that go on or
//! stop as their agent leaves, sessions side by side, and its end. The TypeScript's is held to the same with real clients
//! (packages/runtime/tests/agents/tools/toolClients.test.ts).

#[path = "support/made.rs"]
mod made;
#[path = "support/raw.rs"]
mod raw;
#[path = "support/mod.rs"]
mod support;

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use althar_rules::json::Json;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::server::Granted;
use futures_util::FutureExt;
use made::Made;
use raw::{Raw, bytes_of, exchange, read};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Running {
    made: Made,
    background: Background,
    scope: Scope,
}

async fn running() -> Running {
    let background = Background::new(SystemClock::shared());
    let scope = Scope::new();
    let made = made::server(&background, &scope).await;
    Running {
        made,
        background,
        scope,
    }
}

impl Running {
    fn grant(&self, thread: &str) -> Granted {
        let access = made::session(Role::Lead, thread);
        self.made.server.grant(access, None).unwrap()
    }

    async fn ask(&self, granted: &Granted, asked: Value) -> Raw {
        let sent = bytes(&asked, &granted.authorization());
        exchange(self.made.server.port(), &sent).await
    }

    /// Waits until a call has come to something: it is what is tested, so a call that never does fails here.
    async fn until(&self, said: &str) {
        let waiting = async {
            while !self.made.waits.has(said) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let waited = tokio::time::timeout(Duration::from_secs(20), waiting).await;
        assert!(waited.is_ok(), "not {said}: {:?}", self.made.waits.log);
    }

    async fn connect(&self) -> TcpStream {
        let port = self.made.server.port();
        TcpStream::connect(("127.0.0.1", port)).await.unwrap()
    }
}

fn bytes(asked: &Value, authorization: &str) -> Vec<u8> {
    let asked: Json = serde_json::from_value(asked.clone()).unwrap();
    bytes_of(&asked, Some(authorization))
}

fn call(name: &str, input: Value) -> Value {
    json!({ "body": { "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": input } } })
}

fn ping() -> Value {
    json!({ "body": { "jsonrpc": "2.0", "id": 1, "method": "ping" } })
}

#[tokio::test]
async fn a_token_opens_nothing_once_its_session_ends() {
    let here = running().await;
    let (one, other) = (here.grant("one"), here.grant("other"));
    let old = one.authorization();
    assert_ne!(old, other.authorization());
    assert_eq!(old.len(), "Bearer ".len() + 48);
    assert!(here.ask(&one, ping()).await.head[0].contains(" 200 "));
    // A connection its agent keeps is no way round it.
    let mut kept = here.connect().await;
    let asks = bytes(&ping(), &old);
    kept.write_all(&asks).await.unwrap();
    let patience = Duration::from_secs(5);
    assert!(read(&mut kept, false, patience).await.head[0].contains(" 200 "));
    drop(one);
    kept.write_all(&asks).await.unwrap();
    assert!(read(&mut kept, false, patience).await.head[0].contains(" 401 "));
    assert!(here.ask(&other, ping()).await.head[0].contains(" 200 "));
    here.scope.close().await;
}

#[tokio::test]
async fn a_token_is_in_nothing_said_of_a_session() {
    let here = running().await;
    let one = here.grant("one");
    let secret = one.authorization().replace("Bearer ", "");
    assert!(!format!("{one:?}").contains(&secret));
    here.scope.close().await;
}

/// The TypeScript asks only for the token; a page in a browser that had one could reach it.
#[tokio::test]
async fn only_this_computer_s_own_names_are_answered() {
    let here = running().await;
    let one = here.grant("one");
    let port = here.made.server.port();
    let with = async |name: &str, value: Option<&str>| {
        let mut asked = ping();
        asked["headers"] = json!({ name: value });
        here.ask(&one, asked).await
    };
    for host in [
        "127.0.0.1",
        "localhost",
        "LOCALHOST:80",
        "[::1]:9",
        &format!("127.0.0.1:{port}"),
    ] {
        assert!(
            with("host", Some(host)).await.head[0].contains(" 200 "),
            "{host}"
        );
    }
    for host in [
        "example.com",
        "127.0.0.1.example.com:80",
        "localhost.example.com",
        "127.0.0.2",
        "::1",
        "",
    ] {
        let answered = with("host", Some(host)).await;
        assert!(answered.head[0].contains(" 403 "), "{host}: {answered:?}");
    }
    for origin in [
        "http://localhost:3000",
        "http://127.0.0.1",
        "http://[::1]:5173",
    ] {
        assert!(
            with("origin", Some(origin)).await.head[0].contains(" 200 "),
            "{origin}"
        );
    }
    for origin in [
        "https://example.com",
        "null",
        "http://localhost.example.com",
        "file://",
        "",
    ] {
        let answered = with("origin", Some(origin)).await;
        assert!(answered.head[0].contains(" 403 "), "{origin}: {answered:?}");
        assert!(
            answered.body.contains("Invalid Origin header"),
            "{answered:?}"
        );
    }
    here.scope.close().await;
}

#[tokio::test]
async fn a_call_goes_on_though_its_agent_leaves_unless_its_tool_stops_with_it() {
    let here = running().await;
    let one = here.grant("one");
    for tool in ["wait_on", "wait_with"] {
        let mut socket = here.connect().await;
        let asked = call(tool, json!({ "name": tool }));
        socket
            .write_all(&bytes(&asked, &one.authorization()))
            .await
            .unwrap();
        here.until(&format!("{tool} began")).await;
    }
    here.until("wait_with stopped").await;
    assert!(!here.made.waits.has("wait_on stopped"));
    here.made.waits.go("wait_on").cancel();
    here.until("wait_on ended").await;
    // The thread keeps both: what the one that stopped was given is private, and it is kept as one that failed.
    here.background.settled().await;
    let told = async {
        while here.made.knows.told.lock().unwrap().len() < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), told)
        .await
        .unwrap();
    let told: Vec<String> = (here.made.knows.told.lock().unwrap().iter())
        .map(althar_tools::json::written)
        .collect();
    assert!(told[0].contains(r#""tool":"wait_with","input":{},"error":"Althar could not do that"#));
    assert!(told[1].ends_with(r#""tool":"wait_on","input":{"name":"wait_on"}}"#));
    here.scope.close().await;
}

#[tokio::test]
async fn two_sessions_and_two_calls_of_one_are_answered_side_by_side() {
    let here = running().await;
    let (one, other) = (here.grant("one"), here.grant("other"));
    let waits = |name: &str| call("wait_on", json!({ "name": name }));
    let mut first = here.connect().await;
    first
        .write_all(&bytes(&waits("first"), &one.authorization()))
        .await
        .unwrap();
    here.until("first began").await;
    for (session, thread) in [(&one, "one"), (&other, "other")] {
        let said = here.ask(session, call("who_calls", json!({}))).await;
        assert!(
            said.body.contains(&format!("lead, {thread}, task, turn")),
            "{said:?}"
        );
    }
    here.made.waits.go("first").cancel();
    let said = read(&mut first, false, Duration::from_secs(5)).await;
    assert!(said.body.contains("Waited for first."), "{said:?}");
    here.scope.close().await;
}

#[tokio::test]
async fn what_a_session_waits_for_first_can_refuse_its_calls() {
    let here = running().await;
    let access = made::session(Role::Lead, "one");
    let refuses =
        Arc::new(|| async { Err(Failure::Refused("Its folder is away.".to_owned())) }.boxed());
    let one = here.made.server.grant(access, Some(refuses)).unwrap();
    let said = here.ask(&one, call("who_calls", json!({}))).await;
    assert!(
        said.body
            .contains(r#""text":"Its folder is away."}],"isError":true"#),
        "{said:?}"
    );
    // It is for calls alone.
    assert!(
        here.ask(&one, ping())
            .await
            .body
            .contains(r#"{"result":{}"#)
    );
    here.scope.close().await;
}

/// As the TypeScript's quitting.test.ts: nothing waits for an agent, and none is answered then.
#[tokio::test]
async fn it_ends_at_once_with_requests_and_calls_under_way() {
    let here = running().await;
    let one = here.grant("one");
    let mut half = here.connect().await;
    half.write_all(b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\n")
        .await
        .unwrap();
    let mut listening = here.connect().await;
    let listens = json!({ "method": "GET", "headers": { "accept": "text/event-stream" } });
    listening
        .write_all(&bytes(&listens, &one.authorization()))
        .await
        .unwrap();
    let mut calling = here.connect().await;
    let asked = call("wait_on", json!({ "name": "held" }));
    calling
        .write_all(&bytes(&asked, &one.authorization()))
        .await
        .unwrap();
    here.until("held began").await;
    let ended = tokio::time::timeout(Duration::from_secs(5), here.scope.close()).await;
    assert!(ended.is_ok());
    assert!(here.made.waits.has("held stopped"));
    let mut heard = Vec::new();
    let _ = half.read_to_end(&mut heard).await;
    assert_eq!(heard, b"");
    for mut socket in [listening, calling] {
        let mut heard = Vec::new();
        let _ = socket.read_to_end(&mut heard).await;
        assert!(!String::from_utf8(heard).unwrap().contains("data:"));
    }
    assert!(
        TcpStream::connect(("127.0.0.1", here.made.server.port()))
            .await
            .is_err()
    );
}

/// Nothing takes a call for background work left behind: a test that settles doesn't wait for an agent.
#[tokio::test]
async fn a_call_that_waits_leaves_the_runtime_settled() {
    let here = running().await;
    let one = here.grant("one");
    let mut calling = here.connect().await;
    let asked = call("wait_on", json!({ "name": "held" }));
    calling
        .write_all(&bytes(&asked, &one.authorization()))
        .await
        .unwrap();
    here.until("held began").await;
    let settled = tokio::time::timeout(Duration::from_secs(5), here.background.settled()).await;
    assert!(settled.is_ok());
    here.scope.close().await;
}

/// A tool this host has nothing for is neither listed nor called, as if there were none of its name.
#[tokio::test]
async fn a_tool_its_host_has_nothing_for_is_no_tool() {
    let mut here = running().await;
    here.made = made::without(&here.background, &here.scope, Some("draw")).await;
    let one = here.grant("one");
    let list = json!({ "body": { "jsonrpc": "2.0", "id": 1, "method": "tools/list" } });
    let listed = here.ask(&one, list).await;
    assert!(listed.body.contains(r#""name":"say_back""#));
    assert!(!listed.body.contains(r#""name":"draw""#));
    let called = here.ask(&one, call("draw", json!({}))).await;
    assert!(called.body.contains("Althar has no tool called draw."));
    here.scope.close().await;
}

/// A long call says it lives every 15 seconds, so nothing between takes its connection for a dead one.
#[tokio::test(start_paused = true)]
async fn a_long_call_says_it_lives() {
    let here = running().await;
    let one = here.grant("one");
    let mut calling = here.connect().await;
    let asked = call("wait_on", json!({ "name": "long" }));
    calling
        .write_all(&bytes(&asked, &one.authorization()))
        .await
        .unwrap();
    let mut heard = String::new();
    let mut chunk = [0; 4096];
    while !heard.contains(": keepalive\n\n") {
        let count = calling.read(&mut chunk).await.unwrap();
        assert!(count > 0, "{heard}");
        heard.push_str(std::str::from_utf8(&chunk[..count]).unwrap());
    }
    assert!(!heard.contains("data:"));
    here.made.waits.go("long").cancel();
    while !heard.contains("Waited for long.") {
        let count = calling.read(&mut chunk).await.unwrap();
        assert!(count > 0, "{heard}");
        heard.push_str(std::str::from_utf8(&chunk[..count]).unwrap());
    }
    here.scope.close().await;
}
