//! A workspace's small bootstrap messages over HTTPS (`@althar/transport-node`'s `https/https.ts`, `httpsJson`): a
//! device's challenge, a pairing's exchange, a security key's preparation. JSON both ways, 16 KiB at most each way, a
//! fresh pinned connection for each, never a redirect followed, within ten seconds. The calls themselves go over the
//! WebSocket (`websocket`).

use std::time::Duration;

use futures_lite::{AsyncReadExt, AsyncWriteExt, FutureExt as _};
use serde_json::Value;

use super::tls::{self, Dial, host_and_port};
use crate::ApiError;

/// The most a request or an answer may hold.
pub const MAX_BODY: usize = 16 * 1024;
/// How long one may take.
const ANSWER_TIME: Duration = Duration::from_secs(10);

fn refused() -> Box<ApiError> {
    ApiError::new(
        "HostUnavailable",
        "The workspace did not accept this secure request. Check its address, certificate and pairing code.",
    )
}

/// The Host a request names: the origin's host, with its port where it isn't 443.
pub fn host_header(origin: &str) -> Option<String> {
    let (host, port) = host_and_port(origin)?;
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    Some(if port == 443 {
        host
    } else {
        format!("{host}:{port}")
    })
}

/// Sends `body` (or nothing, as a GET) to `path` on the origin, pinned to its key: the JSON it answers with a 200.
pub async fn https_json(
    origin: &str,
    pin: &str,
    dial: Option<&Dial>,
    path: &str,
    body: Option<&Value>,
    authorization: Option<&str>,
) -> Result<Value, Box<ApiError>> {
    let asking = async {
        let bytes = body.map(|body| body.to_string().into_bytes());
        if bytes.as_ref().is_some_and(|bytes| bytes.len() > MAX_BODY) {
            return Err(refused().with_detail("oversized request"));
        }
        let host = host_header(origin).ok_or_else(refused)?;
        let mut head = format!(
            "{} {path} HTTP/1.1\r\nHost: {host}\r\nAccept: application/json\r\nConnection: close\r\n",
            if bytes.is_some() { "POST" } else { "GET" }
        );
        if let Some(bytes) = &bytes {
            head.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                bytes.len()
            ));
        }
        if let Some(authorization) = authorization {
            head.push_str(&format!("Authorization: {authorization}\r\n"));
        }
        head.push_str("\r\n");
        let mut stream = tls::connect(origin, pin, dial).await?;
        let mut request = head.into_bytes();
        request.extend(bytes.unwrap_or_default());
        stream.write_all(&request).await.map_err(|_| refused())?;
        stream.flush().await.map_err(|_| refused())?;
        // Read to its end, or to an end without TLS's close: a server that closes abruptly said its answer whole.
        let mut answer = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            match stream.read(&mut chunk).await {
                Ok(0) => break,
                Ok(count) => answer.extend_from_slice(&chunk[..count]),
                Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(_) => return Err(refused()),
            }
            if answer.len() > MAX_BODY * 2 {
                break;
            }
        }
        if answer.len() > MAX_BODY * 2 {
            return Err(refused().with_detail("oversized answer"));
        }
        json_of(&answer)
    };
    asking
        .or(async {
            async_io::Timer::after(ANSWER_TIME).await;
            Err(ApiError::new(
                "HostUnavailable",
                "The workspace did not answer in time.",
            ))
        })
        .await
}

/// An answer's JSON: a 200 of `application/json`, its body whole, of a length said or chunked.
pub fn json_of(answer: &[u8]) -> Result<Value, Box<ApiError>> {
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut response = httparse::Response::new(&mut headers);
    let httparse::Status::Complete(at) = response.parse(answer).map_err(|_| refused())? else {
        return Err(refused());
    };
    let header = |name: &str| {
        response
            .headers
            .iter()
            .find(|header| header.name.eq_ignore_ascii_case(name))
            .and_then(|header| std::str::from_utf8(header.value).ok())
    };
    let json = header("content-type")
        .and_then(|kind| kind.split(';').next())
        .is_some_and(|kind| kind.trim() == "application/json");
    if response.code != Some(200) || !json {
        return Err(refused().with_detail(format!("answered {:?}", response.code)));
    }
    let rest = &answer[at..];
    let body = if header("transfer-encoding")
        .is_some_and(|coding| coding.eq_ignore_ascii_case("chunked"))
    {
        dechunked(rest).ok_or_else(refused)?
    } else if let Some(length) =
        header("content-length").and_then(|length| length.trim().parse::<usize>().ok())
    {
        rest.get(..length).ok_or_else(refused)?.to_vec()
    } else {
        rest.to_vec()
    };
    if body.len() > MAX_BODY {
        return Err(refused().with_detail("oversized answer"));
    }
    serde_json::from_slice(&body).map_err(|_| refused())
}

fn dechunked(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let line_end = rest.windows(2).position(|pair| pair == b"\r\n")?;
        let size = std::str::from_utf8(&rest[..line_end]).ok()?;
        let size = usize::from_str_radix(size.split(';').next()?.trim(), 16).ok()?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Some(body);
        }
        body.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size + 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_json_answer_of_a_length_said_or_chunked_and_nothing_else() {
        let said = b"HTTP/1.1 200 OK\r\ncontent-type: application/json; charset=utf-8\r\ncontent-length: 11\r\n\r\n{\"a\":true}\n";
        assert_eq!(json_of(said).unwrap(), serde_json::json!({ "a": true }));
        let chunked = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"a\":\r\n5\r\ntrue}\r\n0\r\n\r\n";
        assert_eq!(json_of(chunked).unwrap(), serde_json::json!({ "a": true }));
        let refused = b"HTTP/1.1 302 Found\r\nLocation: https://elsewhere\r\ncontent-type: application/json\r\n\r\n{}";
        assert!(json_of(refused).is_err());
        let html = b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\n\r\n{}";
        assert!(json_of(html).is_err());
    }

    #[test]
    fn names_the_origins_host_with_its_port_where_it_isnt_443() {
        assert_eq!(
            host_header("https://my-vps.test:6769").as_deref(),
            Some("my-vps.test:6769")
        );
        assert_eq!(
            host_header("https://h-1.eu.relay.althar.ai").as_deref(),
            Some("h-1.eu.relay.althar.ai")
        );
        assert_eq!(
            host_header("https://[::1]:8443").as_deref(),
            Some("[::1]:8443")
        );
    }
}
