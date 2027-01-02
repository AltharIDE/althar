//! Althar's own count of a server's tools (packages/runtime/tests/agents/tools/mcpProbe.test.ts): servers that run as a
//! command, each a shell script here, and ones at an address, answering in JSON or in server-sent events.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::servers::ServerSpec;
use althar_rt_place::agents::tools::probe::{Limits, Probe, Probed, Probes};
use althar_web::{Proxies, Web};
use serde_json::{Value, json};

use crate::support::Ground;

fn spec(said: Value) -> ServerSpec {
    serde_json::from_value(said).unwrap()
}

/// A server that runs as a shell script.
fn script(text: &str) -> ServerSpec {
    spec(json!({ "name": "a", "transport": "stdio", "command": "/bin/sh", "args": ["-c", text] }))
}

async fn probe(limits: Limits) -> (Ground, Probe) {
    let ground = Ground::of(&json!({})).await;
    let probe = Probe {
        computer: ground.base.computer.clone(),
        web: Web::new(Proxies::default()),
        background: ground.base.background.clone(),
        scope: ground.base.scope.clone(),
        limits,
    };
    (ground, probe)
}

/// What one that never answers reaches at once.
const SHORT: Limits = Limits {
    within: Duration::from_secs(1),
    bytes: 5 * 1024 * 1024,
};

fn why(words: &str) -> Probed {
    Err(words.to_owned())
}

/// It answers `initialize`, is told it is ready, and asks something of its own before its first page.
const PAGES: &str = r#"
said() { printf '{"jsonrpc":"2.0",%s}\n' "$1"; }
read -r one
case $one in *'"clientInfo":{"name":"althar"'*) ;; *) exit 9 ;; esac
echo 'starting up'
said '"id":1,"result":{"capabilities":{}}'
read -r ready
read -r two
said '"id":"ping-1","method":"ping"'
read -r pong
case $pong in *'"id":"ping-1","result":{}'*) ;; *) exit 8 ;; esac
said '"id":"roots-1","method":"roots/list"'
read -r refused
said '"id":2,"result":{"tools":[{"name":"a"},{"name":"b"}],"nextCursor":"next"}'
read -r three
case $three in *'"cursor":"next"'*) ;; *) exit 7 ;; esac
said '"id":3,"result":{"tools":[{"name":"c"}]}'
read -r end
"#;

#[tokio::test]
async fn a_commands_tools_are_counted_across_their_pages() {
    let (_ground, probe) = probe(Limits::default()).await;
    assert_eq!(probe.of(&script(PAGES)).await, Ok(3));
}

#[tokio::test]
async fn a_command_that_doesnt_start_says_why() {
    let (_ground, probe) = probe(Limits::default()).await;
    let error = |message: &str| {
        let error = json!({ "jsonrpc": "2.0", "id": 1, "error": { "message": message } });
        script(&format!(
            "read -r one; printf '%s\\n' '{error}'; read -r two"
        ))
    };
    let long = "x".repeat(400);
    let cases = [
        (
            script("printf '\\nfake: KEY isn’t set\\nmore\\n' >&2; exit 3"),
            "It didn’t start: fake: KEY isn’t set.".to_owned(),
        ),
        (
            script("exit 7"),
            "It didn’t start: it exited with code 7.".to_owned(),
        ),
        (
            script("kill -TERM $$"),
            "It didn’t start: it was stopped by SIGTERM.".to_owned(),
        ),
        (
            error("Unsupported version\nmore"),
            "It didn’t start: Unsupported version.".to_owned(),
        ),
        (
            error("   "),
            "It didn’t start: it answered with an error.".to_owned(),
        ),
        (
            error(&long),
            format!("It didn’t start: {}…", "x".repeat(299)),
        ),
        (
            spec(json!({ "name": "a", "transport": "stdio", "command": "althar-no-such-command" })),
            "It didn’t start: althar-no-such-command isn’t on this computer.".to_owned(),
        ),
        (
            spec(json!({ "name": "a", "transport": "stdio" })),
            "It has no command.".to_owned(),
        ),
        (
            spec(json!({ "name": "a", "transport": "http" })),
            "It has no address.".to_owned(),
        ),
        (
            spec(json!({ "name": "a", "transport": "sse", "url": "http://localhost/sse" })),
            "It is a server-sent-events server, which Althar can’t ask.".to_owned(),
        ),
    ];
    for (server, words) in cases {
        assert_eq!(probe.of(&server).await, Err(words));
    }
    // A folder can't be run: it isn't missing, and is never said to be.
    let folder = spec(json!({ "name": "a", "transport": "stdio", "command": "/tmp" }));
    let unrun = probe.of(&folder).await.unwrap_err();
    assert!(unrun.starts_with("It didn’t start: "), "{unrun}");
    assert!(!unrun.contains("isn’t on this computer"), "{unrun}");
}

#[tokio::test]
async fn one_that_never_answers_is_stopped_with_what_it_started() {
    let (ground, probe) = probe(SHORT).await;
    let pid = format!("{}/pid", ground.at());
    let hangs = script(&format!(
        "sleep 60 & echo $! > {pid}; echo 'not json'; wait"
    ));
    let slow = why("It didn’t answer in 1 second.");
    assert_eq!(probe.of(&hangs).await, slow);
    let pid = std::fs::read_to_string(pid).unwrap();
    let at = format!("/proc/{}/stat", pid.trim());
    let runs = || {
        let stat = std::fs::read_to_string(&at).unwrap_or_default();
        !stat.is_empty() && !stat.contains(") Z ")
    };
    for _ in 0..200 {
        if !runs() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("what it started still runs");
}

#[tokio::test]
async fn no_more_than_the_limit_is_read_of_a_command() {
    let (_ground, probe) = probe(Limits::default()).await;
    let floods =
        script("while :; do echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx; done");
    let most = Limits {
        bytes: 1000,
        ..Limits::default()
    };
    let probe = Probe {
        limits: most,
        ..probe
    };
    let words = why("It said more than Althar reads before answering.");
    assert_eq!(probe.of(&floods).await, words);
}

#[tokio::test]
async fn what_was_counted_is_kept_a_minute() {
    let (ground, probe) = probe(Limits::default()).await;
    let probes = Probes::new(probe);
    let ran = format!("{}/ran", ground.at());
    let mut server = script(&format!("echo x >> {ran}; exit 7"));
    let words = why("It didn’t start: it exited with code 7.");
    let times = || std::fs::read_to_string(&ran).unwrap().lines().count();
    let both = tokio::join!(probes.ask(server.clone()), probes.ask(server.clone()));
    assert_eq!(both, (words.clone(), words.clone()));
    // Turned off, it is the same server.
    server.off = Some(true);
    assert_eq!(probes.ask(server.clone()).await, words);
    assert_eq!(times(), 1);
    ground.clock.advance(Duration::from_secs(60)).await;
    assert_eq!(probes.ask(server).await, words);
    assert_eq!(times(), 2);
}

/// What was asked of an address: its path, its session and its sign-in, where it carried them.
type Heard = Arc<Mutex<Vec<(String, Option<String>, Option<String>)>>>;

/// One request read, answered, and its connection closed, but for one left open.
fn answer(mut stream: TcpStream, heard: &Heard) -> Option<TcpStream> {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let path = line.split(' ').nth(1)?.to_owned();
    let (mut length, mut session, mut sign_in) = (0, None, None);
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let Some((name, value)) = line.trim_end().split_once(": ") else {
            break;
        };
        match &*name.to_lowercase() {
            "content-length" => length = value.parse().unwrap(),
            "mcp-session-id" => session = Some(value.to_owned()),
            "authorization" => sign_in = Some(value.to_owned()),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let asked: Value = serde_json::from_slice(&body).unwrap();
    let in_session = session.is_some();
    heard.lock().unwrap().push((path.clone(), session, sign_in));
    let page = match &asked["params"]["cursor"] {
        Value::Null => json!({ "tools": [{ "name": "a" }, { "name": "b" }], "nextCursor": "two" }),
        _ => json!({ "tools": [{ "name": "c" }] }),
    };
    let result = match &asked["method"] {
        method if method == "initialize" => json!({ "capabilities": {} }),
        _ => page,
    };
    let reply = json!({ "jsonrpc": "2.0", "id": asked["id"], "result": result });
    let note = json!({ "jsonrpc": "2.0", "method": "notifications/message" });
    let json = "Content-Type: application/json\r\n";
    let events = "Content-Type: text/event-stream\r\nMcp-Session-Id: session-1\r\n";
    let (status, headers, text) = match &*path {
        "/slow" => return Some(stream),
        "/auth" => ("401 No", "WWW-Authenticate: Bearer\r\n", String::new()),
        "/broken" => ("500 No", "", "no".to_owned()),
        "/empty" => ("204 No", "", String::new()),
        _ if asked["id"].is_null() => ("202 Yes", "", String::new()),
        "/bare" => ("200 OK", "", format!("\u{feff}{reply}")),
        "/array" => ("200 OK", json, json!([note, reply]).to_string()),
        "/error" => {
            let error = json!({ "message": "No tools for you\nmore" });
            let said = json!({ "id": asked["id"], "error": error });
            ("200 OK", json, said.to_string())
        }
        "/unanswered" => (
            "200 OK",
            json,
            json!({ "id": 9999, "result": {} }).to_string(),
        ),
        "/no-tools" => {
            let said = json!({ "id": asked["id"], "result": { "nothing": true } });
            ("200 OK", json, said.to_string())
        }
        "/flood" => ("200 OK", json, "x".repeat(10_000)),
        "/json" => ("200 OK", json, reply.to_string()),
        "/odd-events" => {
            let odd = "event: message\ndata: {not json}\n\nevent: ping\ndata: {}\n\nevent: message\ndata:\n\n";
            ("200 OK", events, format!("{odd}data: {reply}\r\n\r\n"))
        }
        "/events" if asked["method"] != "initialize" && !in_session => {
            ("400 No", "", String::new())
        }
        _ => {
            let said = format!("event: message\ndata: {note}\n\nevent: message\ndata: {reply}\n\n");
            ("200 OK", events, said)
        }
    };
    let close = if path == "/events" {
        // Left open, as a server that streams more may.
        String::new()
    } else {
        format!("Content-Length: {}\r\nConnection: close\r\n", text.len())
    };
    let said = format!("HTTP/1.1 {status}\r\n{headers}{close}\r\n{text}");
    // One that stopped reading has gone.
    drop(stream.write_all(said.as_bytes()));
    (path == "/events").then_some(stream)
}

/// A server at an address of this computer, and what it hears.
fn served() -> (String, Heard) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let heard = Heard::default();
    let hears = heard.clone();
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for stream in listener.incoming() {
            open.extend(answer(stream.unwrap(), &hears));
        }
    });
    (at, heard)
}

#[tokio::test]
async fn an_addresss_tools_are_counted_however_it_answers() {
    let (at, heard) = served();
    let (_ground, probe) = probe(Limits::default()).await;
    let hasty = Probe {
        limits: SHORT,
        ..probe.clone()
    };
    let server = |path: &str| {
        let headers = json!({ "Authorization": "Bearer made-up-for-a-test" });
        let url = format!("{at}{path}");
        spec(json!({ "name": "a", "transport": "http", "url": url, "headers": headers }))
    };
    let cases = [
        ("/json", Ok(3)),
        ("/bare", Ok(3)),
        ("/array", Ok(3)),
        ("/events", Ok(3)),
        ("/odd-events", Ok(3)),
        ("/auth", why("It needs a sign-in first.")),
        ("/broken", why("The address answered 500.")),
        ("/empty", why("It answered with nothing.")),
        ("/slow", why("It didn’t answer in 1 second.")),
        ("/error", why("It didn’t start: No tools for you.")),
        (
            "/unanswered",
            why("It answered, but not as an MCP server does."),
        ),
        (
            "/no-tools",
            why("It answered, but not with a list of tools."),
        ),
    ];
    for (path, found) in cases {
        let probe = if path == "/slow" { &hasty } else { &probe };
        assert_eq!(probe.of(&server(path)).await, found, "{path}");
    }
    let heard = heard.lock().unwrap().clone();
    let signed =
        |one: &(_, _, Option<String>)| one.2.as_deref() == Some("Bearer made-up-for-a-test");
    assert!(heard.iter().all(signed));
    // The session it was given goes with each request after.
    let sessions = heard.iter().filter(|one| one.0 == "/events");
    let sessions: Vec<bool> = sessions.map(|one| one.1.is_some()).collect();
    assert_eq!(sessions, [false, true, true, true]);
    let few = Limits {
        bytes: 100,
        ..Limits::default()
    };
    let words = why("It said more than Althar reads before answering.");
    let probe = Probe {
        limits: few,
        ..probe
    };
    assert_eq!(probe.of(&server("/flood")).await, words);
}

#[tokio::test]
async fn an_address_with_nothing_there_is_said() {
    let (_ground, probe) = probe(Limits::default()).await;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    drop(listener);
    let server = spec(json!({ "name": "a", "transport": "http", "url": url }));
    let words = why("The address didn’t answer.");
    assert_eq!(probe.of(&server).await, words);
}
