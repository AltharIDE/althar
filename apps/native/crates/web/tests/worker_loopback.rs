//! The address a run on a worker has on this computer (`workerPreviewLoopback.test.ts`): each case with an app of its own
//! on a loopback port in the worker's place, and what a page would send written by hand.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use althar_web::tunnels::loopback::{
    Loopback, OpenFailed, PREVIEW_HEADER, Whole, Worker, WorkerSocket, reason_page,
};

const WAIT: Duration = Duration::from_secs(10);

type Open = Box<dyn Fn() -> Result<WorkerSocket, OpenFailed> + Send + Sync>;
type Older = Box<dyn Fn(&str, &str) -> Result<Whole, OpenFailed> + Send + Sync>;

struct Given {
    open: Open,
    opened: AtomicUsize,
    older: Option<Older>,
}

impl Worker for Given {
    fn open(&self) -> Result<WorkerSocket, OpenFailed> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        (self.open)()
    }
    fn whole(&self, path: &str, method: &str) -> Option<Result<Whole, OpenFailed>> {
        self.older.as_ref().map(|older| older(path, method))
    }
}

fn given(
    open: impl Fn() -> Result<WorkerSocket, OpenFailed> + Send + Sync + 'static,
    older: Option<Older>,
) -> Arc<Given> {
    Arc::new(Given {
        open: Box::new(open),
        opened: AtomicUsize::new(0),
        older,
    })
}

/// A worker whose run is what listens on `port` here.
fn joined(port: u16) -> Arc<Given> {
    given(
        move || {
            let socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let (read, close) = (socket.try_clone().unwrap(), socket.try_clone().unwrap());
            Ok(WorkerSocket {
                read: Box::new(read),
                write: Box::new(socket),
                close: Arc::new(move || {
                    let _ = close.shutdown(Shutdown::Both);
                }),
            })
        },
        None,
    )
}

/// An app: each connection answered by `serve`, on a thread of its own.
fn app(serve: impl Fn(TcpStream) + Send + Sync + 'static) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let serve = Arc::new(serve);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let serve = serve.clone();
            thread::spawn(move || serve(stream));
        }
    });
    port
}

/// The next request on a connection, its head and its body; `None` once it closes.
fn next(stream: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).ok()? == 0 {
            return None;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap();
    let length = head
        .to_lowercase()
        .lines()
        .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    stream.read_exact(&mut body).ok()?;
    Some((head, body))
}

fn ok(stream: &mut TcpStream, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
}

/// What a page gets for a request: its status, its head, and its body with its chunks joined.
struct Got {
    status: u16,
    head: String,
    body: String,
}

impl Got {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (one, value) = line.split_once(':')?;
            one.eq_ignore_ascii_case(name).then_some(value.trim())
        })
    }
}

fn ask_with(
    tunnel: &Loopback,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Got {
    let mut page = TcpStream::connect(&tunnel.host).unwrap();
    page.set_read_timeout(Some(WAIT)).unwrap();
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {}\r\n", tunnel.host);
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if !body.is_empty() {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    page.write_all(format!("{request}\r\n{body}").as_bytes())
        .unwrap();
    let mut all = Vec::new();
    page.read_to_end(&mut all).unwrap();
    let all = String::from_utf8(all).unwrap();
    let (head, body) = all.split_once("\r\n\r\n").expect("a head");
    let chunked = head.to_lowercase().contains("transfer-encoding: chunked");
    let mut joined = String::new();
    if chunked {
        let mut rest = body;
        loop {
            let (size, after) = rest.split_once("\r\n").expect("a chunk");
            let size = usize::from_str_radix(size, 16).unwrap();
            if size == 0 {
                break;
            }
            joined.push_str(&after[..size]);
            rest = &after[size + 2..];
        }
    }
    Got {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        head: head.to_owned(),
        body: if chunked { joined } else { body.to_owned() },
    }
}

fn ask(tunnel: &Loopback, method: &str, path: &str, body: &str) -> Got {
    ask_with(
        tunnel,
        method,
        path,
        &[(PREVIEW_HEADER, &tunnel.secret)],
        body,
    )
}

#[test]
fn requires_the_secret_and_keeps_requests_cookies_and_redirects_on_this_run() {
    let heads = Arc::new(Mutex::new(Vec::new()));
    let seen = heads.clone();
    let port = app(move |mut stream| {
        while let Some((head, body)) = next(&mut stream) {
            seen.lock().unwrap().push(head.clone());
            let path = head.split(' ').nth(1).unwrap();
            let to = match path {
                "/redirect" => Some("http://localhost:5173/next#here"),
                _ => None,
            };
            match to {
                Some(to) => write!(
                    stream,
                    "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n"
                ),
                None => write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nSet-Cookie: preview=yes; Domain=localhost; HttpOnly; Path=/\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
                    body.len().max(1),
                    if body.is_empty() { "-".into() } else { String::from_utf8(body).unwrap() }
                ),
            }
            .unwrap();
        }
    });
    let worker = joined(port);
    let tunnel = Loopback::open(worker.clone()).unwrap();
    let secret = (PREVIEW_HEADER, tunnel.secret.as_str());
    let origin = tunnel.origin.as_str();
    for headers in [
        &[][..],
        &[(PREVIEW_HEADER, "0")],
        &[secret, ("Origin", "http://unrelated.example")],
    ] {
        assert_eq!(ask_with(&tunnel, "GET", "/", headers, "").status, 403);
    }
    assert_eq!(ask(&tunnel, "GET", "//elsewhere", "").status, 403);
    assert_eq!(ask(&tunnel, "TRACE", "/", "").status, 403);
    assert_eq!(
        worker.opened.load(Ordering::SeqCst),
        0,
        "none was passed on"
    );

    let saved = ask_with(
        &tunnel,
        "POST",
        "/",
        &[
            secret,
            ("Origin", origin),
            ("Referer", origin),
            ("Accept", "a"),
        ],
        "posted",
    );
    assert_eq!(saved.body, "posted");
    let cookies: Vec<&str> = (saved.head.lines())
        .filter_map(|line| line.strip_prefix("set-cookie: "))
        .collect();
    assert_eq!(cookies[0], "preview=yes; HttpOnly; Path=/");
    assert!(cookies[1].ends_with("; HttpOnly; SameSite=Strict; Path=/"));
    // The tunnel's own cookie joins a WebSocket and opens nothing else, and stays between it and the page.
    let own = cookies[1].split(';').next().unwrap().to_owned();
    let with_own = format!("a=1; {own}; b=2");
    let only = ask_with(&tunnel, "GET", "/", &[("Cookie", &own)], "");
    assert_eq!(only.status, 403);
    let again = ask_with(&tunnel, "GET", "/", &[secret, ("Cookie", &with_own)], "");
    assert_eq!(again.head.matches("set-cookie").count(), 1, "given once");
    let moved = ask(&tunnel, "GET", "/redirect", "");
    assert_eq!(moved.status, 302);
    assert_eq!(
        moved.header("location"),
        Some(&*format!("{origin}/next#here"))
    );
    let heads = heads.lock().unwrap();
    assert!(heads[1].contains("cookie: a=1; b=2\r\n"), "{}", heads[1]);
    let posted = heads[0].to_lowercase();
    assert!(!posted.contains(PREVIEW_HEADER) && !posted.contains("referer"));
    assert!(posted.contains("host: localhost\r\n") && posted.contains("accept: a"));
    assert!(posted.contains("origin: http://localhost\r\n"));
}

#[test]
fn joins_a_websocket_over_a_socket_of_its_own_and_closes_it_with_the_tunnel() {
    let port = app(|mut stream| {
        let (mut head, _) = next(&mut stream).unwrap();
        if head.starts_with("GET / ") {
            ok(&mut stream, "app");
            let Some((next, _)) = next(&mut stream) else {
                return;
            };
            head = next;
        }
        assert!(head.starts_with("GET /hmr ") && !head.contains("althar-tunnel"));
        assert!(head.to_lowercase().contains("upgrade: websocket"));
        stream
            .write_all(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n\x81\x02ok")
            .unwrap();
        let mut said = [0u8; 4];
        stream.read_exact(&mut said).unwrap();
        stream.write_all(&said).unwrap();
        let _ = stream.read(&mut said);
    });
    let tunnel = Loopback::open(joined(port)).unwrap();
    let given = ask(&tunnel, "GET", "/", "");
    let cookie = given
        .header("set-cookie")
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let join = |origin: &str, cookie: &str| {
        let mut page = TcpStream::connect(&tunnel.host).unwrap();
        page.set_read_timeout(Some(WAIT)).unwrap();
        write!(
            page,
            "GET /hmr HTTP/1.1\r\nHost: {}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n{origin}Cookie: {cookie}\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            tunnel.host
        )
        .unwrap();
        page
    };
    let own = format!("Origin: {}\r\n", tunnel.origin);
    for (origin, cookie) in [
        ("Origin: http://unrelated.example\r\n", cookie),
        ("", cookie),
        (&own, "althar-tunnel=0"),
    ] {
        let mut refused = String::new();
        join(origin, cookie).read_to_string(&mut refused).unwrap();
        assert!(refused.starts_with("HTTP/1.1 403 "), "{origin}{cookie}");
    }
    let mut page = join(&own, cookie);
    let mut heard = Vec::new();
    let mut byte = [0u8; 1];
    while !heard.ends_with(b"\x81\x02ok") {
        page.read_exact(&mut byte).unwrap();
        heard.push(byte[0]);
    }
    assert!(heard.starts_with(b"HTTP/1.1 101 "));
    page.write_all(b"ping").unwrap();
    let mut back = [0u8; 4];
    page.read_exact(&mut back).unwrap();
    assert_eq!(&back, b"ping");
    drop(tunnel);
    assert!(matches!(page.read(&mut byte), Ok(0) | Err(_)), "closed");
}

#[test]
fn passes_a_burst_over_two_sockets_and_uses_them_again() {
    let most = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
    let counted = most.clone();
    let port = app(move |mut stream| {
        while next(&mut stream).is_some() {
            let now = counted.0.fetch_add(1, Ordering::SeqCst) + 1;
            counted.1.fetch_max(now, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(20));
            counted.0.fetch_sub(1, Ordering::SeqCst);
            ok(&mut stream, "module");
        }
    });
    let worker = joined(port);
    let tunnel = Loopback::open(worker.clone()).unwrap();
    thread::scope(|scope| {
        for at in 0..10 {
            let tunnel = &tunnel;
            scope.spawn(move || {
                let got = ask(tunnel, "GET", &format!("/{at}.js"), "");
                assert_eq!((got.status, &*got.body), (200, "module"));
            });
        }
    });
    assert!(most.1.load(Ordering::SeqCst) <= 2, "two at once");
    assert!(
        worker.opened.load(Ordering::SeqCst) <= 2,
        "and no more made"
    );
}

#[test]
fn tries_a_read_once_more_while_the_worker_is_still_opening_and_never_a_write() {
    let worker = given(
        || {
            Err(OpenFailed {
                line: Some("Nothing answers on port 5320.".into()),
                unreached: true,
                answered: true,
            })
        },
        None,
    );
    let tunnel = Loopback::open(worker.clone()).unwrap();
    let got = ask(&tunnel, "GET", "/", "");
    assert_eq!(got.status, 502);
    assert!(got.body.contains("port 5320"));
    assert_eq!(worker.opened.load(Ordering::SeqCst), 2);
    assert_eq!(ask(&tunnel, "POST", "/", "x").status, 502);
    assert_eq!(worker.opened.load(Ordering::SeqCst), 3);
}

#[test]
fn tries_again_a_module_lost_on_a_stale_socket_and_never_a_write() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let port = app(move |mut stream| {
        while let Some((head, _)) = next(&mut stream) {
            let count = {
                let mut asked = seen.lock().unwrap();
                asked.push(head.split(' ').next().unwrap().to_owned());
                asked.len()
            };
            if count % 2 == 0 {
                let _ = stream.shutdown(Shutdown::Both);
                return;
            }
            ok(&mut stream, "ok");
        }
    });
    let tunnel = Loopback::open(joined(port)).unwrap();
    assert_eq!(ask(&tunnel, "GET", "/", "").body, "ok");
    assert_eq!(ask(&tunnel, "GET", "/main.js", "").body, "ok");
    assert_eq!(ask(&tunnel, "POST", "/", "once").status, 502);
    assert_eq!(*asked.lock().unwrap(), ["GET", "GET", "GET", "POST"]);
}

#[test]
fn says_why_the_run_didnt_answer_in_the_workspaces_words_without_the_older_way() {
    let line = "The worker couldn’t reach the app on port 5396.";
    let asked = Arc::new(AtomicUsize::new(0));
    let older = asked.clone();
    let worker = given(
        move || {
            Err(OpenFailed {
                line: Some(line.into()),
                unreached: false,
                answered: true,
            })
        },
        Some(Box::new(move |_, _| {
            older.fetch_add(1, Ordering::SeqCst);
            Err(OpenFailed::default())
        })),
    );
    let got = ask(&Loopback::open(worker).unwrap(), "GET", "/", "");
    assert_eq!(got.status, 502);
    assert!(got.header("content-type").unwrap().contains("text/html"));
    assert!(got.body.contains(line));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

#[test]
fn reads_a_page_whole_from_an_older_workspace_and_says_so_where_neither_way_answers() {
    let answers = Arc::new(Mutex::new(vec![
        Ok(Whole {
            status: 200,
            content_type: "text/plain".into(),
            location: None,
            body: b"from an older workspace".to_vec(),
        }),
        Ok(Whole {
            status: 302,
            content_type: "text/plain".into(),
            location: Some("https://sign-in.example/".into()),
            body: Vec::new(),
        }),
        Err(OpenFailed::default()),
    ]));
    let left = answers.clone();
    let worker = given(
        || Err(OpenFailed::default()),
        Some(Box::new(move |path, method| {
            assert_eq!((path, method), ("/a?b", "GET"));
            left.lock().unwrap().remove(0)
        })),
    );
    let tunnel = Loopback::open(worker).unwrap();
    let whole = ask(&tunnel, "GET", "/a?b", "");
    assert_eq!(
        (whole.status, &*whole.body),
        (200, "from an older workspace")
    );
    assert!(
        ask(&tunnel, "GET", "/a?b", "")
            .body
            .contains("sign-in.example")
    );
    let neither = ask(&tunnel, "GET", "/a?b", "");
    assert_eq!(neither.status, 502);
    assert!(neither.body.contains("isn’t answering"), "{}", neither.body);
}

#[test]
fn says_where_the_app_sent_it_and_escapes_the_words_it_shows() {
    let port = app(|mut stream| {
        while next(&mut stream).is_some() {
            stream
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: https://sign-in.example/authorize\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        }
    });
    let moved = ask(&Loopback::open(joined(port)).unwrap(), "GET", "/", "");
    assert_eq!(moved.status, 502);
    assert_eq!(moved.header("location"), None);
    assert!(moved.body.contains("sign-in.example"));
    let page = reason_page("<script>alert(1)</script>");
    assert!(!page.contains("<script>") && page.contains("&#60;script&#62;"));
}

#[test]
fn says_the_app_didnt_answer_where_it_never_sends_its_headers() {
    let port = app(|mut stream| {
        let _ = next(&mut stream);
        thread::sleep(WAIT);
    });
    let tunnel = Loopback::open_within(joined(port), Duration::from_millis(50)).unwrap();
    let got = ask(&tunnel, "GET", "/", "");
    assert_eq!(got.status, 502);
    assert!(got.body.contains("didn’t start answering"), "{}", got.body);
}

#[test]
fn lets_a_request_go_as_its_page_does() {
    let (tell, closed) = mpsc::channel();
    let port = app(move |mut stream| {
        let _ = next(&mut stream);
        // Never answered: it ends as the socket is let go.
        let mut byte = [0u8; 1];
        let _ = stream.read(&mut byte);
        let _ = tell.send(());
    });
    let tunnel = Loopback::open(joined(port)).unwrap();
    let mut page = TcpStream::connect(&tunnel.host).unwrap();
    write!(
        page,
        "GET / HTTP/1.1\r\nHost: {}\r\n{PREVIEW_HEADER}: {}\r\n\r\n",
        tunnel.host, tunnel.secret
    )
    .unwrap();
    thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    drop(page);
    closed.recv_timeout(WAIT).expect("the socket was let go");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_body_that_breaks_off_is_seen_to() {
    let port = app(|mut stream| {
        let _ = next(&mut stream);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel");
    });
    let tunnel = Loopback::open(joined(port)).unwrap();
    let mut page = TcpStream::connect(&tunnel.host).unwrap();
    page.set_read_timeout(Some(WAIT)).unwrap();
    write!(
        page,
        "GET / HTTP/1.1\r\nHost: {}\r\n{PREVIEW_HEADER}: {}\r\n\r\n",
        tunnel.host, tunnel.secret
    )
    .unwrap();
    let mut all = Vec::new();
    let _ = page.read_to_end(&mut all);
    assert!(
        !all.ends_with(b"0\r\n\r\n"),
        "it isn't said to be whole: {}",
        String::from_utf8_lossy(&all)
    );
}
