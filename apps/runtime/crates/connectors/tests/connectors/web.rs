//! The network itself, asked of servers on this computer: where a redirect takes what a request carries, what a proxy is
//! handed, and how an answer that never comes, never ends or breaks off is told.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_connectors::credentials::Credential;
use althar_connectors::http::{CUT_OFF, Fetch as _, Headers, Redirects, Request, UNANSWERED};
use althar_web::{Proxies, Web};
use bytes::Bytes;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

const TOKEN: &str = "made-up-for-a-test";

/// A server that answers each request by its path, and keeps what each said.
struct Server {
    listener: TcpListener,
    at: String,
    heard: Arc<Mutex<Vec<String>>>,
}

impl Server {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let at = listener.local_addr().expect("its address");
        Self {
            listener,
            at: format!("http://{at}"),
            heard: Arc::default(),
        }
    }

    fn heard(&self) -> Vec<String> {
        self.heard.lock().expect("what it heard").clone()
    }

    /// Answers with these, each by its path, until it is let go of.
    async fn serve(&self, answers: &HashMap<String, String>) {
        loop {
            let (stream, _) = self.listener.accept().await.expect("a connection");
            self.answer(stream, answers).await;
        }
    }

    async fn answer(&self, mut stream: TcpStream, answers: &HashMap<String, String>) {
        let mut said = Vec::new();
        let ended = |said: &[u8]| {
            let text = String::from_utf8_lossy(said).to_lowercase();
            let (head, body) = text.split_once("\r\n\r\n")?;
            let length = head.split("content-length: ").nth(1);
            let length = length.map_or(Some(0), |rest| rest.lines().next()?.parse().ok())?;
            (body.len() >= length).then_some(())
        };
        while ended(&said).is_none() {
            if stream.read_buf(&mut said).await.expect("a request") == 0 {
                return;
            }
        }
        let said = String::from_utf8_lossy(&said).into_owned();
        let path = said.split(' ').nth(1).expect("a path").to_owned();
        self.heard.lock().expect("what it heard").push(said);
        let nothing = "HTTP/1.1 404 Not Found\r\nconnection: close\r\n\r\n".to_owned();
        let answer = answers.get(&path).unwrap_or(&nothing);
        // One that asked and left before its answer is no fault of the server's.
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.shutdown().await;
    }
}

fn answers<'a>(pairs: impl IntoIterator<Item = (&'a str, String)>) -> HashMap<String, String> {
    let named = |(path, answer): (&str, String)| (path.to_owned(), answer);
    pairs.into_iter().map(named).collect()
}

fn found(body: &str) -> String {
    let length = body.len();
    format!("HTTP/1.1 200 OK\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}")
}

fn moved(status: u16, to: &str) -> String {
    format!(
        "HTTP/1.1 {status} Moved\r\nlocation: {to}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
    )
}

fn asking(url: String) -> Request {
    let bearer = Credential::Bearer {
        token: althar_web::Secret::new(TOKEN),
    };
    Request {
        method: "GET".to_owned(),
        url,
        authorization: Some(bearer.authorization()),
        headers: Headers::from_iter([("user-agent", "Althar"), ("x-service", "its-own")]),
        body: None,
        redirects: Redirects::Follow,
    }
}

/// Whether what a server heard carried anything of the service's.
fn carried(heard: &str) -> bool {
    let heard = heard.to_lowercase();
    heard.contains(TOKEN) || heard.contains("authorization") || heard.contains("x-service")
}

/// What a request was answered: its status and its text.
async fn told(web: &Web, request: Request) -> (u16, String) {
    let answer = web.fetch(request).await.expect("an answer");
    let status = answer.status;
    let body = answer
        .read(1024)
        .await
        .expect("a body")
        .expect("a small one");
    (status, String::from_utf8(body).expect("text"))
}

#[tokio::test]
async fn a_redirect_is_signed_in_only_where_the_request_was_for() {
    let (service, storage) = (Server::new().await, Server::new().await);
    let there = answers([("/kept", found("a log")), ("/here", found("again"))]);
    let here = answers([
        ("/within", moved(302, "/here")),
        ("/here", found("here")),
        ("/out", moved(302, &format!("{}/kept", storage.at))),
        ("/round", moved(302, "/round")),
    ]);
    let web = Web::new(Proxies::none());
    let asked = async {
        let within = told(&web, asking(format!("{}/within", service.at))).await;
        assert_eq!(within, (200, "here".to_owned()));
        let out = told(&web, asking(format!("{}/out", service.at))).await;
        assert_eq!(out, (200, "a log".to_owned()));
        let round = web.fetch(asking(format!("{}/round", service.at))).await;
        assert_eq!(round.err(), Some(UNANSWERED));
    };
    tokio::select! {
        () = asked => {}
        () = service.serve(&here) => {}
        () = storage.serve(&there) => {}
    }
    let heard = service.heard();
    // The two redirects, where the first went, and a loop's first asking and its five more.
    assert_eq!(heard.len(), 3 + 6);
    assert!(heard.iter().all(|heard| carried(heard)));
    let [kept] = &storage.heard()[..] else {
        panic!("one request of the storage");
    };
    assert!(!carried(kept), "{kept}");
}

#[tokio::test]
async fn what_a_request_sends_goes_nowhere_else() {
    let (service, elsewhere) = (Server::new().await, Server::new().await);
    let to = format!("{}/taken", elsewhere.at);
    let here = answers([
        ("/keeps", moved(307, &to)),
        ("/keeps-for-good", moved(308, &to)),
        ("/asks-again", moved(303, &to)),
        ("/within", moved(307, "/taken")),
        ("/taken", found("here")),
    ]);
    let there = answers([("/taken", found("there"))]);
    let web = Web::new(Proxies::none());
    let sending = |path: &str| Request {
        method: "POST".to_owned(),
        body: Some(Bytes::from_static(b"{\"body\":\"the words\"}")),
        ..asking(format!("{}{path}", service.at))
    };
    let asked = async {
        for path in ["/keeps", "/keeps-for-good"] {
            // Answered as itself: nothing took the write.
            assert!(matches!(told(&web, sending(path)).await.0, 307 | 308));
        }
        // It is asked for as a GET, with nothing of the request's.
        assert_eq!(told(&web, sending("/asks-again")).await.1, "there");
        assert_eq!(told(&web, sending("/within")).await.1, "here");
    };
    tokio::select! {
        () = asked => {}
        () = service.serve(&here) => {}
        () = elsewhere.serve(&there) => {}
    }
    let [asked] = &elsewhere.heard()[..] else {
        panic!("one request elsewhere");
    };
    assert!(asked.starts_with("GET /taken "), "{asked}");
    assert!(!carried(asked) && !asked.contains("the words"), "{asked}");
    let taken = service.heard().pop().expect("the write");
    assert!(taken.starts_with("POST /taken ") && taken.ends_with("the words\"}"));
}

#[tokio::test]
async fn an_answer_that_isnt_whole_or_never_comes_is_told_without_the_request() {
    let service = Server::new().await;
    let here = answers([(
        "/cut",
        "HTTP/1.1 200 OK\r\ncontent-length: 50\r\nconnection: close\r\n\r\nhalf".to_owned(),
    )]);
    let web = Web::new(Proxies::none());
    let asked = async {
        let answer = web.fetch(asking(format!("{}/cut", service.at))).await;
        let body = answer.expect("a head").read(1024).await;
        assert_eq!(body, Err(CUT_OFF));
    };
    tokio::select! { () = asked => {}, () = service.serve(&here) => {} }
    let at = service.at.clone();
    drop(service);
    for url in [
        format!("{at}/gone?key={TOKEN}"),
        format!("not-an-address?{TOKEN}"),
    ] {
        let request = asking(url);
        assert!(!format!("{request:?}").contains(TOKEN));
        let why = web.fetch(request).await.err().expect("no answer");
        assert_eq!(why, UNANSWERED);
        assert!(!format!("{why} {why:?}").contains(TOKEN));
    }
}

#[tokio::test]
async fn a_call_let_go_of_leaves_the_connection() {
    let service = Server::new().await;
    let web = Web::new(Proxies::none());
    let url = format!("{}/slow", service.at);
    let asked = async {
        let (mut stream, _) = service.listener.accept().await.expect("a connection");
        let mut said = [0; 4096];
        assert!(stream.read(&mut said).await.expect("a request") > 0);
        stream
    };
    // Let go of once it has asked, however long this computer took to.
    let mut stream = tokio::select! {
        _ = web.fetch(asking(url)) => panic!("nothing answered it"),
        stream = asked => stream,
    };
    // Nothing more comes, and the end is what says it was let go of.
    let mut said = [0; 4096];
    let end = tokio::time::timeout(Duration::from_secs(20), stream.read(&mut said));
    let left = end.await.expect("the connection left").unwrap_or_default();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_proxy_named_is_asked_and_one_that_cant_be_read_is_never_gone_past() {
    let proxy = Server::new().await;
    let by = |at: String| Proxies::of(move |name| (name == "HTTP_PROXY").then(|| at.clone()));
    let web = Web::new(by(proxy.at.clone()));
    let here = answers([("http://code.meridian.test/x", found("by the proxy"))]);
    let asked = async {
        let answer = told(&web, asking("http://code.meridian.test/x".to_owned())).await;
        assert_eq!(answer.1, "by the proxy");
    };
    tokio::select! { () = asked => {}, () = proxy.serve(&here) => {} }
    // Its copies go where it goes.
    let copy = web.clone();
    web.follow(by("socks5://127.0.0.1:1".to_owned()));
    let refused = copy.fetch(asking(format!("{}/x", proxy.at))).await;
    assert_eq!(refused.err(), Some(UNANSWERED));
    assert_eq!(proxy.heard().len(), 1);
}
