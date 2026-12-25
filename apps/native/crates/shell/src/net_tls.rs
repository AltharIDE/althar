//! A connection spoken to over TLS and handed on in the clear, on this computer: for a proxy whose address is `https://`,
//! through which a canvas's pages go (`althar_web`'s gate, which passes on plain connections).

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection};

/// As much as is passed on at once.
const PIECE: usize = 16 * 1024;

/// How long the server may say nothing before it has shown who it is.
const SHOWS_WITHIN: Duration = Duration::from_secs(20);

/// Speaks TLS on `there`, to a server of this name, and gives the end of a connection whose other end is it: what is
/// written here goes there sealed, and what comes back is read here opened. Blocking until the server showed who it is.
pub fn over_tls(config: Arc<ClientConfig>, there: TcpStream, name: &str) -> io::Result<TcpStream> {
    over_tls_within(config, there, name, SHOWS_WITHIN)
}

fn over_tls_within(
    config: Arc<ClientConfig>,
    there: TcpStream,
    name: &str,
    within: Duration,
) -> io::Result<TcpStream> {
    let name = name
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let name = ServerName::try_from(name).map_err(io::Error::other)?;
    let mut tls = ClientConnection::new(config, name).map_err(io::Error::other)?;
    let mut to_there = there.try_clone()?;
    // On the end that is read and written here: on Windows, its copy waits by a limit of its own.
    to_there.set_read_timeout(Some(within))?;
    to_there.set_write_timeout(Some(within))?;
    while tls.is_handshaking() {
        tls.complete_io(&mut to_there)?;
    }
    for end in [&there, &to_there] {
        end.set_read_timeout(None)?;
        end.set_write_timeout(None)?;
    }
    let (given, own) = pair()?;
    let (from_own, to_own) = (own.try_clone()?, own);
    let tls = Arc::new(Mutex::new(tls));
    let sealing = tls.clone();
    let writes = Arc::new(Mutex::new(to_there));
    let answers = writes.clone();
    let named = || thread::Builder::new().name("althar-proxy-tls".into());
    named().spawn(move || seal(from_own, &sealing, &writes))?;
    named().spawn(move || open(there, &tls, &answers, to_own))?;
    Ok(given)
}

/// Both ends of a connection within this computer.
fn pair() -> io::Result<(TcpStream, TcpStream)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let one = TcpStream::connect(listener.local_addr()?)?;
    loop {
        let (other, from) = listener.accept()?;
        // Another program may have knocked first.
        if from == one.local_addr()? {
            one.set_nodelay(true)?;
            other.set_nodelay(true)?;
            return Ok((one, other));
        }
    }
}

/// Sends what the connection has to say, in the order it was said: held from the taking to the end of the writing.
fn send(tls: &Mutex<ClientConnection>, there: &Mutex<TcpStream>) -> io::Result<()> {
    let mut there = there.lock().unwrap_or_else(PoisonError::into_inner);
    let mut said = Vec::new();
    {
        let mut tls = tls.lock().unwrap_or_else(PoisonError::into_inner);
        while tls.wants_write() {
            tls.write_tls(&mut said)?;
        }
    }
    there.write_all(&said)
}

/// Seals what is written here until it ends, which the server is told.
fn seal(mut from: TcpStream, tls: &Mutex<ClientConnection>, there: &Mutex<TcpStream>) {
    let mut piece = [0; PIECE];
    loop {
        let read = from.read(&mut piece).unwrap_or(0);
        {
            let mut tls = tls.lock().unwrap_or_else(PoisonError::into_inner);
            if read == 0 {
                tls.send_close_notify();
            } else if tls.writer().write_all(&piece[..read]).is_err() {
                break;
            }
        }
        if send(tls, there).is_err() || read == 0 {
            break;
        }
    }
}

/// Opens what comes back until it ends, as the server says or its connection does.
fn open(
    mut there: TcpStream,
    tls: &Mutex<ClientConnection>,
    answers: &Mutex<TcpStream>,
    mut to: TcpStream,
) {
    let mut sealed = [0; PIECE];
    'reading: loop {
        let read = there.read(&mut sealed).unwrap_or(0);
        if read == 0 {
            break;
        }
        let mut left = &sealed[..read];
        while !left.is_empty() {
            let mut opened = Vec::new();
            let ended = {
                let mut tls = tls.lock().unwrap_or_else(PoisonError::into_inner);
                let taken = tls.read_tls(&mut left);
                let Ok(state) = taken
                    .map_err(drop)
                    .and_then(|_| tls.process_new_packets().map_err(drop))
                else {
                    break 'reading;
                };
                let _ = tls
                    .reader()
                    .take(state.plaintext_bytes_to_read() as u64)
                    .read_to_end(&mut opened);
                state.peer_has_closed()
            };
            // What TLS itself answers, as a change of keys.
            if to.write_all(&opened).is_err() || send(tls, answers).is_err() || ended {
                break 'reading;
            }
        }
    }
    let _ = to.shutdown(Shutdown::Both);
    let _ = there.shutdown(Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

    /// A workspace's own certificate, for tests, and its key's pin (the contract's `tests/https_workspace.rs`).
    const CERTIFICATE: &[u8] = include_bytes!("../../contract/tests/fixtures/workspace.crt.der");
    const KEY: &[u8] = include_bytes!("../../contract/tests/fixtures/workspace.key.der");
    const PIN: &str = "5723aedfb5dfc380423a62202a3a87f7dd5347aa1d0b69b6e49e2403083de23d";

    /// A server that says each line back, and then the word "bye", until the other end is done.
    fn server() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = rustls::ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![CertificateDer::from(CERTIFICATE.to_vec())],
                    PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(KEY.to_vec())),
                )
                .unwrap();
            let config = Arc::new(config);
            for tcp in listener.incoming() {
                let tls = rustls::ServerConnection::new(config.clone()).unwrap();
                let mut tls = rustls::StreamOwned::new(tls, tcp.unwrap());
                let mut piece = vec![0; 4096];
                while let Ok(read @ 1..) = tls.read(&mut piece) {
                    tls.write_all(&piece[..read]).unwrap();
                }
                let _ = tls.write_all(b"bye");
                tls.conn.send_close_notify();
                let _ = tls.flush();
            }
        });
        port
    }

    #[test]
    fn a_server_that_never_shows_who_it_is_is_given_up() {
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = TcpStream::connect(silent.local_addr().unwrap()).unwrap();
        let config = althar_contract::transport::tls::pinned_config(PIN);
        let within = Duration::from_millis(200);
        let (tell, told) = std::sync::mpsc::channel();
        thread::spawn(move || {
            tell.send(over_tls_within(config, to, "workspace.test", within).is_err())
        });
        assert_eq!(told.recv_timeout(Duration::from_secs(10)), Ok(true));
    }

    #[test]
    fn what_goes_through_comes_back_whole_and_the_end_of_each_side_is_heard() {
        let to = TcpStream::connect(("127.0.0.1", server())).unwrap();
        let config = althar_contract::transport::tls::pinned_config(PIN);
        let mut plain = over_tls(config, to, "workspace.test").unwrap();
        // More than one piece, both ways at once.
        let sent: Vec<u8> = (0..300_000u32).map(|n| n as u8).collect();
        let (mut writes, given) = (plain.try_clone().unwrap(), sent.clone());
        let writing = thread::spawn(move || {
            writes.write_all(&given).unwrap();
            writes.shutdown(Shutdown::Write).unwrap();
        });
        let mut back = Vec::new();
        plain.read_to_end(&mut back).unwrap();
        writing.join().unwrap();
        assert_eq!(back.len(), sent.len() + 3);
        assert!(back.starts_with(&sent) && back.ends_with(b"bye"));
    }

    #[test]
    fn a_server_that_isnt_who_it_should_be_is_given_nothing() {
        let to = TcpStream::connect(("127.0.0.1", server())).unwrap();
        let config = althar_contract::transport::tls::pinned_config(&"0".repeat(64));
        assert!(over_tls(config, to, "workspace.test").is_err());
    }
}
