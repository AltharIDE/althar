//! The one way out of a canvas's pages (`Purpose::Canvas`): a SOCKS proxy of Althar's own on this computer, which joins them
//! to anywhere but Althar's own listeners. Electron refused those in the session's requests (`reachesAlthar`,
//! `main/canvases/views.ts`), a WebSocket's among them; CEF's request handler never hears of a WebSocket, nor of WebRTC over
//! TCP. This stands under the page's scripts, its frames and its workers alike, and judges an address as it resolves.
//!
//! What it joins goes on through the person's own proxies where the app says any (`Upstream`).

use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use althar_ways::{self as ways, CONNECTS, Refused};
pub use althar_ways::{Onward, Secures, Upstream};

use crate::rules::is_loopback;

/// SOCKS's answers.
const JOINED: u8 = 0;
const NOT_ALLOWED: u8 = 2;
const UNREACHABLE: u8 = 4;
const UNSUPPORTED: u8 = 7;

/// The ports of Althar's own listeners said so far. One is kept from canvases from then on, those open already too.
#[derive(Clone, Default)]
pub struct Kept(Arc<Mutex<HashSet<u16>>>);

impl Kept {
    pub fn keep(&self, ports: impl IntoIterator<Item = u16>) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.extend(ports);
    }

    fn has(&self, port: u16) -> bool {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.contains(&port)
    }
}

/// Opens the gate, on a port of its own that this gives, for as long as the app runs.
pub fn open(kept: Kept, onward: Onward) -> io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    kept.keep([port]);
    thread::Builder::new()
        .name("canvas-gate".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    // As with no descriptor left: tried again, not spun on.
                    thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let (kept, onward) = (kept.clone(), onward.clone());
                let _ = thread::Builder::new()
                    .name("canvas-gate-way".into())
                    .spawn(move || joined(stream, &kept, &onward));
            }
        })?;
    Ok(port)
}

/// Serves one connection: where it goes, whether it may, and then what either end says, until both are done.
fn joined(mut page: TcpStream, kept: &Kept, onward: &Onward) {
    let _ = page.set_read_timeout(Some(CONNECTS));
    let _ = page.set_nodelay(true);
    let answer = match asked(&mut page) {
        Ok(Some((host, port))) => reach(&host, port, kept, onward),
        Ok(None) => Err(UNSUPPORTED),
        Err(_) => return,
    };
    let said = answer.as_ref().err().copied().unwrap_or(JOINED);
    let told = page.write_all(&[5, said, 0, 1, 0, 0, 0, 0, 0, 0]);
    let (Ok(there), Ok(())) = (answer, told) else {
        return;
    };
    ways::join(page, there);
}

/// Where a connection asks to go (RFC 1928); none for what isn't a plain connection. Anything not SOCKS fails.
fn asked(page: &mut TcpStream) -> io::Result<Option<(String, u16)>> {
    let not = || io::Error::from(io::ErrorKind::InvalidData);
    let [version, methods] = read(page)?;
    if version != 5 {
        return Err(not());
    }
    let mut offered = vec![0; usize::from(methods)];
    page.read_exact(&mut offered)?;
    if !offered.contains(&0) {
        page.write_all(&[5, 0xff])?;
        return Err(not());
    }
    page.write_all(&[5, 0])?;
    let [version, command, _, kind] = read(page)?;
    if version != 5 {
        return Err(not());
    }
    let host = match kind {
        1 => IpAddr::from(read::<4>(page)?).to_string(),
        4 => IpAddr::from(read::<16>(page)?).to_string(),
        3 => {
            let [long] = read(page)?;
            let mut name = vec![0; usize::from(long)];
            page.read_exact(&mut name)?;
            String::from_utf8(name).map_err(|_| not())?
        }
        _ => return Err(not()),
    };
    let port = u16::from_be_bytes(read(page)?);
    Ok((command == 1).then_some((host, port)))
}

fn read<const N: usize>(from: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Whether an address is this computer's own by itself: loopback, or the unspecified one, which reaches it too.
fn is_here(address: IpAddr) -> bool {
    let address = address.to_canonical();
    address.is_loopback() || address.is_unspecified()
}

/// Connects to `host`, unless it is one of Althar's own listeners: by its name, or by what the name resolves to.
fn reach(host: &str, port: u16, kept: &Kept, onward: &Onward) -> Result<TcpStream, u8> {
    // A name written with its root's dot is the same name.
    let host = host.trim_end_matches('.');
    let here = is_loopback(host);
    if kept.has(port) && here {
        return Err(NOT_ALLOWED);
    }
    let allows = |at: SocketAddr| !(kept.has(at.port()) && is_here(at.ip()));
    ways::to(host, port, here, onward, &allows).map_err(|refused| match refused {
        Refused::NotAllowed => NOT_ALLOWED,
        Refused::Unreachable => UNREACHABLE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by(upstream: Upstream) -> Onward {
        Onward {
            upstream,
            secures: None,
        }
    }

    fn direct() -> Onward {
        by(Arc::new(|_: &str| Vec::new()))
    }

    /// Answers each connection with a word.
    fn server(word: &'static str) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let _ = stream.unwrap().write_all(word.as_bytes());
            }
        });
        port
    }

    fn ask(gate: u16, kind: u8, host: &[u8], port: u16) -> (u8, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", gate)).unwrap();
        stream.write_all(&[5, 1, 0]).unwrap();
        assert_eq!(read::<2>(&mut stream).unwrap(), [5, 0]);
        let mut asks = vec![5, 1, 0, kind];
        if kind == 3 {
            asks.push(host.len() as u8);
        }
        asks.extend(host);
        asks.extend(port.to_be_bytes());
        stream.write_all(&asks).unwrap();
        let answer = read::<10>(&mut stream).unwrap()[1];
        let mut said = String::new();
        if answer == JOINED {
            stream.read_to_string(&mut said).unwrap();
        }
        (answer, said)
    }

    #[test]
    fn it_joins_anywhere_but_althars_own_listeners_however_they_are_named() {
        let (althar, other) = (server("althar"), server("other"));
        let kept = Kept::default();
        let gate = open(kept.clone(), direct()).unwrap();
        // Not one of its own yet: a listener opened after a canvas is kept from it as soon as it is said.
        assert_eq!(ask(gate, 3, b"localhost", althar).1, "althar");
        kept.keep([althar]);
        for name in [
            "localhost",
            "LOCALHOST.",
            "127.0.0.1",
            "127.8.9.10",
            "a.localhost",
            "0.0.0.0",
            "::1",
            "::ffff:127.0.0.1",
            "2130706433",
            "0x7f.1",
        ] {
            assert_ne!(ask(gate, 3, name.as_bytes(), althar).0, JOINED, "{name}");
        }
        assert_eq!(ask(gate, 1, &[127, 0, 0, 1], althar).0, NOT_ALLOWED);
        assert_eq!(ask(gate, 1, &[0, 0, 0, 0], althar).0, NOT_ALLOWED);
        let mapped = Ipv4Addr::LOCALHOST.to_ipv6_mapped().octets();
        assert_eq!(ask(gate, 4, &mapped, althar).0, NOT_ALLOWED);
        assert_eq!(ask(gate, 3, b"localhost", gate).0, NOT_ALLOWED);
        assert_eq!(
            ask(gate, 1, &[127, 0, 0, 1], other),
            (JOINED, "other".into())
        );
        assert_eq!(ask(gate, 3, b"a.localhost", other).1, "other");
    }

    /// The name and port a SOCKS proxy is asked for.
    fn asked_of(stream: &mut TcpStream) -> String {
        let [5, 1, 0, 3, long] = read::<5>(stream).unwrap() else {
            panic!("not asked by a name");
        };
        let mut name = vec![0; usize::from(long)];
        stream.read_exact(&mut name).unwrap();
        let port = u16::from_be_bytes(read::<2>(stream).unwrap());
        format!("{}:{port}", String::from_utf8(name).unwrap())
    }

    #[test]
    fn it_goes_on_through_a_socks_proxy_or_directly_as_the_system_says() {
        // The person's SOCKS proxy, which alone knows where `far.invalid` is, and nowhere else.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socks = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                assert_eq!(read::<3>(&mut stream).unwrap(), [5, 1, 0]);
                stream.write_all(&[5, 0]).unwrap();
                let there = asked_of(&mut stream);
                let answer = if there == "far.invalid:443" {
                    JOINED
                } else {
                    UNREACHABLE
                };
                stream
                    .write_all(&[5, answer, 0, 1, 0, 0, 0, 0, 0, 0])
                    .unwrap();
                if answer == JOINED {
                    stream.write_all(b"far").unwrap();
                }
            }
        });
        let ways: Upstream = Arc::new(move |to: &str| {
            if to.contains("inside") {
                return vec!["direct://".to_owned()];
            }
            vec![format!("socks5://127.0.0.1:{socks}")]
        });
        let gate = open(Kept::default(), by(ways)).unwrap();
        assert_eq!(ask(gate, 3, b"far.invalid", 443), (JOINED, "far".into()));
        assert_ne!(ask(gate, 3, b"inside.invalid", 443).0, JOINED);
        assert_ne!(ask(gate, 3, b"nowhere.invalid", 443).0, JOINED);
    }

    #[test]
    fn it_goes_on_through_the_persons_own_proxy() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.extend(read::<1>(&mut stream).unwrap());
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
            stream.write_all(&head).unwrap();
        });
        let proxy: Upstream = Arc::new(move |to: &str| {
            assert_eq!(to, "https://cdn.example:443/");
            vec![
                // No TLS here, and nothing listens there: the next is tried.
                "https://127.0.0.1:9".to_owned(),
                "http://127.0.0.1:9".to_owned(),
                format!("http://me:p%40ss@127.0.0.1:{port}"),
            ]
        });
        let gate = open(Kept::default(), by(proxy)).unwrap();
        let (answer, said) = ask(gate, 3, b"cdn.example", 443);
        assert_eq!(answer, JOINED);
        assert!(
            said.starts_with("CONNECT cdn.example:443 HTTP/1.1\r\n"),
            "{said}"
        );
        assert!(
            said.contains("Proxy-Authorization: Basic bWU6cEBzcw==\r\n"),
            "{said}"
        );
    }
}
