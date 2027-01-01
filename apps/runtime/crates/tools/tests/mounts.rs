//! The person's MCP servers as an agent on a worker reaches them, held to what the TypeScript's tests hold it to
//! (packages/runtime/tests/agents/tools/workerMcp.test.ts).

#[path = "support/made.rs"]
mod made;
#[allow(dead_code, reason = "each test file uses its own part")]
#[path = "support/raw.rs"]
mod raw;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use althar_tools::catalog::Role;
use althar_tools::server::Granted;
use althar_web::{Proxies, Web};
use made::Made;
use raw::{Raw, exchange, read};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

/// One of the person's servers, made up: it keeps each request as it came, and answers by its method and path.
struct Upstream {
    port: u16,
    heard: Arc<Mutex<Vec<String>>>,
    /// How many of the streams it opened have been closed on it.
    left: Arc<Mutex<usize>>,
}

const JSON: &str = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nmcp-session-id: upstream-session\r\nset-cookie: home=made-up-for-a-test\r\ncontent-length: 11\r\n\r\n{\"ok\":true}";
const EVENTS: &str = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\nf\r\ndata: waiting\n\n\r\n";
const MOVED: &str =
    "HTTP/1.1 307 Temporary Redirect\r\nlocation: /secret\r\ncontent-length: 0\r\n\r\n";
const NOTHING: &str = "HTTP/1.1 204 No Content\r\n\r\n";
/// Less than it says there is.
const SHORT: &str =
    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 50\r\n\r\n{\"ok\"";

async fn upstream(scope: &Scope, background: &Background) -> Upstream {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (heard, left) = (Arc::default(), Arc::default());
    let made = Upstream { port, heard, left };
    let (heard, left) = (made.heard.clone(), made.left.clone());
    let (here, connections) = (background.clone(), scope.child());
    background.run("a made-up server", scope, |_| async move {
        while let Ok((socket, _)) = listener.accept().await {
            let answered = answer(socket, heard.clone(), left.clone());
            here.run("a made-up server's connection", &connections, |_| answered);
        }
    });
    made
}

async fn answer(mut socket: TcpStream, heard: Arc<Mutex<Vec<String>>>, left: Arc<Mutex<usize>>) {
    let mut said = String::new();
    let mut chunk = vec![0; 64 * 1024];
    while !said.contains("\r\n\r\n") || (said.starts_with("POST") && !said.ends_with('}')) {
        match socket.read(&mut chunk).await {
            Ok(count) if count > 0 => said.push_str(std::str::from_utf8(&chunk[..count]).unwrap()),
            _ => return,
        }
    }
    let answer = match said.split_once(" HTTP").unwrap().0 {
        "GET /redirect" => MOVED,
        "GET /short" => SHORT,
        asked if asked.starts_with("DELETE") => NOTHING,
        asked if asked.starts_with("POST") => JSON,
        _ => EVENTS,
    };
    heard.lock().unwrap().push(said);
    let _ = socket.write_all(answer.as_bytes()).await;
    if answer == EVENTS {
        while socket.read(&mut chunk).await.is_ok_and(|count| count > 0) {}
        *left.lock().unwrap() += 1;
    }
}

struct Running {
    made: Made,
    upstream: Upstream,
    web: Web,
    scope: Scope,
}

async fn running() -> Running {
    let background = Background::new(SystemClock::shared());
    let scope = Scope::new();
    Running {
        made: made::server(&background, &scope).await,
        upstream: upstream(&scope, &background).await,
        web: Web::new(Proxies::none()),
        scope,
    }
}

impl Running {
    fn at(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.upstream.port)
    }

    fn mount(&self, address: &str, headers: &[(&str, &str)]) -> Option<Granted> {
        let headers = headers.iter();
        let headers = headers.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        let port = self.made.server.port();
        (self.made.server.mount(&self.web, address, headers, port)).unwrap()
    }

    async fn ask(&self, method: &str, headers: &str, body: &str) -> Raw {
        let sent = request(method, headers, body);
        exchange(self.made.server.port(), sent.as_bytes()).await
    }

    fn heard(&self) -> Vec<String> {
        self.upstream.heard.lock().unwrap().clone()
    }
}

fn request(method: &str, headers: &str, body: &str) -> String {
    let length = body.len();
    let length = (method == "POST").then(|| format!("content-length: {length}\r\n"));
    let length = length.unwrap_or_default();
    format!("{method} /mounted-mcp HTTP/1.1\r\nhost: 127.0.0.1:4100\r\n{headers}{length}\r\n{body}")
}

fn with(granted: &Granted) -> String {
    format!("authorization: {}\r\n", granted.authorization())
}

const UNAUTHORIZED: &str = "HTTP/1.1 401 Unauthorized";

#[tokio::test]
async fn what_signs_the_person_in_stays_here_and_an_open_stream_ends_with_its_token() {
    let running = running().await;
    let signed = [("Authorization", "Bearer made-up-for-a-test")];
    let granted = running.mount(&running.at("/original"), &signed).unwrap();
    let port = running.made.server.port();
    assert_eq!(
        granted.url(),
        format!("http://127.0.0.1:{port}/mounted-mcp")
    );
    assert!(!granted.authorization().contains("made-up-for-a-test"));
    assert!(!format!("{granted:?}").contains("Bearer"));

    assert_eq!(running.ask("POST", "", "{}").await.head[0], UNAUTHORIZED);
    // One of Althar's own tools' tokens is no way in here, nor this one there.
    let lead = made::session(Role::Lead, "thread");
    let lead = running.made.server.grant(lead, None).unwrap();
    let answer = running.ask("POST", &with(&lead), "{}").await;
    assert_eq!(answer.head[0], UNAUTHORIZED);
    let own = request("POST", &with(&granted), "{}").replace("/mounted-mcp", "/mcp");
    assert_eq!(exchange(port, own.as_bytes()).await.head[0], UNAUTHORIZED);
    assert!(running.heard().is_empty());

    let own =
        "content-type: application/json\r\nx-unapproved: ignored\r\naccept-encoding: gzip\r\n";
    let asked = r#"{"method":"tools/list"}"#;
    let answer = running
        .ask("POST", &format!("{}{own}", with(&granted)), asked)
        .await;
    assert_eq!(answer.head[0], "HTTP/1.1 200 OK");
    assert_eq!(answer.body, r#"{"ok":true}"#);
    assert!(
        (answer.head).contains(&"mcp-session-id: upstream-session".to_owned())
            && !answer.head.iter().any(|line| line.contains("cookie")),
        "{:?}",
        answer.head
    );
    let heard = running.heard().remove(0).to_lowercase();
    assert!(heard.starts_with("post /original http/1.1"), "{heard}");
    assert!(heard.contains("authorization: bearer made-up-for-a-test\r\n"));
    assert!(heard.contains("content-type: application/json\r\n"));
    assert!(!heard.contains("x-unapproved") && !heard.contains("gzip"));
    assert!(heard.ends_with(asked));

    let answer = running.ask("PUT", &with(&granted), "").await;
    assert_eq!(answer.head[0], "HTTP/1.1 405 Method Not Allowed");
    let elsewhere = request("GET", &with(&granted), "").replace("127.0.0.1:4100", "example.com");
    assert_eq!(
        exchange(port, elsewhere.as_bytes()).await.head[0],
        "HTTP/1.1 403 Forbidden"
    );

    let mut open = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let sent = request("GET", &with(&granted), "");
    open.write_all(sent.as_bytes()).await.unwrap();
    let events = read(&mut open, false, Duration::from_millis(400)).await;
    assert_eq!((&*events.body, events.open), ("data: waiting\n\n", true));
    let sent = with(&granted);
    drop(granted);
    let mut rest = Vec::new();
    let ended = timeout(Duration::from_secs(20), open.read_to_end(&mut rest)).await;
    ended.expect("the stream ends").ok();
    // Cut, never ended as if it were whole.
    assert_eq!(rest, b"");
    let left = async {
        while *running.upstream.left.lock().unwrap() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(Duration::from_secs(20), left).await.unwrap();
    assert_eq!(running.ask("GET", &sent, "").await.head[0], UNAUTHORIZED);
    running.scope.close().await;
}

#[tokio::test]
async fn an_address_or_a_header_that_can_t_be_asked_is_mounted_nowhere() {
    let running = running().await;
    for address in [
        "not a url",
        "file:///home/config",
        "http://test@example.com/",
        "http://:made-up-for-a-test@example.com/",
    ] {
        assert!(running.mount(address, &[]).is_none(), "{address}");
    }
    let address = running.at("/mounted");
    for header in [("Invalid Header", "value"), ("x-key", "one\ntwo")] {
        assert!(running.mount(&address, &[header]).is_none());
    }
    let nowhere = (running.made.server).mount(&running.web, &address, [], 0);
    assert!(nowhere.unwrap().is_none());
    running.scope.close().await;
}

#[tokio::test]
async fn too_many_at_once_too_large_a_body_and_a_redirect_are_refused() {
    let running = running().await;
    let granted = running.mount(&running.at("/mounted"), &[]).unwrap();
    let headers = with(&granted);
    let large = "a".repeat(1024 * 1024 + 1);
    let answer = running.ask("POST", &headers, &large).await;
    assert_eq!(answer.head[0], "HTTP/1.1 413 Payload Too Large");
    assert!(running.heard().is_empty());
    let answer = running.ask("DELETE", &headers, "").await;
    assert_eq!(answer.head[0], "HTTP/1.1 204 No Content");

    let redirects = running.mount(&running.at("/redirect"), &[]).unwrap();
    let answer = running.ask("GET", &with(&redirects), "").await;
    assert_eq!(answer.head[0], "HTTP/1.1 502 Bad Gateway");
    assert_eq!(running.heard().len(), 2, "it isn't followed");

    let port = running.made.server.port();
    let mut open = Vec::new();
    for _ in 0..4 {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let sent = request("GET", &headers, "");
        socket.write_all(sent.as_bytes()).await.unwrap();
        let answer = read(&mut socket, false, Duration::from_millis(100)).await;
        assert_eq!(answer.head[0], "HTTP/1.1 200 OK");
        open.push(socket);
    }
    let answer = running.ask("GET", &headers, "").await;
    assert_eq!(answer.head[0], "HTTP/1.1 429 Too Many Requests");
    // Once an agent leaves one, there is room for another.
    drop(open);
    let room =
        async { while running.ask("GET", &headers, "").await.head[0] != "HTTP/1.1 200 OK" {} };
    timeout(Duration::from_secs(20), room).await.unwrap();
    running.scope.close().await;
}

#[tokio::test]
async fn an_answer_its_server_leaves_unfinished_is_cut() {
    let running = running().await;
    let granted = running.mount(&running.at("/short"), &[]).unwrap();
    let port = running.made.server.port();
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let sent = request("GET", &with(&granted), "");
    socket.write_all(sent.as_bytes()).await.unwrap();
    let mut all = Vec::new();
    let ended = timeout(Duration::from_secs(20), socket.read_to_end(&mut all)).await;
    ended.expect("it is cut").ok();
    let all = String::from_utf8(all).unwrap();
    assert!(all.contains("{\"ok\""), "{all}");
    assert!(
        !all.contains("0\r\n\r\n"),
        "never as if it were whole: {all}"
    );
    running.scope.close().await;
}
