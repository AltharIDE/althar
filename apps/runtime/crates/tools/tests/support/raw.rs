//! A request's bytes sent on a connection of its own, and the answer read as it came, as the TypeScript's `exchange` reads
//! it (packages/runtime/tests/support/toolTestServer.ts).
#![allow(dead_code, reason = "each test file uses its own part")]

use std::time::Duration;

use althar_rules::json::Json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// What came back.
#[derive(Debug, Default, PartialEq)]
pub struct Raw {
    pub head: Vec<String>,
    pub body: String,
    pub open: bool,
}

/// The request's own bytes, as the TypeScript's `bytesOf` writes them; `asked` is what the vectors keep of it.
pub fn bytes_of(asked: &Json, authorization: Option<&str>) -> Vec<u8> {
    let letters = asked.field("letters");
    let body = match (letters, asked.field("text"), asked.field("body")) {
        (Some(Json::Number(letters)), ..) => format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"count_letters","arguments":{{"text":"{}"}}}}}}"#,
            "x".repeat(*letters as usize)
        ),
        (_, Some(text), _) => text.text().unwrap().to_owned(),
        (.., Some(body)) => althar_tools::json::written(body),
        _ => String::new(),
    };
    let mut headers = vec![
        ("host".to_owned(), "127.0.0.1".to_owned()),
        ("content-type".to_owned(), "application/json".to_owned()),
        (
            "accept".to_owned(),
            "application/json, text/event-stream".to_owned(),
        ),
    ];
    if let Some(authorization) = authorization {
        headers.push(("authorization".to_owned(), authorization.to_owned()));
    }
    for (name, value) in asked
        .field("headers")
        .map_or(Vec::new(), |headers| headers.object().unwrap().entries())
    {
        headers.retain(|(kept, _)| kept != name);
        if let Some(value) = value.text() {
            headers.push((name.to_owned(), value.to_owned()));
        }
    }
    if !body.is_empty() {
        headers.push(("content-length".to_owned(), body.len().to_string()));
    }
    let said = |name, or| {
        asked
            .field(name)
            .and_then(Json::text)
            .unwrap_or(or)
            .to_owned()
    };
    let headers: String = (headers.iter())
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let (method, path) = (said("method", "POST"), said("path", "/mcp"));
    format!("{method} {path} HTTP/1.1\r\n{headers}\r\n{body}").into_bytes()
}

fn at(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|here| here == what)
}

/// A body as its head says it is written, and whether all of it is there.
fn body_of(head: &[String], from: &[u8]) -> (Vec<u8>, bool) {
    let said = |name: &str| {
        (head.iter()).find_map(|line| line.to_lowercase().strip_prefix(name).map(str::to_owned))
    };
    if let Some(length) = said("content-length: ") {
        return (from.to_vec(), from.len() >= length.parse().unwrap());
    }
    if said("transfer-encoding: ").as_deref() != Some("chunked") {
        return (from.to_vec(), false);
    }
    let (mut body, mut rest) = (Vec::new(), from);
    loop {
        let Some(line) = at(rest, b"\r\n") else {
            return (body, false);
        };
        let size = usize::from_str_radix(std::str::from_utf8(&rest[..line]).unwrap(), 16).unwrap();
        rest = &rest[line + 2..];
        if size == 0 {
            return (body, rest.len() >= 2);
        }
        if rest.len() < size + 2 {
            body.extend_from_slice(rest);
            return (body, false);
        }
        body.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}

/// Reads one answer off a connection: waited for however busy the machine is, then over once quiet for `patience`.
pub async fn read(socket: &mut TcpStream, bodiless: bool, patience: Duration) -> Raw {
    let mut heard = Vec::new();
    let mut chunk = vec![0; 64 * 1024];
    loop {
        let waits = if heard.is_empty() {
            patience.max(Duration::from_secs(20))
        } else {
            patience
        };
        let read = timeout(waits, socket.read(&mut chunk)).await;
        let count = match read {
            Ok(Ok(count)) => count,
            _ => 0,
        };
        heard.extend_from_slice(&chunk[..count]);
        let Some(end) = at(&heard, b"\r\n\r\n") else {
            if count == 0 {
                return Raw::default();
            }
            continue;
        };
        let head = String::from_utf8(heard[..end].to_vec()).unwrap();
        let head: Vec<String> = head.split("\r\n").map(str::to_owned).collect();
        let (body, whole) = body_of(&head, &heard[end + 4..]);
        if count > 0 && !whole && !bodiless {
            continue;
        }
        let mut said: Vec<String> = (head[1..].iter())
            .map(|line| {
                let (name, value) = line.split_once(':').unwrap();
                format!("{}:{value}", name.to_lowercase())
            })
            .filter(|line| {
                !["date:", "content-length:", "transfer-encoding:"]
                    .iter()
                    .any(|name| line.starts_with(name))
            })
            .collect();
        said.sort();
        said.insert(0, head[0].clone());
        return Raw {
            head: said,
            body: String::from_utf8(body).unwrap(),
            open: !whole && !bodiless && read.is_err(),
        };
    }
}

/// Sends a request on a connection of its own, and reads its answer.
pub async fn exchange(port: u16, sent: &[u8]) -> Raw {
    let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    // One refused before all of it is read may be cut as it is sent; what came back by then is the answer.
    let _ = socket.write_all(sent).await;
    let bodiless = sent.starts_with(b"HEAD ");
    read(&mut socket, bodiless, Duration::from_millis(400)).await
}
