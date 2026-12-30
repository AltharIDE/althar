//! What a run on a worker serves, read through it, held to packages/runtime/tests/workspace/workers/workerPreviewHttp.test.ts.

use std::io::{self, Read as _, Write as _};
use std::net::{Shutdown, TcpListener};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_rt_place::launches::preview::{
    Duplex, OpensPreview, PageAsked, Unread, preview_port, read_page,
};
use althar_wire::generated::WorkerPreviewResponse;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

const MOST: usize = 8 * 1024 * 1024;

/// A server that answers whatever it is asked with this, once, and closes.
struct Replies {
    with: Vec<u8>,
    let_go: Arc<AtomicBool>,
}

impl Replies {
    fn new(with: impl Into<Vec<u8>>) -> Self {
        Self {
            with: with.into(),
            let_go: Arc::default(),
        }
    }
}

fn reply(server: &TcpListener, with: &[u8], let_go: &AtomicBool) {
    let (mut there, _) = server.accept().unwrap();
    let mut asked = [0; 4096];
    let _ = there.read(&mut asked);
    let _ = there.write_all(with);
    let _ = there.shutdown(Shutdown::Write);
    // Until the reader lets it go.
    while there.read(&mut asked).is_ok_and(|read| read > 0) {}
    let_go.store(true, Ordering::SeqCst);
}

impl OpensPreview for Replies {
    fn open(&self, _: u16) -> BoxFuture<'static, io::Result<Box<dyn Duplex>>> {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let (with, let_go) = (self.with.clone(), self.let_go.clone());
        std::thread::spawn(move || reply(&server, &with, &let_go));
        Loopback.open(port)
    }
}

/// One nothing may be opened of.
struct Never;

impl OpensPreview for Never {
    fn open(&self, port: u16) -> BoxFuture<'static, io::Result<Box<dyn Duplex>>> {
        panic!("connected to {port}");
    }
}

/// This computer's own loopback.
struct Loopback;

impl OpensPreview for Loopback {
    fn open(&self, port: u16) -> BoxFuture<'static, io::Result<Box<dyn Duplex>>> {
        Box::pin(async move {
            let socket = tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
            Ok(Box::new(socket) as Box<dyn Duplex>)
        })
    }
}

fn page(path: &str) -> PageAsked {
    PageAsked {
        path: path.to_owned(),
        head: false,
    }
}

async fn read(open: &dyn OpensPreview) -> Result<WorkerPreviewResponse, Unread> {
    read_page(open, 5173, &page("/")).await
}

#[tokio::test]
async fn reads_a_page_and_leaves_its_cookies_where_they_are() {
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();
    let serving = async {
        let mut asked = Vec::new();
        for (method, body) in [("GET", "<h1>From the worker</h1>"), ("HEAD", "")] {
            let (mut socket, _) = server.accept().await.unwrap();
            let mut heard = vec![0; 4096];
            let read = socket.read(&mut heard).await.unwrap();
            let heard = String::from_utf8(heard[..read].to_vec()).unwrap();
            assert!(
                heard.starts_with(&format!("{method} /a?b=%20c HTTP/1.1\r\n")),
                "{heard}"
            );
            asked.push(heard.to_lowercase());
            let head = "HTTP/1.1 200 OK\r\nSet-Cookie: private=worker\r\nContent-Type: text/html\r\nContent-Length: 24\r\n\r\n";
            socket.write_all(head.as_bytes()).await.unwrap();
            socket.write_all(body.as_bytes()).await.unwrap();
        }
        asked
    };
    let reading = async {
        let mut asked = page("/a?b=%20c");
        let whole = read_page(&Loopback, port, &asked).await.unwrap();
        asked.head = true;
        (whole, read_page(&Loopback, port, &asked).await.unwrap())
    };
    let (asked, (whole, head)) = tokio::join!(serving, reading);
    for one in asked {
        assert!(one.contains("accept-encoding: identity\r\n"), "{one}");
        assert!(
            one.contains(&format!("host: 127.0.0.1:{port}\r\n")),
            "{one}"
        );
        assert!(one.contains("connection: close\r\n"), "{one}");
    }
    let is = |body: &str| WorkerPreviewResponse {
        status: 200,
        content_type: "text/html".to_owned(),
        location: None,
        body_base64: STANDARD.encode(body),
        extra: Default::default(),
    };
    assert_eq!(whole, is("<h1>From the worker</h1>"));
    assert_eq!(head, is(""));
}

#[tokio::test]
async fn refuses_what_is_no_path_before_anything_is_opened() {
    for path in [
        "missing",
        "//example.org/",
        "/test#fragment",
        "/directory\\file",
        "/space here",
        "/a\u{feff}b",
        "",
    ] {
        let read = read_page(&Never, 5173, &page(path)).await;
        assert!(matches!(read, Err(Unread::Path)), "{path}: {read:?}");
    }
}

#[test]
fn reads_the_port_of_a_server_on_the_loopback_alone() {
    for (address, port) in [
        ("http://[::1]:5173", Some(5173)),
        ("http://localhost/", Some(80)),
        ("http://127.0.0.1:3000/a", Some(3000)),
        ("http://0x7f.1:3000", Some(3000)),
        ("https://localhost:5173", None),
        ("http://0.0.0.0:5173", None),
        ("http://example.org:5173", None),
        ("bad address", None),
    ] {
        assert_eq!(preview_port(address), port, "{address}");
    }
}

#[tokio::test]
async fn a_page_sends_its_reader_nowhere_but_its_own_server() {
    let redirect = async |to: &str| {
        let head = format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n");
        read(&Replies::new(head)).await
    };
    for (to, location) in [
        ("/other?flag=1#notice", "/other?flag=1#notice"),
        ("http://localhost:5173/other", "/other"),
        ("next?", "/next"),
    ] {
        let read = redirect(to).await.unwrap();
        assert_eq!(read.status, 302);
        assert_eq!(read.content_type, "application/octet-stream");
        assert_eq!(read.location.as_deref(), Some(location), "{to}");
    }
    let long = format!("/a{}", "x".repeat(8_192));
    for to in [
        "https://localhost:5173/other",
        "http://localhost:5174/other",
        "http://example.org:5173/other",
        "http://user@localhost:5173/other",
        "http://:password@localhost:5173/other",
        &long,
    ] {
        let read = redirect(to).await;
        assert!(matches!(read, Err(Unread::Unsupported)), "{to}: {read:?}");
    }
}

#[tokio::test]
async fn refuses_what_is_encoded_too_large_or_no_page_and_lets_go_of_its_connection() {
    let long = "a".repeat(513);
    for head in [
        "HTTP/1.1 600 Invalid\r\nContent-Length: 0\r\n\r\n".to_owned(),
        "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 0\r\n\r\n".to_owned(),
        format!("HTTP/1.1 200 OK\r\nContent-Type: {long}\r\nContent-Length: 0\r\n\r\n"),
    ] {
        let read = read(&Replies::new(head.as_str())).await;
        assert!(matches!(read, Err(Unread::Unsupported)), "{head}: {read:?}");
    }
    let sized = |size: usize| {
        let head = "HTTP/1.1 200 OK\r\nContent-Encoding: identity\r\nConnection: close\r\n\r\n";
        Replies::new([head.as_bytes(), &vec![0; size]].concat())
    };
    let largest = read(&sized(MOST)).await.unwrap();
    assert_eq!(largest.body_base64.len(), MOST.div_ceil(3) * 4);
    let server = sized(MOST + 1);
    let too_large = read(&server).await;
    assert!(matches!(too_large, Err(Unread::TooLarge)), "{too_large:?}");
    while !server.let_go.load(Ordering::SeqCst) {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    // One cut short is no page either.
    let short = "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhalf";
    let read = read(&Replies::new(short)).await;
    assert!(matches!(read, Err(Unread::Http(_))), "{read:?}");
}
