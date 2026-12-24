//! The runtime's way out: a proxy of the app's own on this computer, which Node is given in the variables it follows
//! ([`super::proxy`]) and which goes on as the system says for each address, as Chromium's network did for the runtime
//! under Electron: its proxies on a Mac, on Windows and on a Linux desktop, one chosen by a script (PAC, WPAD) or SOCKS
//! among them, the next where one doesn't answer, and what the person changes while Althar runs (`net::ways_for`).
//!
//! It passes TLS on sealed, so what the runtime trusts stays the runtime's to say. Only who knows its secret goes through,
//! which is in the address the runtime is given: another account of this computer finds the port and nothing more. What the
//! runtime starts is given back the person's own variables, so it goes out as they set it up to.

use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use url::Url;

use althar_ways::{self as ways, CONNECTS, Onward};

/// The most a request says before its body.
const HEAD: usize = 64 * 1024;

/// The address of the relay the runtime's network goes through, open for as long as the app runs; none where it can't be
/// opened, and the runtime then follows what the settings say as it starts.
pub fn address() -> Option<&'static str> {
    static ADDRESS: OnceLock<Option<String>> = OnceLock::new();
    ADDRESS
        .get_or_init(|| open(crate::net::onward()).ok())
        .as_deref()
}

/// Opens a relay that goes on by `onward`: its address, with its secret.
fn open(onward: Onward) -> io::Result<String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    // Two random ids of 122 bits each.
    let secret = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let wanted = format!("Basic {}", STANDARD.encode(format!("althar:{secret}")));
    thread::Builder::new()
        .name("althar-relay".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    // As with no descriptor left: tried again, not spun on.
                    thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let (wanted, onward) = (wanted.clone(), onward.clone());
                let _ = thread::Builder::new()
                    .name("althar-way".into())
                    .spawn(move || serve(stream, &wanted, &onward));
            }
        })?;
    Ok(format!("http://althar:{secret}@127.0.0.1:{port}"))
}

/// Why a request goes nowhere, as HTTP says it.
type Status = &'static str;
const NOT_ASKED: Status = "400 Bad Request";
const NOT_KNOWN: Status =
    "407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"Althar\"";
const NO_WAY: Status = "502 Bad Gateway";

/// Serves one connection: a tunnel, which Node asks for HTTPS, or one plain request.
fn serve(mut from: TcpStream, wanted: &str, onward: &Onward) {
    let _ = from.set_read_timeout(Some(CONNECTS));
    let Ok(head) = head(&mut from) else { return };
    match asked(&head, wanted, onward) {
        Ok((mut there, first)) => {
            let told = match &first {
                Some(request) => there.write_all(request.as_bytes()),
                None => from.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n"),
            };
            if told.is_ok() {
                ways::join(from, there);
            }
        }
        Err(status) => {
            let _ = write!(
                from,
                "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
    }
}

/// What a request says before its body. A byte at a time: what comes after is the other end's.
fn head(from: &mut TcpStream) -> io::Result<String> {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > HEAD {
            return Err(io::ErrorKind::InvalidData.into());
        }
        from.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    String::from_utf8(head).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// The connection a request asks for, and, for a plain one, the request as it goes there.
fn asked(head: &str, wanted: &str, onward: &Onward) -> Result<(TcpStream, Option<String>), Status> {
    let mut lines = head.trim_end_matches("\r\n").split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(target), Some(version)) = (first.next(), first.next(), first.next())
    else {
        return Err(NOT_ASKED);
    };
    let headers: Vec<(&str, &str)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name, value.trim()))
        .collect();
    let known = (headers.iter())
        .filter(|(name, _)| name.eq_ignore_ascii_case("proxy-authorization"))
        .any(|(_, value)| same(value, wanted));
    if !known {
        return Err(NOT_KNOWN);
    }
    if method == "CONNECT" {
        let url = Url::parse(&format!("https://{target}/")).map_err(|_| NOT_ASKED)?;
        return Ok((reach(&url, onward)?, None));
    }
    let url = Url::parse(target).map_err(|_| NOT_ASKED)?;
    if url.scheme() != "http" {
        return Err(NOT_ASKED);
    }
    let query = url.query().map(|query| format!("?{query}"));
    let mut request = format!(
        "{method} {}{} {version}\r\n",
        url.path(),
        query.unwrap_or_default()
    );
    // One request a connection, so each is asked its own way.
    let own = [
        "proxy-authorization",
        "proxy-connection",
        "connection",
        "keep-alive",
    ];
    for (name, value) in headers {
        if !own.iter().any(|one| name.eq_ignore_ascii_case(one)) {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    request.push_str("Connection: close\r\n\r\n");
    Ok((reach(&url, onward)?, Some(request)))
}

fn reach(url: &Url, onward: &Onward) -> Result<TcpStream, Status> {
    let (host, port) = (url.host_str())
        .zip(url.port_or_known_default())
        .ok_or(NOT_ASKED)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    ways::to(host, port, false, onward, &|_| true).map_err(|_| NO_WAY)
}

/// Whether two are the same, told in the same time wherever they part.
fn same(said: &str, wanted: &str) -> bool {
    said.len() == wanted.len()
        && (said.bytes().zip(wanted.bytes())).fold(0, |parts, (a, b)| parts | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::runtime::proxy::{System, found, runtime_env};

    /// A server that answers with what it was sent before the body.
    fn echoes() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let said = head(&mut stream).unwrap();
                let _ = write!(stream, "HTTP/1.1 200 OK\r\n\r\n{said}");
            }
        });
        port
    }

    /// The person's own proxy, which tunnels everywhere to `there`: what each asked of it.
    fn proxy(there: u16) -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let kept = asked.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let said = head(&mut stream).unwrap();
                kept.lock().unwrap().push(said);
                stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
                let to = TcpStream::connect(("127.0.0.1", there)).unwrap();
                thread::spawn(move || ways::join(stream, to));
            }
        });
        (port, asked)
    }

    fn by(ways: impl Fn(&str) -> Vec<String> + Send + Sync + 'static) -> Onward {
        Onward {
            upstream: Arc::new(ways),
            secures: None,
        }
    }

    /// What the relay at `address` answers `request`, signed as Node signs its own.
    fn ask(address: &str, request: &str, signed: bool) -> String {
        let url = Url::parse(address).unwrap();
        let mut stream = TcpStream::connect(("127.0.0.1", url.port().unwrap())).unwrap();
        let who = STANDARD.encode(format!("althar:{}", url.password().unwrap()));
        let who = match signed {
            true => format!("Proxy-Authorization: Basic {who}\r\n"),
            false => String::new(),
        };
        let (first, rest) = request.split_once("\r\n").unwrap();
        write!(stream, "{first}\r\n{who}{rest}").unwrap();
        let mut said = String::new();
        stream.read_to_string(&mut said).unwrap();
        said
    }

    #[test]
    fn it_goes_through_the_proxy_said_for_each_address_and_the_next_where_one_is_gone() {
        let there = echoes();
        let (port, asked) = proxy(there);
        let gone = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let address = open(by(move |url| {
            assert_eq!(url, "https://git.company.example:443/");
            vec![
                format!("http://{gone}"),
                format!("http://me:pass@127.0.0.1:{port}"),
            ]
        }));
        let request = "CONNECT git.company.example:443 HTTP/1.1\r\n\r\nGET /api HTTP/1.1\r\n\r\n";
        let said = ask(&address.unwrap(), request, true);
        assert!(
            said.starts_with("HTTP/1.1 200 Connection Established\r\n\r\n"),
            "{said}"
        );
        assert!(said.ends_with("GET /api HTTP/1.1\r\n\r\n"), "{said}");
        let asked = asked.lock().unwrap();
        assert!(
            asked[0].starts_with("CONNECT git.company.example:443 "),
            "{asked:?}"
        );
        assert!(
            asked[0].contains("Proxy-Authorization: Basic bWU6cGFzcw=="),
            "{asked:?}"
        );
    }

    #[test]
    fn it_follows_what_the_system_says_as_it_changes() {
        let there = echoes();
        let (port, asked) = proxy(there);
        let ways: Arc<Mutex<Vec<String>>> = Arc::default();
        let says = ways.clone();
        let address = open(by(move |_| says.lock().unwrap().clone())).unwrap();
        let request = format!("CONNECT 127.0.0.1:{there} HTTP/1.1\r\n\r\nGET / HTTP/1.1\r\n\r\n");
        assert!(ask(&address, &request, true).contains("GET /"));
        assert_eq!(asked.lock().unwrap().len(), 0);
        ways.lock()
            .unwrap()
            .push(format!("http://127.0.0.1:{port}"));
        assert!(ask(&address, &request, true).contains("GET /"));
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_plain_request_goes_as_its_server_reads_one_without_the_secret() {
        let there = echoes();
        let address = open(by(|_| Vec::new())).unwrap();
        let request = format!(
            "GET http://127.0.0.1:{there}/a?b=c HTTP/1.1\r\nHost: 127.0.0.1:{there}\r\nConnection: keep-alive\r\n\r\n"
        );
        let said = ask(&address, &request, true);
        let wanted =
            format!("GET /a?b=c HTTP/1.1\r\nHost: 127.0.0.1:{there}\r\nConnection: close\r\n\r\n");
        assert_eq!(said, format!("HTTP/1.1 200 OK\r\n\r\n{wanted}"));
    }

    #[test]
    fn it_lets_through_only_who_knows_its_secret_and_says_where_there_is_no_way() {
        let there = echoes();
        let address = open(by(|_| Vec::new())).unwrap();
        let request = format!("CONNECT 127.0.0.1:{there} HTTP/1.1\r\n\r\n");
        let said = ask(&address, &request, false);
        assert!(said.starts_with("HTTP/1.1 407 "), "{said}");
        let gone = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let said = ask(&address, &format!("CONNECT {gone} HTTP/1.1\r\n\r\n"), true);
        assert!(said.starts_with("HTTP/1.1 502 "), "{said}");
    }

    /// Node, started as the runtime is, on `script`: what it said.
    fn node(address: &str, script: &str) -> String {
        let node = crate::runtime::launch::find_node(None).unwrap();
        let proxy = found(&|_| None, Some(System::Relay(address.to_owned())));
        let said = runtime_env(&proxy, &|_| None);
        assert!(said.follow);
        let given = said
            .set
            .iter()
            .filter_map(|(name, value)| Some((name, value.as_ref()?)));
        let done = std::process::Command::new(node)
            .args(["--use-env-proxy", "-e", script])
            .envs(given)
            .output()
            .unwrap();
        let (out, error) = (done.stdout, String::from_utf8_lossy(&done.stderr));
        assert!(done.status.success(), "{error}");
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn node_goes_out_through_it_by_fetch_and_by_its_own_http() {
        let there = echoes();
        let (port, asked) = proxy(there);
        let address = open(by(move |_| vec![format!("http://127.0.0.1:{port}")])).unwrap();
        // Names only the proxy knows, as a company's own are.
        let script = "const { get } = require('node:http');
            fetch('http://tracker.company.example/a').then((one) => one.text()).then((said) => {
              console.log(said.split('\\r\\n')[0]);
              get('http://git.company.example/b?c', (two) => two.setEncoding('utf8').on('data', (said) => console.log(said.split('\\r\\n')[0])))
            })";
        let said = node(&address, script);
        assert_eq!(said, "GET /a HTTP/1.1\nGET /b?c HTTP/1.1\n");
        let asked = asked.lock().unwrap();
        assert!(
            asked[0].starts_with("CONNECT tracker.company.example:80 "),
            "{asked:?}"
        );
        assert!(
            asked[1].starts_with("CONNECT git.company.example:80 "),
            "{asked:?}"
        );
    }
}
