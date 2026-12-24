//! The way on from this computer for a connection of the app's own making: directly, or through the proxies the person's
//! system says for where it goes, tried in turn as Chromium tried them, spoken to in the clear, over TLS or as SOCKS. What
//! a canvas's pages (`althar_web`'s gate) and the runtime (`althar_shell`'s relay) go out by. Blocking.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use base64::Engine as _;
use url::Url;

/// How long a connection may take to be made, and a proxy to answer.
pub const CONNECTS: Duration = Duration::from_secs(20);
/// How long an address is tried alone before the name's next is tried beside it, as browsers do: one that leads nowhere,
/// as IPv6 does on many a network, holds nothing up.
const BESIDE: Duration = Duration::from_millis(250);

/// The proxies a request to an address goes through, tried in turn, as the person's system says them: `http://`, `https://`,
/// `socks5://`, or `direct://` for none; an empty list is direct.
pub type Upstream = Arc<dyn Fn(&str) -> Vec<String> + Send + Sync>;

/// Speaks TLS on a connection to a proxy of this name (`https://`), as the app's own HTTPS does, trusting what the system
/// trusts: gives the connection what goes through it is said on in the clear.
pub type Secures = Arc<dyn Fn(TcpStream, &str) -> io::Result<TcpStream> + Send + Sync>;

/// The way on from the gate.
#[derive(Clone)]
pub struct Onward {
    pub upstream: Upstream,
    /// None, and a proxy spoken to over TLS is passed over.
    pub secures: Option<Secures>,
}

/// Why there is no way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Where it leads is not for who asks.
    NotAllowed,
    Unreachable,
}

/// Connects to `host`, a name or an address without its brackets, by the first way there that works. `allows` says of
/// each address gone to directly whether it may be; `here`, that the host is this computer, which no proxy leads to.
pub fn to(
    host: &str,
    port: u16,
    here: bool,
    onward: &Onward,
    allows: &dyn Fn(SocketAddr) -> bool,
) -> Result<TcpStream, Refused> {
    let shown = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    let scheme = if port == 80 { "http" } else { "https" };
    let ways = if here {
        Vec::new()
    } else {
        (onward.upstream)(&format!("{scheme}://{shown}:{port}/"))
    };
    if ways.is_empty() {
        return directly(host, port, allows);
    }
    let mut refused = Refused::Unreachable;
    for way in &ways {
        let Ok(proxy) = Url::parse(way) else { continue };
        let there = match proxy.scheme() {
            "direct" => directly(host, port, allows),
            "http" => (to_proxy(&proxy, 80))
                .and_then(|there| tunnelled(there, &proxy, &shown, port))
                .map_err(|_| Refused::Unreachable),
            "https" => (secured(&proxy, onward.secures.as_ref()))
                .and_then(|there| tunnelled(there, &proxy, &shown, port))
                .map_err(|_| Refused::Unreachable),
            "socks5" => socksed(&proxy, host, port).map_err(|_| Refused::Unreachable),
            _ => continue,
        };
        match there {
            Ok(there) => return Ok(there),
            Err(why) => refused = why,
        }
    }
    // Many a proxy tunnels to no plain HTTP: gone to directly.
    if port == 80 && refused != Refused::NotAllowed {
        return directly(host, port, allows);
    }
    Err(refused)
}

fn directly(
    host: &str,
    port: u16,
    allows: &dyn Fn(SocketAddr) -> bool,
) -> Result<TcpStream, Refused> {
    // A browser's own names for this computer, which the system may not know.
    let named = if host.to_ascii_lowercase().ends_with(".localhost") {
        "localhost"
    } else {
        host
    };
    let found = (named, port).to_socket_addrs();
    let found: Vec<SocketAddr> = found.map_err(|_| Refused::Unreachable)?.collect();
    let may: Vec<SocketAddr> = (found.iter().copied()).filter(|at| allows(*at)).collect();
    if may.is_empty() && !found.is_empty() {
        return Err(Refused::NotAllowed);
    }
    connect(may).map_err(|_| Refused::Unreachable)
}

/// The first of a name's addresses that answers, each tried a moment after the one before, or as that fails.
fn connect(addresses: Vec<SocketAddr>) -> io::Result<TcpStream> {
    let none = || io::Error::other("it can't be reached");
    if let [only] = addresses[..] {
        return TcpStream::connect_timeout(&only, CONNECTS);
    }
    let (says, answers) = mpsc::channel();
    let mut left = in_turn(addresses).into_iter();
    let mut trying = 0;
    loop {
        if let Some(address) = left.next() {
            let says = says.clone();
            thread::Builder::new()
                .name("althar-connect".into())
                .spawn(move || {
                    // Come after another did, nobody takes it, and it closes.
                    let _ = says.send(TcpStream::connect_timeout(&address, CONNECTS));
                })?;
            trying += 1;
        }
        if trying == 0 {
            return Err(none());
        }
        let wait = if left.len() > 0 { BESIDE } else { CONNECTS };
        match answers.recv_timeout(wait) {
            Ok(Ok(there)) => return Ok(there),
            Ok(Err(_)) => trying -= 1,
            Err(_) if left.len() > 0 => {}
            Err(_) => return Err(none()),
        }
    }
}

/// A name's addresses with its two families taken in turn, beginning with the one the system puts first.
fn in_turn(addresses: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let first = addresses.first().is_some_and(SocketAddr::is_ipv6);
    let (one, other): (Vec<_>, Vec<_>) =
        (addresses.into_iter()).partition(|at| at.is_ipv6() == first);
    let (mut one, mut other) = (one.into_iter(), other.into_iter());
    let mut turns = Vec::new();
    loop {
        let pair = (one.next(), other.next());
        if pair == (None, None) {
            return turns;
        }
        turns.extend(pair.0);
        turns.extend(pair.1);
    }
}

/// A connection to a proxy.
fn to_proxy(proxy: &Url, port: u16) -> io::Result<TcpStream> {
    let there = connect(proxy.socket_addrs(|| Some(port))?)?;
    there.set_read_timeout(Some(CONNECTS))?;
    Ok(there)
}

/// A connection to a proxy spoken to over TLS.
fn secured(proxy: &Url, secures: Option<&Secures>) -> io::Result<TcpStream> {
    let refused = || io::Error::other("no TLS to a proxy here");
    let (secures, name) = (
        secures.ok_or_else(refused)?,
        proxy.host_str().ok_or_else(refused)?,
    );
    let there = secures(to_proxy(proxy, 443)?, name)?;
    there.set_read_timeout(Some(CONNECTS))?;
    Ok(there)
}

/// A way to `host` through the person's own SOCKS proxy, which looks its name up.
fn socksed(proxy: &Url, host: &str, port: u16) -> io::Result<TcpStream> {
    let failed = || io::Error::other("the proxy refused it");
    let mut there = to_proxy(proxy, 1080)?;
    there.write_all(&[5, 1, 0])?;
    if read(&mut there)? != [5, 0] {
        return Err(failed());
    }
    let mut asks = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => {
            asks.push(1);
            asks.extend(address.octets());
        }
        Ok(IpAddr::V6(address)) => {
            asks.push(4);
            asks.extend(address.octets());
        }
        Err(_) => {
            asks.push(3);
            asks.push(u8::try_from(host.len()).map_err(|_| failed())?);
            asks.extend(host.as_bytes());
        }
    }
    asks.extend(port.to_be_bytes());
    there.write_all(&asks)?;
    let [_, answer, _, kind] = read(&mut there)?;
    if answer != 0 {
        return Err(failed());
    }
    // Where it is joined from, which nothing here needs.
    let long = match kind {
        1 => 4,
        4 => 16,
        3 => usize::from(read::<1>(&mut there)?[0]),
        _ => return Err(failed()),
    };
    there.read_exact(&mut vec![0; long + 2])?;
    there.set_read_timeout(None)?;
    Ok(there)
}

/// A way to `host` through the person's own proxy.
fn tunnelled(mut there: TcpStream, proxy: &Url, host: &str, port: u16) -> io::Result<TcpStream> {
    let failed = |why: &str| io::Error::other(why.to_owned());
    let signed = if proxy.username().is_empty() {
        String::new()
    } else {
        let plain = |word: &str| {
            percent_encoding::percent_decode_str(word)
                .decode_utf8_lossy()
                .into_owned()
        };
        let who = format!(
            "{}:{}",
            plain(proxy.username()),
            plain(proxy.password().unwrap_or_default())
        );
        let who = base64::engine::general_purpose::STANDARD.encode(who);
        format!("Proxy-Authorization: Basic {who}\r\n")
    };
    write!(
        there,
        "CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n{signed}\r\n"
    )?;
    // A byte at a time: what comes after its answer is the other end's.
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 16 * 1024 {
            return Err(failed("the proxy's answer doesn't end"));
        }
        head.extend(read::<1>(&mut there)?);
    }
    let head = String::from_utf8_lossy(&head);
    let status = head.split(' ').nth(1).unwrap_or_default();
    if !status.starts_with('2') {
        return Err(failed("the proxy refused it"));
    }
    there.set_read_timeout(None)?;
    Ok(there)
}

fn read<const N: usize>(from: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Passes on what either end says until both are done.
pub fn join(one: TcpStream, other: TcpStream) {
    let _ = one.set_read_timeout(None);
    let _ = (one.set_nodelay(true), other.set_nodelay(true));
    let (Ok(from_one), Ok(to_other)) = (one.try_clone(), other.try_clone()) else {
        return;
    };
    let sending = thread::Builder::new()
        .name("althar-way".into())
        .spawn(move || passed_on(from_one, to_other));
    passed_on(other, one);
    if let Ok(sending) = sending {
        let _ = sending.join();
    }
}

/// Passes on what one end says until it is done, which the other is told; one that broke breaks both.
fn passed_on(mut from: TcpStream, mut to: TcpStream) {
    let how = if io::copy(&mut from, &mut to).is_ok() {
        Shutdown::Write
    } else {
        let _ = from.shutdown(Shutdown::Both);
        Shutdown::Both
    };
    let _ = to.shutdown(how);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_names_two_families_are_tried_in_turn_the_systems_first_choice_first() {
        let at = |said: &str| said.parse::<SocketAddr>().unwrap();
        let (six, seven) = (at("[2001:db8::1]:443"), at("[2001:db8::2]:443"));
        let (four, five) = (at("192.0.2.1:443"), at("192.0.2.2:443"));
        assert_eq!(
            in_turn(vec![six, seven, four, five]),
            [six, four, seven, five]
        );
        assert_eq!(in_turn(vec![four, five, six]), [four, six, five]);
    }

    #[test]
    fn an_address_that_refuses_leaves_the_next_to_be_reached() {
        let open = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let shut = {
            let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            gone.local_addr().unwrap()
        };
        let there = connect(vec![shut, open.local_addr().unwrap()]).unwrap();
        assert_eq!(there.peer_addr().unwrap(), open.local_addr().unwrap());
        assert!(connect(vec![shut, shut]).is_err());
        assert!(connect(Vec::new()).is_err());
    }
}
