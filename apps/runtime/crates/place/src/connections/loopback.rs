//! The loopback address a browser sign-in comes back to with its code, answered with a page to close. It listens before the
//! address is handed out, so a quick browser finds it there, and takes only the code that comes with the state it gave.

use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::products::ProductInfo;
use althar_kit::clock::SharedClock;
use althar_web::Secret;
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

/// How much of a request is read: a browser's own headers fit well within it.
const HEAD_LIMIT: usize = 64 * 1024;

/// How long a browser has to ask, once it has connected, and to take the answer.
const ASKS_WITHIN: Duration = Duration::from_secs(30);

/// How many who connected are waited on at once: a browser opens a few.
const ASKING: usize = 32;

/// Listening for a browser to come back.
pub(super) struct Listening {
    listener: TcpListener,
    /// The port it listens on.
    pub port: u16,
    /// What the browser must bring back.
    state: String,
    /// What is signed in to.
    name: &'static str,
    clock: SharedClock,
}

/// Why a port couldn't be listened on, as Node says it.
fn listen_failed(port: u16, error: &std::io::Error) -> String {
    let at = format!("127.0.0.1:{port}");
    match error.kind() {
        ErrorKind::AddrInUse => format!("listen EADDRINUSE: address already in use {at}"),
        ErrorKind::PermissionDenied => format!("listen EACCES: permission denied {at}"),
        _ => format!("listen: {error} {at}"),
    }
}

/// An answer to a browser, whole.
fn answer(status: &str, page: &str) -> String {
    let kind = match page {
        "" => "",
        _ => "content-type: text/html; charset=utf-8\r\n",
    };
    format!(
        "HTTP/1.1 {status}\r\n{kind}content-length: {}\r\nconnection: close\r\n\r\n{page}",
        page.len()
    )
}

impl Listening {
    /// On the port asked for, or, asked for 0, any that is free: the browser comes back to whichever it is.
    pub async fn on(
        port: u16,
        state: &str,
        info: &ProductInfo,
        clock: SharedClock,
    ) -> Result<Self, ConnectorFailed> {
        let busy = |error: std::io::Error| {
            let message = format!("Port {port} is busy: {}", listen_failed(port, &error));
            ConnectorFailed::new(info.product, Reason::Unreachable, message)
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await;
        let listener = listener.map_err(busy)?;
        Ok(Self {
            port: listener.local_addr().map_err(busy)?.port(),
            listener,
            state: state.to_owned(),
            name: info.name,
            clock,
        })
    }

    /// The address the browser comes back to.
    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    /// The code the browser came back with. It listens no more once it is let go of.
    pub async fn code(&self) -> Secret {
        let mut asking = FuturesUnordered::new();
        loop {
            tokio::select! {
                Some(code) = asking.next(), if !asking.is_empty() => {
                    if let Some(code) = code {
                        return code;
                    }
                }
                accepted = self.listener.accept(), if asking.len() < ASKING => match accepted {
                    Ok((stream, _)) => asking.push(self.within(stream)),
                    // None could be taken, as with too many files open: a moment later, one may.
                    Err(_) => self.clock.sleep(Duration::from_millis(100)).await,
                },
            }
        }
    }

    /// One who connected, for as long as it is given.
    async fn within(&self, stream: TcpStream) -> Option<Secret> {
        tokio::select! {
            code = self.asked(stream) => code,
            () = self.clock.sleep(ASKS_WITHIN) => None,
        }
    }

    /// One who connected, answered: the code it brought, where it is the one waited for.
    async fn asked(&self, mut stream: TcpStream) -> Option<Secret> {
        let mut head = Vec::new();
        while !head.windows(4).any(|end| end == b"\r\n\r\n") {
            let read = stream.read_buf(&mut head).await.ok()?;
            if read == 0 || head.len() > HEAD_LIMIT {
                return None;
            }
        }
        let head = String::from_utf8_lossy(&head);
        let target = head.split(' ').nth(1).unwrap_or("/");
        let here = Url::parse(&format!("http://127.0.0.1:{}", self.port)).ok()?;
        let url = here.join(target).ok()?;
        let (said, code) = if url.path() == "/callback" {
            let given = |name: &str| {
                let mut pairs = url.query_pairs();
                pairs.find(|(key, _)| key == name).map(|(_, value)| value)
            };
            let from_althar = given("state").is_some_and(|state| state == self.state.as_str());
            let code = given("code").filter(|_| from_althar);
            let (status, says) = match code {
                Some(_) => (
                    "200 OK",
                    format!(
                        "Signed in to {}. You can close this tab and go back to Althar.",
                        self.name
                    ),
                ),
                None => (
                    "400 Bad Request",
                    "That sign-in didn’t come from Althar.".to_owned(),
                ),
            };
            let page = format!(
                "<!doctype html><meta charset=\"utf-8\"><title>Althar</title><body style=\"font:15px system-ui;margin:3rem\">{says}</body>"
            );
            (
                answer(status, &page),
                code.map(|code| Secret::new(code.as_ref())),
            )
        } else {
            (answer("404 Not Found", ""), None)
        };
        // One gone before it was answered still brought its code.
        if stream.write_all(said.as_bytes()).await.is_ok() {
            let _ = stream.shutdown().await;
        }
        code
    }
}
