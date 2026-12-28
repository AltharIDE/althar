//! The nameservers this computer names (`/etc/resolv.conf`), asked for a host's addresses: one question of the DNS
//! (RFC 1035) over UDP, which is all a sign-in needs of it. What a reply says is only ever where to connect to: who
//! answers there still proves it is the host.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UdpSocket;

use super::names::{Resolve, both_families};

/// How long a nameserver is given, each try.
const ANSWERS_WITHIN: Duration = Duration::from_millis(2_500);

/// How many times each is tried.
const TRIES: usize = 2;

/// An address of IPv4's.
const A: u16 = 1;
/// An address of IPv6's.
const AAAA: u16 = 28;

/// Asks the nameservers this computer names, both families.
pub(super) fn ask_nameservers() -> Resolve {
    Arc::new(|host| {
        Box::pin(async move {
            let named = tokio::fs::read_to_string("/etc/resolv.conf").await;
            let servers = servers_in(&named.unwrap_or_default());
            both_families(asked(&servers, &host, A), asked(&servers, &host, AAAA)).await
        })
    })
}

/// The nameservers a `resolv.conf` names. One reached by a link's own scope isn't an address here, and is passed over.
fn servers_in(text: &str) -> Vec<SocketAddr> {
    let named = text.lines().filter_map(|line| {
        let mut words = line.split_ascii_whitespace();
        (words.next() == Some("nameserver")).then(|| words.next())?
    });
    let servers = named.filter_map(|name| name.parse::<IpAddr>().ok());
    servers.map(|server| SocketAddr::new(server, 53)).collect()
}

/// Asks each in turn: the first reply is the answer.
async fn asked(servers: &[SocketAddr], host: &str, kind: u16) -> Vec<IpAddr> {
    for _ in 0..TRIES {
        for server in servers {
            let one = asks(*server, host, kind);
            if let Ok(Some(found)) = tokio::time::timeout(ANSWERS_WITHIN, one).await {
                return found;
            }
        }
    }
    Vec::new()
}

async fn asks(server: SocketAddr, host: &str, kind: u16) -> Option<Vec<IpAddr>> {
    let mut id = [0; 2];
    getrandom::fill(&mut id).ok()?;
    let question = question(id, host, kind)?;
    let own: IpAddr = if server.is_ipv4() {
        Ipv4Addr::UNSPECIFIED.into()
    } else {
        Ipv6Addr::UNSPECIFIED.into()
    };
    let socket = UdpSocket::bind((own, 0)).await.ok()?;
    socket.connect(server).await.ok()?;
    socket.send(&question).await.ok()?;
    let mut reply = [0; 1500];
    loop {
        let count = socket.recv(&mut reply).await.ok()?;
        // One that answers another question is no reply to this.
        if let Some(found) = answers(reply.get(..count)?, &question, kind) {
            return Some(found);
        }
    }
}

/// A question, its host's name written label by label: none for a name the DNS can't have.
fn question(id: [u8; 2], host: &str, kind: u16) -> Option<Vec<u8>> {
    let mut out = id.to_vec();
    // Asked to look further, one question.
    out.extend([1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.len() > 253 || !host.is_ascii() {
        return None;
    }
    for label in host.split('.') {
        let length = u8::try_from(label.len()).ok();
        out.push(length.filter(|length| (1..64).contains(length))?);
        out.extend(label.as_bytes());
    }
    out.push(0);
    out.extend(kind.to_be_bytes());
    out.extend([0, 1]);
    Some(out)
}

fn number(bytes: &[u8], at: usize) -> Option<u16> {
    let two = bytes.get(at..at + 2)?;
    Some(u16::from_be_bytes(two.try_into().ok()?))
}

/// Where a name ends: at its end, or at what points to the rest of it.
fn after_name(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        match *bytes.get(at)? {
            0 => return Some(at + 1),
            pointer if pointer >= 0xC0 => return Some(at + 2),
            length => at += usize::from(length) + 1,
        }
    }
}

/// The addresses in a reply to a question, which are none where it says there are: nothing for what is no reply to it.
fn answers(reply: &[u8], question: &[u8], kind: u16) -> Option<Vec<IpAddr>> {
    let asked = question.get(12..)?;
    let same = reply.get(..2)? == question.get(..2)?
        && reply.get(2)? & 0x80 != 0
        && reply.get(12..12 + asked.len())?.eq_ignore_ascii_case(asked);
    if !same {
        return None;
    }
    let mut at = question.len();
    let mut found = Vec::new();
    for _ in 0..number(reply, 6)? {
        // What a reply cut short had room for is enough.
        let Some(next) = record(reply, at, kind, &mut found) else {
            break;
        };
        at = next;
    }
    Some(found)
}

/// Reads one record, keeping its address where it has one of this kind, and says where the next starts.
fn record(reply: &[u8], at: usize, kind: u16, found: &mut Vec<IpAddr>) -> Option<usize> {
    let at = after_name(reply, at)?;
    let length = usize::from(number(reply, at + 8)?);
    let data = reply.get(at + 10..at + 10 + length)?;
    if number(reply, at)? == kind && number(reply, at + 2)? == 1 {
        let four = <[u8; 4]>::try_from(data).map(IpAddr::from);
        found.extend(four.or_else(|_| <[u8; 16]>::try_from(data).map(IpAddr::from)));
    }
    Some(at + 10 + length)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reply to a question: another name for the host, then its addresses.
    fn reply(question: &[u8], records: &[(u16, &[u8])]) -> Vec<u8> {
        let mut out = question.to_vec();
        out[2] = 0x81;
        out[7] = u8::try_from(records.len()).expect("a few");
        for (kind, data) in records {
            out.extend([0xC0, 12]);
            out.extend(kind.to_be_bytes());
            out.extend([0, 1, 0, 0, 0, 60, 0]);
            out.push(u8::try_from(data.len()).expect("short"));
            out.extend(*data);
        }
        out
    }

    #[test]
    fn a_question_is_written_and_its_reply_read_as_the_dns_has_them() {
        let asked = question([7, 9], "a.example", A).expect("a question");
        let written = b"\x07\x09\x01\0\0\x01\0\0\0\0\0\0\x01a\x07example\0\0\x01\0\x01";
        assert_eq!(asked, written);
        let own: [(u16, &[u8]); 3] = [
            (5, b"\x01b\xC0\x0E"),
            (A, &[192, 0, 2, 1]),
            (A, &[192, 0, 2, 2]),
        ];
        let said = reply(&asked, &own);
        let addresses = [[192, 0, 2, 1], [192, 0, 2, 2]].map(IpAddr::from);
        assert_eq!(answers(&said, &asked, A), Some(addresses.to_vec()));
        assert_eq!(answers(&reply(&asked, &[]), &asked, A), Some(vec![]));
        // Cut anywhere, it is read as far as it goes, and never past it.
        for end in 0..said.len() {
            if let Some(found) = answers(&said[..end], &asked, A) {
                assert!(found.len() < 2 && end >= asked.len());
            }
        }
    }

    #[test]
    fn a_reply_to_another_question_is_none_to_this() {
        let asked = question([7, 9], "a.example", A).expect("a question");
        for other in [
            question([7, 8], "a.example", A),
            question([7, 9], "b.example", A),
            question([7, 9], "a.example", AAAA),
        ] {
            let said = reply(&other.expect("a question"), &[(A, &[192, 0, 2, 1])]);
            assert_eq!(answers(&said, &asked, A), None);
        }
        // The question itself, sent back.
        assert_eq!(answers(&asked, &asked, A), None);
        for no_name in ["", "a..b", ".", &"a".repeat(64), "é.example"] {
            assert_eq!(question([0, 0], no_name, A), None, "{no_name}");
        }
    }

    #[test]
    fn the_nameservers_are_those_named() {
        let text = "# one\nsearch example\nnameserver 192.0.2.53\nnameserver\tfe80::1%en0\n nameserver ::1 # own\n";
        let named = ["192.0.2.53:53", "[::1]:53"].map(|one| one.parse().expect("an address"));
        assert_eq!(servers_in(text), named);
    }

    #[tokio::test]
    async fn a_nameserver_is_asked_and_one_that_doesnt_answer_is_passed_over() {
        let server = UdpSocket::bind("127.0.0.1:0").await.expect("a socket");
        let silent = UdpSocket::bind("127.0.0.1:0").await.expect("a socket");
        let servers = [&silent, &server].map(|one| one.local_addr().expect("an address"));
        let answering = async {
            let mut asked = [0; 512];
            let (count, from) = server.recv_from(&mut asked).await.expect("a question");
            let said = reply(&asked[..count], &[(AAAA, &[1; 16])]);
            // Another's first.
            server.send_to(b"??", from).await.expect("sent");
            server.send_to(&said, from).await.expect("sent");
        };
        let (found, ()) = tokio::join!(asked(&servers, "a.example", AAAA), answering);
        assert_eq!(found, [IpAddr::from([1; 16])]);
    }
}
