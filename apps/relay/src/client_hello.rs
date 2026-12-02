//! The TLS ClientHello a connection starts with (PROTOCOL.md §2): read record by record, reassembled into one
//! handshake message of at most 16 KiB, and parsed strictly by RFC 8446 §4.1.2 for the two things the node routes
//! by, the server name and the ALPN list. Nothing past the ClientHello is read here.
//!
//! The reader works on bytes, not on a socket, so every input can be tried without a network; [`read`] feeds it
//! from a connection, asking for no more than the next record needs, so what it returns is exactly what the client
//! sent and the rest stays in the socket.

use std::io;

use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt};

/// The largest ClientHello read, header included.
pub const MAX_MESSAGE: usize = 16 * 1024;
/// The most records a ClientHello may be split across.
pub const MAX_RECORDS: usize = 64;
/// The largest plaintext record (RFC 8446 §5.1).
const MAX_RECORD: usize = 1 << 14;
const HANDSHAKE: u8 = 22;
const CLIENT_HELLO: u8 = 1;
const SERVER_NAME: u16 = 0;
const ALPN: u16 = 16;
const PRE_SHARED_KEY: u16 = 41;

/// What the node routes a connection by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientHello {
    /// The one `host_name` in the server name extension, as sent.
    pub server_name: Vec<u8>,
    /// The ALPN protocols offered, in the client's order; `None` when the client offered none.
    pub alpn: Option<Vec<Vec<u8>>>,
}

/// Why a connection's first bytes aren't a ClientHello the node will route.
#[derive(Debug, Error)]
pub enum HelloError {
    /// The first byte isn't a TLS handshake record's.
    #[error("not TLS")]
    NotTls,
    /// Records or message not as RFC 8446 has them.
    #[error("malformed ClientHello: {0}")]
    Malformed(&'static str),
    /// Over [`MAX_MESSAGE`] or [`MAX_RECORDS`].
    #[error("ClientHello too large")]
    TooLarge,
    /// The connection ended first.
    #[error("closed before a whole ClientHello")]
    Closed,
    /// Reading failed.
    #[error("reading the ClientHello failed: {0}")]
    Io(#[from] io::Error),
}

/// Reassembles a ClientHello from the bytes of the records that carry it.
#[derive(Debug, Default)]
pub struct HelloReader {
    raw: Vec<u8>,
    parsed: usize,
    message: Vec<u8>,
    records: usize,
}

impl HelloReader {
    /// A reader that has seen nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many more bytes the next record needs before anything more can be decided.
    pub fn wants(&self) -> usize {
        let pending = &self.raw[self.parsed..];
        if pending.len() < 5 {
            return 5 - pending.len();
        }
        let length = usize::from(u16::from_be_bytes([pending[3], pending[4]]));
        (5 + length).saturating_sub(pending.len()).max(1)
    }

    /// Takes the next bytes the client sent. Returns the ClientHello once the records so far complete it.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Option<ClientHello>, HelloError> {
        self.raw.extend_from_slice(bytes);
        loop {
            let pending = &self.raw[self.parsed..];
            if pending.first().is_some_and(|kind| *kind != HANDSHAKE) {
                return Err(if self.records == 0 {
                    HelloError::NotTls
                } else {
                    HelloError::Malformed("record type")
                });
            }
            if pending.len() < 5 {
                return Ok(None);
            }
            let version = u16::from_be_bytes([pending[1], pending[2]]);
            let length = usize::from(u16::from_be_bytes([pending[3], pending[4]]));
            if !(0x0301..=0x0303).contains(&version) {
                return Err(HelloError::Malformed("record version"));
            }
            // A zero-length handshake fragment is forbidden (RFC 8446 §5.1).
            if length == 0 || length > MAX_RECORD {
                return Err(HelloError::Malformed("record length"));
            }
            if self.records == MAX_RECORDS {
                return Err(HelloError::TooLarge);
            }
            if pending.len() < 5 + length {
                return Ok(None);
            }
            self.message.extend_from_slice(&pending[5..5 + length]);
            self.parsed += 5 + length;
            self.records += 1;
            if self.message.len() < 4 {
                continue;
            }
            if self.message[0] != CLIENT_HELLO {
                return Err(HelloError::Malformed("not a ClientHello"));
            }
            let declared = usize::from(self.message[1]) << 16
                | usize::from(self.message[2]) << 8
                | usize::from(self.message[3]);
            if 4 + declared > MAX_MESSAGE {
                return Err(HelloError::TooLarge);
            }
            match self.message.len().cmp(&(4 + declared)) {
                std::cmp::Ordering::Less => continue,
                // Another handshake message in the same flight: a client says nothing more until the server answers.
                std::cmp::Ordering::Greater => {
                    return Err(HelloError::Malformed("data after the ClientHello"));
                }
                std::cmp::Ordering::Equal => return parse(&self.message[4..]).map(Some),
            }
        }
    }

    /// Every byte taken so far, in order: what is replayed to the TLS terminator or forwarded to the home.
    pub fn into_raw(self) -> Vec<u8> {
        self.raw
    }
}

/// Reads a ClientHello from `io`, and every byte it took to: no more than the records that carry it. The caller
/// bounds the time it may take.
pub async fn read<R: AsyncRead + Unpin>(io: &mut R) -> Result<(ClientHello, Vec<u8>), HelloError> {
    let mut reader = HelloReader::new();
    let mut chunk = vec![0u8; 4096];
    loop {
        let want = reader.wants().min(chunk.len());
        let count = io.read(&mut chunk[..want]).await?;
        if count == 0 {
            return Err(HelloError::Closed);
        }
        if let Some(hello) = reader.push(&chunk[..count])? {
            return Ok((hello, reader.into_raw()));
        }
    }
}

/// A forward-only reader over a message, failing on any read past its end.
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, count: usize, field: &'static str) -> Result<&'a [u8], HelloError> {
        if self.0.len() < count {
            return Err(HelloError::Malformed(field));
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(taken)
    }

    fn u8(&mut self, field: &'static str) -> Result<u8, HelloError> {
        Ok(self.take(1, field)?[0])
    }

    fn u16(&mut self, field: &'static str) -> Result<u16, HelloError> {
        let bytes = self.take(2, field)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    /// A vector with a one-byte length.
    fn vec8(&mut self, field: &'static str) -> Result<&'a [u8], HelloError> {
        let length = usize::from(self.u8(field)?);
        self.take(length, field)
    }

    /// A vector with a two-byte length.
    fn vec16(&mut self, field: &'static str) -> Result<&'a [u8], HelloError> {
        let length = usize::from(self.u16(field)?);
        self.take(length, field)
    }

    fn done(&self) -> bool {
        self.0.is_empty()
    }
}

/// Parses a ClientHello's body: everything after its four-byte handshake header.
pub fn parse(body: &[u8]) -> Result<ClientHello, HelloError> {
    let malformed = HelloError::Malformed;
    let mut hello = Cursor(body);
    let version = hello.u16("legacy_version")?;
    if !(0x0301..=0x0303).contains(&version) {
        return Err(malformed("legacy_version"));
    }
    hello.take(32, "random")?;
    if hello.vec8("legacy_session_id")?.len() > 32 {
        return Err(malformed("legacy_session_id"));
    }
    let suites = hello.vec16("cipher_suites")?;
    if suites.is_empty() || suites.len() % 2 != 0 {
        return Err(malformed("cipher_suites"));
    }
    if hello.vec8("legacy_compression_methods")?.is_empty() {
        return Err(malformed("legacy_compression_methods"));
    }
    // TLS 1.2 allows a ClientHello without extensions, but not one with a server name.
    let mut extensions = Cursor(hello.vec16("extensions")?);
    if !hello.done() {
        return Err(malformed("data after the extensions"));
    }
    let mut seen = Vec::new();
    let mut server_name = None;
    let mut alpn = None;
    let mut last = None;
    while !extensions.done() {
        let kind = extensions.u16("extension")?;
        let data = extensions.vec16("extension")?;
        seen.push(kind);
        last = Some(kind);
        match kind {
            SERVER_NAME => server_name = Some(parse_server_name(data)?),
            ALPN => alpn = Some(parse_alpn(data)?),
            _ => {}
        }
    }
    seen.sort_unstable();
    if seen.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(malformed("duplicate extension"));
    }
    // pre_shared_key must come last (RFC 8446 §4.2.11).
    if seen.binary_search(&PRE_SHARED_KEY).is_ok() && last != Some(PRE_SHARED_KEY) {
        return Err(malformed("pre_shared_key not last"));
    }
    Ok(ClientHello {
        server_name: server_name.ok_or(malformed("no server name"))?,
        alpn,
    })
}

/// The server name extension (RFC 6066 §3), with exactly one entry: a `host_name`.
fn parse_server_name(data: &[u8]) -> Result<Vec<u8>, HelloError> {
    let mut extension = Cursor(data);
    let mut list = Cursor(extension.vec16("server_name")?);
    if !extension.done() {
        return Err(HelloError::Malformed("server_name"));
    }
    if list.u8("server_name")? != 0 {
        return Err(HelloError::Malformed("server_name type"));
    }
    let name = list.vec16("server_name")?;
    if name.is_empty() || !list.done() {
        return Err(HelloError::Malformed("server_name"));
    }
    Ok(name.to_vec())
}

/// The ALPN extension (RFC 7301 §3.1): a non-empty list of non-empty protocol names.
fn parse_alpn(data: &[u8]) -> Result<Vec<Vec<u8>>, HelloError> {
    let mut extension = Cursor(data);
    let mut list = Cursor(extension.vec16("alpn")?);
    if !extension.done() || list.done() {
        return Err(HelloError::Malformed("alpn"));
    }
    let mut protocols = Vec::new();
    while !list.done() {
        let protocol = list.vec8("alpn")?;
        if protocol.is_empty() {
            return Err(HelloError::Malformed("alpn"));
        }
        protocols.push(protocol.to_vec());
    }
    Ok(protocols)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rustls::{ClientConfig, ClientConnection, RootCertStore, pki_types::ServerName};
    use std::sync::Arc;

    /// Real ClientHellos: OpenSSL offering TLS 1.2 and 1.3, OpenSSL offering 1.2 alone, curl, Node, and rustls.
    pub(crate) fn captured() -> Vec<(&'static str, Vec<u8>)> {
        vec![
            (
                "openssl",
                include_bytes!("../testdata/client-hello/openssl.bin").to_vec(),
            ),
            (
                "openssl-tls12",
                include_bytes!("../testdata/client-hello/openssl-tls12.bin").to_vec(),
            ),
            (
                "curl",
                include_bytes!("../testdata/client-hello/curl.bin").to_vec(),
            ),
            (
                "node",
                include_bytes!("../testdata/client-hello/node.bin").to_vec(),
            ),
            (
                "rustls",
                rustls_hello(
                    "h-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net",
                    &[b"h2"],
                ),
            ),
        ]
    }

    pub(crate) fn rustls_hello(name: &str, alpn: &[&[u8]]) -> Vec<u8> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let Ok(builder) =
            ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions()
        else {
            panic!("rustls's defaults");
        };
        let mut config = builder
            .with_root_certificates(RootCertStore::empty())
            .with_no_client_auth();
        config.alpn_protocols = alpn.iter().map(|protocol| protocol.to_vec()).collect();
        let Ok(name) = ServerName::try_from(name.to_owned()) else {
            panic!("a DNS name");
        };
        let Ok(mut connection) = ClientConnection::new(Arc::new(config), name) else {
            panic!("a client connection");
        };
        let mut bytes = Vec::new();
        let _ = connection.write_tls(&mut bytes);
        bytes
    }

    fn read_all(bytes: &[u8]) -> Result<Option<ClientHello>, HelloError> {
        HelloReader::new().push(bytes)
    }

    /// The message the records carry, split again into records of `size` bytes.
    fn rerecord(bytes: &[u8], size: usize) -> Vec<u8> {
        let mut message = Vec::new();
        let mut rest = bytes;
        while rest.len() >= 5 {
            let length = usize::from(u16::from_be_bytes([rest[3], rest[4]]));
            message.extend_from_slice(&rest[5..5 + length]);
            rest = &rest[5 + length..];
        }
        let mut out = Vec::new();
        for piece in message.chunks(size) {
            out.extend_from_slice(&[HANDSHAKE, 3, 1]);
            out.extend_from_slice(&(piece.len() as u16).to_be_bytes());
            out.extend_from_slice(piece);
        }
        out
    }

    #[test]
    fn reads_the_name_and_protocols_from_real_client_hellos() {
        for (client, bytes) in captured() {
            let Ok(Some(hello)) = read_all(&bytes) else {
                panic!("{client}'s ClientHello reads");
            };
            let expected_name: &[u8] = if client == "openssl-tls12" {
                b"link.eu.althar-relay.net"
            } else {
                b"h-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net"
            };
            assert_eq!(hello.server_name, expected_name, "{client}");
            let expected_alpn: Option<Vec<Vec<u8>>> = match client {
                "openssl" | "node" => Some(vec![b"h2".to_vec(), b"http/1.1".to_vec()]),
                "openssl-tls12" => Some(vec![b"http/1.1".to_vec()]),
                "rustls" => Some(vec![b"h2".to_vec()]),
                _ => hello.alpn.clone(),
            };
            assert_eq!(hello.alpn, expected_alpn, "{client}");
        }
        let Ok(Some(hello)) = read_all(&rustls_hello("link.eu.althar-relay.net", &[])) else {
            panic!("a ClientHello without ALPN reads");
        };
        assert_eq!(hello.alpn, None);
    }

    #[test]
    fn reassembles_a_client_hello_split_across_records_and_reads() {
        for (client, bytes) in captured() {
            for size in [1, 2, 3, 4, 5, 100, 511] {
                let split = rerecord(&bytes, size);
                let records = split.len().div_ceil(size + 5);
                let result = read_all(&split);
                if records > MAX_RECORDS {
                    assert!(
                        matches!(result, Err(HelloError::TooLarge)),
                        "{client}/{size}"
                    );
                } else {
                    assert!(matches!(result, Ok(Some(_))), "{client}/{size}: {result:?}");
                }
            }
            // Fed a byte at a time, asking for what it wants, the reader takes exactly the records.
            let mut reader = HelloReader::new();
            let mut offset = 0;
            let mut done = None;
            while done.is_none() {
                let want = reader.wants();
                assert!(want >= 1 && offset + want <= bytes.len(), "{client}");
                let take = want.min(3);
                done = reader.push(&bytes[offset..offset + take]).ok().flatten();
                offset += take;
            }
            assert_eq!(offset, bytes.len());
            assert_eq!(reader.into_raw(), bytes);
        }
    }

    #[tokio::test]
    async fn reads_from_a_connection_and_leaves_what_follows() {
        let Some((_, mut bytes)) = captured().into_iter().next() else {
            panic!("captured ClientHellos");
        };
        let hello_length = bytes.len();
        bytes.extend_from_slice(b"\x17\x03\x03\x00\x05early");
        let mut io: &[u8] = &bytes;
        let Ok((hello, raw)) = read(&mut io).await else {
            panic!("reads");
        };
        assert_eq!(raw.len(), hello_length);
        assert_eq!(io, b"\x17\x03\x03\x00\x05early");
        assert!(!hello.server_name.is_empty());
        let mut short: &[u8] = &bytes[..hello_length - 1];
        assert!(matches!(read(&mut short).await, Err(HelloError::Closed)));
    }

    #[test]
    fn refuses_what_is_not_a_client_hello() {
        let Some((_, good)) = captured().into_iter().next() else {
            panic!("captured ClientHellos");
        };
        let with = |at: usize, value: u8| {
            let mut bytes = good.clone();
            bytes[at] = value;
            bytes
        };
        assert!(matches!(
            read_all(b"GET / HTTP/1.1\r\n"),
            Err(HelloError::NotTls)
        ));
        assert!(matches!(
            read_all(b"PROXY TCP4 1.2.3.4"),
            Err(HelloError::NotTls)
        ));
        assert!(matches!(
            read_all(&[0x80, 0x2e, 0x01]),
            Err(HelloError::NotTls)
        ));
        assert!(matches!(
            read_all(&with(1, 2)),
            Err(HelloError::Malformed("record version"))
        ));
        assert!(matches!(
            read_all(&with(2, 4)),
            Err(HelloError::Malformed("record version"))
        ));
        assert!(matches!(
            read_all(&with(5, 2)),
            Err(HelloError::Malformed("not a ClientHello"))
        ));
        assert!(matches!(
            read_all(&[22, 3, 1, 0, 0]),
            Err(HelloError::Malformed("record length"))
        ));
        assert!(matches!(
            read_all(&[22, 3, 1, 0x40, 1]),
            Err(HelloError::Malformed("record length"))
        ));
        // A record of another type in the middle of the ClientHello.
        let mut interleaved = rerecord(&good, 100);
        interleaved.splice(105..105, [21, 3, 3, 0, 2, 1, 0]);
        assert!(matches!(
            read_all(&interleaved),
            Err(HelloError::Malformed("record type"))
        ));
        // A second handshake message after the ClientHello, in its last record.
        let mut extra = good.clone();
        let length = u16::from_be_bytes([extra[3], extra[4]]) + 4;
        extra[3..5].copy_from_slice(&length.to_be_bytes());
        extra.extend_from_slice(&[20, 0, 0, 0]);
        assert!(matches!(
            read_all(&extra),
            Err(HelloError::Malformed("data after the ClientHello"))
        ));
        // A handshake header that declares more than 16 KiB.
        assert!(matches!(
            read_all(&[22, 3, 1, 0, 4, 1, 0, 0x40, 0x01]),
            Err(HelloError::TooLarge)
        ));
        assert!(matches!(
            read_all(&[22, 3, 1, 0, 4, 1, 0, 0x3f, 0xfc]),
            Ok(None)
        ));
    }

    /// A ClientHello body built from its parts, for the cases real clients never send.
    fn body(extensions: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut body = vec![3, 3];
        body.extend_from_slice(&[0; 32]);
        body.extend_from_slice(&[0, 0, 2, 0x13, 0x01, 1, 0]);
        let mut block = Vec::new();
        for (kind, data) in extensions {
            block.extend_from_slice(&kind.to_be_bytes());
            block.extend_from_slice(&(data.len() as u16).to_be_bytes());
            block.extend_from_slice(data);
        }
        body.extend_from_slice(&(block.len() as u16).to_be_bytes());
        body.extend_from_slice(&block);
        body
    }

    fn sni(entries: &[(u8, &[u8])]) -> Vec<u8> {
        let mut list = Vec::new();
        for (kind, name) in entries {
            list.push(*kind);
            list.extend_from_slice(&(name.len() as u16).to_be_bytes());
            list.extend_from_slice(name);
        }
        let mut data = (list.len() as u16).to_be_bytes().to_vec();
        data.extend_from_slice(&list);
        data
    }

    fn alpn(names: &[&[u8]]) -> Vec<u8> {
        let mut list = Vec::new();
        for name in names {
            list.push(name.len() as u8);
            list.extend_from_slice(name);
        }
        let mut data = (list.len() as u16).to_be_bytes().to_vec();
        data.extend_from_slice(&list);
        data
    }

    #[test]
    fn parses_extensions_strictly() {
        let name: &[u8] = b"link.eu.althar-relay.net";
        let ok = parse(&body(&[
            (SERVER_NAME, sni(&[(0, name)])),
            (ALPN, alpn(&[b"althar-link/1"])),
        ]));
        assert_eq!(
            ok.ok(),
            Some(ClientHello {
                server_name: name.to_vec(),
                alpn: Some(vec![b"althar-link/1".to_vec()])
            })
        );
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("no extensions", {
                let mut bytes = body(&[]);
                bytes.truncate(bytes.len() - 2);
                bytes
            }),
            ("no server name", body(&[(ALPN, alpn(&[b"h2"]))])),
            (
                "two names",
                body(&[(SERVER_NAME, sni(&[(0, name), (0, name)]))]),
            ),
            (
                "another name type",
                body(&[(SERVER_NAME, sni(&[(1, name)]))]),
            ),
            ("empty name", body(&[(SERVER_NAME, sni(&[(0, b"")]))])),
            ("empty list", body(&[(SERVER_NAME, vec![0, 0])])),
            (
                "duplicate",
                body(&[
                    (SERVER_NAME, sni(&[(0, name)])),
                    (SERVER_NAME, sni(&[(0, name)])),
                ]),
            ),
            (
                "empty alpn list",
                body(&[(SERVER_NAME, sni(&[(0, name)])), (ALPN, vec![0, 0])]),
            ),
            (
                "empty protocol",
                body(&[
                    (SERVER_NAME, sni(&[(0, name)])),
                    (ALPN, alpn(&[b"h2", b""])),
                ]),
            ),
            (
                "psk not last",
                body(&[(PRE_SHARED_KEY, vec![]), (SERVER_NAME, sni(&[(0, name)]))]),
            ),
            ("trailing", {
                let mut bytes = body(&[(SERVER_NAME, sni(&[(0, name)]))]);
                bytes.push(0);
                bytes
            }),
        ];
        for (case, bytes) in cases {
            assert!(
                matches!(parse(&bytes), Err(HelloError::Malformed(_))),
                "{case}"
            );
        }
        assert!(
            parse(&body(&[
                (SERVER_NAME, sni(&[(0, name)])),
                (PRE_SHARED_KEY, vec![])
            ]))
            .is_ok()
        );
        let mut old = body(&[(SERVER_NAME, sni(&[(0, name)]))]);
        old[1] = 0;
        assert!(matches!(
            parse(&old),
            Err(HelloError::Malformed("legacy_version"))
        ));
        let mut long_session = body(&[(SERVER_NAME, sni(&[(0, name)]))]);
        long_session[34] = 33;
        assert!(parse(&long_session).is_err());
    }

    /// A small, fixed-seed generator: the same mutations every run, so a failure reproduces.
    struct XorShift(u64);

    impl XorShift {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, bound: usize) -> usize {
            (self.next() % bound.max(1) as u64) as usize
        }
    }

    #[test]
    fn survives_mutated_real_client_hellos() {
        let seeds = captured();
        let mut random = XorShift(0x5eed_0fa1_7ba7_2026);
        let mut accepted = 0;
        for round in 0..60_000 {
            let (_, base) = &seeds[round % seeds.len()];
            let mut bytes = base.clone();
            for _ in 0..1 + random.below(4) {
                let at = random.below(bytes.len());
                match random.below(7) {
                    0 => bytes[at] ^= 1 << random.below(8),
                    1 => bytes[at] = random.next() as u8,
                    2 => bytes[at] = [0, 0xff, 0x7f, 0x80][random.below(4)],
                    3 => bytes.truncate(at),
                    4 => {
                        let count = random.below(64);
                        let insert: Vec<u8> = (0..count).map(|_| random.next() as u8).collect();
                        bytes.splice(at..at, insert);
                    }
                    5 => {
                        let end = (at + random.below(64)).min(bytes.len());
                        bytes.drain(at..end);
                    }
                    _ => {
                        let end = (at + random.below(64)).min(bytes.len());
                        let copy = bytes[at..end].to_vec();
                        let to = random.below(bytes.len());
                        bytes.splice(to..to, copy);
                    }
                }
                if bytes.is_empty() {
                    break;
                }
            }
            // Fed in random pieces, as a network would deliver it.
            let mut reader = HelloReader::new();
            let mut rest: &[u8] = &bytes;
            let mut result = Ok(None);
            while !rest.is_empty() && matches!(result, Ok(None)) {
                let take = (1 + random.below(600)).min(rest.len());
                result = reader.push(&rest[..take]);
                rest = &rest[take..];
            }
            if let Ok(Some(hello)) = result {
                accepted += 1;
                assert!(!hello.server_name.is_empty());
                assert!(
                    hello
                        .alpn
                        .as_ref()
                        .is_none_or(|list| list.iter().all(|p| !p.is_empty()))
                );
                assert!(reader.into_raw().len() <= MAX_MESSAGE + MAX_RECORDS * 5 + MAX_RECORD);
            }
        }
        // Some mutations land where nothing is checked (the random, a cipher suite), so some still read.
        assert!(accepted > 0);
    }
}
