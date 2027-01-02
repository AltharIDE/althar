//! Signing in to a proxy as the system's own account, as Chromium did for the app's requests under Electron: with the
//! ticket or the password the person signed in to the computer with, which Althar never sees. The system makes each
//! token: Windows' SSPI ([`windows`]) by Negotiate or NTLM, and GSSAPI ([`gss`]) on a Mac and on Linux, by Negotiate.
//!
//! Only a proxy the system says is signed in to, never a server, and only one that asks. One with a name and password in
//! its address is ureq's to sign in to.

use std::io::{self, Read as _, Write as _};
use std::net::TcpStream;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ureq::Error;
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, Transport,
};

#[cfg(unix)]
mod gss;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use gss::begin;
#[cfg(windows)]
use windows::begin;

/// How long the proxy has to answer each time.
const ANSWERS: Duration = Duration::from_secs(20);
/// The most a proxy says before a body, and in one it is asked again after.
const MOST: usize = 256 * 1024;
/// How often a proxy may ask on: NTLM takes two, Negotiate a few.
const LEGS: usize = 6;

/// One sign-in under way, as the system carries it on.
trait SignsIn {
    /// The next thing to say to the proxy, after what it said last (nothing at first); none where the system can't.
    fn next(&mut self, said: Option<&[u8]>) -> Option<Vec<u8>>;
}

/// Begins a sign-in of this kind to the proxy of this name; none where the system has none of the kind.
type Begins = fn(kind: &str, host: &str) -> Option<Box<dyn SignsIn>>;

/// The kinds, the one preferred first, as Chromium preferred them.
const KINDS: [&str; 2] = ["Negotiate", "NTLM"];

/// What a proxy answered to `CONNECT`.
struct Answer {
    status: u16,
    /// Each way to sign in it takes, with what it says of it.
    offers: Vec<(String, String)>,
    /// Whether the same connection may be asked again.
    keeps: bool,
}

impl Answer {
    fn offers(&self, kind: &str) -> Option<&str> {
        (self.offers.iter())
            .find(|(offered, _)| offered.eq_ignore_ascii_case(kind))
            .map(|(_, says)| says.as_str())
    }
}

/// Asks the proxy for a way to `target`, `signed` as the kind says, and reads its answer whole where it isn't one.
fn ask(there: &mut TcpStream, target: &str, signed: Option<(&str, &[u8])>) -> io::Result<Answer> {
    let signed = match signed {
        Some((kind, token)) => {
            format!("Proxy-Authorization: {kind} {}\r\n", STANDARD.encode(token))
        }
        None => String::new(),
    };
    there.write_all(
        format!(
            "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nUser-Agent: Althar/{}\r\nProxy-Connection: Keep-Alive\r\n{signed}\r\n",
            crate::VERSION
        )
        .as_bytes(),
    )?;
    // A byte at a time: what comes after a way is the other end's.
    let bad = || io::Error::from(io::ErrorKind::InvalidData);
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > MOST {
            return Err(bad());
        }
        there.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or_default();
    let status = (first.split(' ').nth(1).and_then(|said| said.parse().ok())).ok_or_else(bad)?;
    let mut answer = Answer {
        status,
        offers: Vec::new(),
        keeps: !first.starts_with("HTTP/1.0"),
    };
    let mut long = None;
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "proxy-authenticate" => {
                let (kind, says) = value.split_once(' ').unwrap_or((value, ""));
                answer
                    .offers
                    .push((kind.to_owned(), says.trim().to_owned()));
            }
            "content-length" => long = value.parse::<usize>().ok(),
            "connection" | "proxy-connection" => {
                if value.eq_ignore_ascii_case("close") {
                    answer.keeps = false;
                } else if value.eq_ignore_ascii_case("keep-alive") {
                    answer.keeps = true;
                }
            }
            _ => {}
        }
    }
    if !(200..300).contains(&status) {
        match long.filter(|long| *long <= MOST) {
            Some(long) if answer.keeps => there.read_exact(&mut vec![0; long])?,
            // Its page's end isn't known, so neither is where its next answer begins.
            _ => answer.keeps = false,
        }
    }
    Ok(answer)
}

/// A way to `target` through the proxy `connect` connects to, named `host`: signed in to where it asks.
fn way(
    connect: &dyn Fn() -> io::Result<TcpStream>,
    host: &str,
    target: &str,
    begin: Begins,
) -> Result<TcpStream, Error> {
    let connect = || {
        let there = connect()?;
        there.set_read_timeout(Some(ANSWERS))?;
        there.set_write_timeout(Some(ANSWERS))?;
        Ok::<_, io::Error>(there)
    };
    let mut there = connect()?;
    let mut answer = ask(&mut there, target, None)?;
    let asks = answer.status;
    if asks == 407 {
        let offered: Vec<&str> = (KINDS.into_iter())
            .filter(|kind| answer.offers(kind).is_some())
            .collect();
        for kind in offered {
            let Some(mut signs) = begin(kind, host) else {
                continue;
            };
            let Some(mut token) = signs.next(None) else {
                continue;
            };
            if !answer.keeps {
                there = connect()?;
            }
            for _ in 0..LEGS {
                answer = ask(&mut there, target, Some((kind, &token)))?;
                if answer.status != 407 {
                    break;
                }
                let said = answer.offers(kind).unwrap_or_default();
                let next = match STANDARD.decode(said) {
                    // Refused: it asks from the start again.
                    Ok(said) if said.is_empty() || !answer.keeps => None,
                    Ok(said) => signs.next(Some(&said)),
                    Err(_) => None,
                };
                match next {
                    Some(next) => token = next,
                    None => break,
                }
            }
            if answer.status != 407 {
                break;
            }
            // Another kind begins on a connection of its own, as NTLM signs in a connection.
            answer.keeps = false;
        }
    }
    if (200..300).contains(&answer.status) {
        there.set_read_timeout(None)?;
        there.set_write_timeout(None)?;
        return Ok(there);
    }
    Err(Error::ConnectProxyFailed(format!(
        "proxy server responded {}",
        answer.status
    )))
}

/// Connects to `target` through the proxy at `host` and `port`, whose `CONNECT` ureq's own connector then has no need to
/// send. `connect` connects to the proxy, over TLS where its address says so.
pub(crate) struct ThroughProxy {
    pub host: String,
    pub connect: Box<dyn Fn() -> io::Result<TcpStream> + Send + Sync>,
}

impl std::fmt::Debug for ThroughProxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThroughProxy")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

impl Connector<()> for ThroughProxy {
    type Out = Way;

    fn connect(&self, details: &ConnectionDetails, _: Option<()>) -> Result<Option<Way>, Error> {
        let to = details.uri;
        let https = to.scheme_str() == Some("https");
        let port = to.port_u16().unwrap_or(if https { 443 } else { 80 });
        let host = to.host().ok_or(Error::HostNotFound)?;
        let stream = way(&self.connect, &self.host, &format!("{host}:{port}"), begin)?;
        let sizes = (
            details.config.input_buffer_size(),
            details.config.output_buffer_size(),
        );
        Ok(Some(Way {
            stream,
            buffers: LazyBuffers::new(sizes.0, sizes.1),
        }))
    }
}

/// A connection a proxy joined, as ureq speaks on one.
pub(crate) struct Way {
    stream: TcpStream,
    buffers: LazyBuffers,
}

impl std::fmt::Debug for Way {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Way")
            .field("stream", &self.stream)
            .finish_non_exhaustive()
    }
}

/// What a socket's time running out is, as ureq says it.
fn timed(error: io::Error, timeout: &NextTimeout) -> Error {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Error::Timeout(timeout.reason),
        _ => error.into(),
    }
}

impl Transport for Way {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        let timeout = timeout.for_write();
        self.stream
            .set_write_timeout(timeout.not_zero().map(|left| *left))?;
        let output = &self.buffers.output()[..amount];
        (self.stream.write_all(output)).map_err(|error| timed(error, &timeout))
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        let timeout = timeout.for_read();
        self.stream
            .set_read_timeout(timeout.not_zero().map(|left| *left))?;
        let read = loop {
            match self.stream.read(self.buffers.input_append_buf()) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                read => break read.map_err(|error| timed(error, &timeout))?,
            }
        };
        self.buffers.input_appended(read);
        Ok(read > 0)
    }

    fn is_open(&mut self) -> bool {
        // Nothing waits to be read on one that is idle and open.
        if self.stream.set_nonblocking(true).is_err() {
            return false;
        }
        let idle = matches!(self.stream.peek(&mut [0]), Err(error) if error.kind() == io::ErrorKind::WouldBlock);
        idle && self.stream.set_nonblocking(false).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    use super::*;

    /// A sign-in in small: "one", then what the proxy said, answered.
    struct Fake(&'static str);

    impl SignsIn for Fake {
        fn next(&mut self, said: Option<&[u8]>) -> Option<Vec<u8>> {
            Some(match said {
                None => format!("{} one", self.0).into_bytes(),
                Some(said) => [b"answers ", said].concat(),
            })
        }
    }

    fn fake(kind: &str, host: &str) -> Option<Box<dyn SignsIn>> {
        assert_eq!(host, "proxy.company.example");
        Some(Box::new(Fake(if kind == "NTLM" {
            "ntlm"
        } else {
            "negotiate"
        })))
    }

    /// A proxy that answers each request as `answers` says of what signs it, its number and its connection's: what it
    /// was asked, and what is said through it after.
    fn proxy(
        answers: impl Fn(Option<&str>, usize) -> String + Send + 'static,
    ) -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let kept = asked.clone();
        thread::spawn(move || {
            for (at, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                loop {
                    let mut head = Vec::new();
                    let mut byte = [0];
                    while !head.ends_with(b"\r\n\r\n") {
                        if stream.read(&mut byte).unwrap_or(0) == 0 {
                            break;
                        }
                        head.push(byte[0]);
                    }
                    if head.is_empty() {
                        break;
                    }
                    let head = String::from_utf8(head).unwrap();
                    let signed = (head.split("\r\n"))
                        .find_map(|line| line.strip_prefix("Proxy-Authorization: "))
                        .map(|signed| {
                            let (kind, token) = signed.split_once(' ').unwrap();
                            let token = STANDARD.decode(token).unwrap();
                            format!("{kind} {}", String::from_utf8(token).unwrap())
                        });
                    kept.lock()
                        .unwrap()
                        .push(format!("{at}: {}", signed.as_deref().unwrap_or("unsigned")));
                    let answer = answers(signed.as_deref(), at);
                    stream.write_all(answer.as_bytes()).unwrap();
                    if answer.contains("200") || answer.contains("close") {
                        break;
                    }
                }
            }
        });
        (port, asked)
    }

    fn through(port: u16) -> Result<TcpStream, Error> {
        way(
            &|| TcpStream::connect(("127.0.0.1", port)),
            "proxy.company.example",
            "github.com:443",
            fake,
        )
    }

    fn asks(kind: &str, more: &str) -> String {
        format!(
            "HTTP/1.1 407 Sign in\r\nProxy-Authenticate: Basic realm=\"x\"\r\nProxy-Authenticate: {kind}\r\n{more}Content-Length: 4\r\n\r\npage"
        )
    }

    #[test]
    fn signs_in_over_one_connection_as_ntlm_needs() {
        let challenge = STANDARD.encode("two");
        let (port, asked) = proxy(move |signed, _| match signed {
            None => asks("NTLM", ""),
            Some("NTLM ntlm one") => asks(&format!("NTLM {challenge}"), ""),
            Some("NTLM answers two") => "HTTP/1.1 200 OK\r\n\r\nafter".into(),
            Some(other) => panic!("{other}"),
        });
        let mut there = through(port).unwrap();
        assert_eq!(
            *asked.lock().unwrap(),
            ["0: unsigned", "0: NTLM ntlm one", "0: NTLM answers two"]
        );
        // What comes after the way is whole.
        let mut said = String::new();
        there.read_to_string(&mut said).unwrap();
        assert_eq!(said, "after");
    }

    #[test]
    fn begins_again_on_a_connection_of_its_own_where_the_proxy_closed_the_first() {
        let (port, asked) = proxy(|signed, _| match signed {
            None => asks("Negotiate", "Connection: close\r\n"),
            Some(_) => "HTTP/1.1 200 OK\r\n\r\n".into(),
        });
        through(port).unwrap();
        assert_eq!(
            *asked.lock().unwrap(),
            ["0: unsigned", "1: Negotiate negotiate one"]
        );
    }

    #[test]
    fn tries_ntlm_where_negotiate_is_refused_and_says_a_refusal_as_one() {
        let (port, asked) = proxy(|_, _| asks("Negotiate", "Proxy-Authenticate: NTLM\r\n"));
        let refused = through(port).unwrap_err().to_string();
        assert!(refused.contains("407"), "{refused}");
        assert_eq!(
            *asked.lock().unwrap(),
            [
                "0: unsigned",
                "0: Negotiate negotiate one",
                "1: NTLM ntlm one"
            ]
        );
    }

    #[test]
    fn asks_nothing_of_the_system_for_a_proxy_that_asks_nothing() {
        let (port, asked) = proxy(|_, _| "HTTP/1.1 200 OK\r\n\r\n".into());
        through(port).unwrap();
        assert_eq!(*asked.lock().unwrap(), ["0: unsigned"]);
        let (port, asked) = proxy(|_, _| "HTTP/1.1 403 No\r\nContent-Length: 0\r\n\r\n".into());
        assert!(through(port).unwrap_err().to_string().contains("403"));
        assert_eq!(asked.lock().unwrap().len(), 1);
    }
}
