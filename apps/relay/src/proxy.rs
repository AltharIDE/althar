//! The PROXY protocol, version 2 (PROTOCOL.md §2.1): the header a load balancer puts before a connection's own
//! bytes, saying whose connection it is. Read strictly and to a bound: TCP over IPv4 or IPv6, or `LOCAL` for the
//! balancer's own health checks; anything else closes the connection. Version 1's text header is not accepted.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt};

/// The twelve bytes every version 2 header starts with.
pub const SIGNATURE: [u8; 12] = *b"\r\n\r\n\0\r\nQUIT\n";
/// The longest address block read: addresses and any TLVs a balancer adds (AWS's and Google's are well within it).
pub const MAX_BLOCK: usize = 1024;

/// What a header says about the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    /// A client's connection, relayed.
    Proxied {
        /// The client's address.
        source: SocketAddr,
        /// The address the client connected to.
        destination: SocketAddr,
    },
    /// The balancer's own connection: the socket's peer is the one to go by.
    Local,
}

/// Why a connection's first bytes aren't a header the node accepts.
#[derive(Debug, Error)]
pub enum ProxyError {
    /// Not a version 2 header of a kind the node accepts.
    #[error("malformed PROXY header: {0}")]
    Malformed(&'static str),
    /// The connection ended first.
    #[error("closed before a whole PROXY header")]
    Closed,
    /// Reading failed.
    #[error("reading the PROXY header failed: {0}")]
    Io(io::Error),
}

/// Reads the 16 fixed bytes: the length of the address block that follows, once they are a header's.
pub fn block_length(fixed: &[u8; 16]) -> Result<usize, ProxyError> {
    if fixed[..12] != SIGNATURE {
        return Err(ProxyError::Malformed("signature"));
    }
    if fixed[12] >> 4 != 2 {
        return Err(ProxyError::Malformed("version"));
    }
    if fixed[12] & 0xf > 1 {
        return Err(ProxyError::Malformed("command"));
    }
    let length = usize::from(u16::from_be_bytes([fixed[14], fixed[15]]));
    if length > MAX_BLOCK {
        return Err(ProxyError::Malformed("length"));
    }
    Ok(length)
}

/// Reads a whole header: the 16 fixed bytes and the address block they announce.
pub fn parse(fixed: &[u8; 16], block: &[u8]) -> Result<Header, ProxyError> {
    let malformed = ProxyError::Malformed;
    if block.len() != block_length(fixed)? {
        return Err(malformed("length"));
    }
    // LOCAL: the balancer's own connection, whatever else the header says.
    if fixed[12] & 0xf == 0 {
        return Ok(Header::Local);
    }
    let (source, destination, rest) = match fixed[13] {
        // TCP over IPv4: two addresses, two ports.
        0x11 if block.len() >= 12 => {
            let ip = |at: usize| {
                IpAddr::V4(Ipv4Addr::new(
                    block[at],
                    block[at + 1],
                    block[at + 2],
                    block[at + 3],
                ))
            };
            let port = |at: usize| u16::from_be_bytes([block[at], block[at + 1]]);
            (
                SocketAddr::new(ip(0), port(8)),
                SocketAddr::new(ip(4), port(10)),
                &block[12..],
            )
        }
        // TCP over IPv6.
        0x21 if block.len() >= 36 => {
            let ip = |at: usize| {
                let mut octets = [0u8; 16];
                octets.copy_from_slice(&block[at..at + 16]);
                IpAddr::V6(Ipv6Addr::from(octets))
            };
            let port = |at: usize| u16::from_be_bytes([block[at], block[at + 1]]);
            (
                SocketAddr::new(ip(0), port(32)),
                SocketAddr::new(ip(16), port(34)),
                &block[36..],
            )
        }
        0x11 | 0x21 => return Err(malformed("addresses")),
        _ => return Err(malformed("family")),
    };
    // TLVs: the node reads none, but they must fill the rest exactly.
    let mut tlvs = rest;
    while !tlvs.is_empty() {
        if tlvs.len() < 3 {
            return Err(malformed("tlv"));
        }
        let length = usize::from(u16::from_be_bytes([tlvs[1], tlvs[2]]));
        if tlvs.len() < 3 + length {
            return Err(malformed("tlv"));
        }
        tlvs = &tlvs[3 + length..];
    }
    Ok(Header::Proxied {
        source,
        destination,
    })
}

/// Reads a header from `io`, taking exactly its bytes. The caller bounds the time it may take.
pub async fn read<R: AsyncRead + Unpin>(io: &mut R) -> Result<Header, ProxyError> {
    let mut fixed = [0u8; 16];
    // A text (version 1) header or a TLS record fails on the first byte, without waiting for more.
    read_exact(io, &mut fixed[..1]).await?;
    if fixed[0] != SIGNATURE[0] {
        return Err(ProxyError::Malformed("signature"));
    }
    read_exact(io, &mut fixed[1..]).await?;
    let mut block = vec![0u8; block_length(&fixed)?];
    read_exact(io, &mut block).await?;
    parse(&fixed, &block)
}

async fn read_exact<R: AsyncRead + Unpin>(io: &mut R, buffer: &mut [u8]) -> Result<(), ProxyError> {
    match io.read_exact(buffer).await {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Err(ProxyError::Closed),
        Err(error) => Err(ProxyError::Io(error)),
    }
}

/// An address range, `10.0.0.0/8` or `fd00::/8`: where a node accepts PROXY headers from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    network: IpAddr,
    prefix: u8,
}

impl Cidr {
    /// Reads `address/prefix`; the address may not have bits set past the prefix.
    pub fn parse(text: &str) -> Option<Self> {
        let (address, prefix) = text.split_once('/')?;
        let network: IpAddr = address.parse().ok()?;
        if prefix.is_empty()
            || prefix.len() > 3
            || !prefix.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        let prefix: u8 = prefix.parse().ok()?;
        let bits = if network.is_ipv4() { 32 } else { 128 };
        let cidr = Self { network, prefix };
        (prefix <= bits && cidr.contains(network) && mask(network, prefix) == network)
            .then_some(cidr)
    }

    /// Whether `address` is in the range. An IPv4 address mapped into IPv6 is read as IPv4.
    pub fn contains(&self, address: IpAddr) -> bool {
        let address = address.to_canonical();
        address.is_ipv4() == self.network.is_ipv4() && mask(address, self.prefix) == self.network
    }
}

/// `address` with every bit past `prefix` cleared.
pub fn mask(address: IpAddr, prefix: u8) -> IpAddr {
    match address {
        IpAddr::V4(v4) => {
            let bits = u32::from(v4);
            let kept = u32::MAX
                .checked_shl(32 - u32::from(prefix.min(32)))
                .unwrap_or(0);
            IpAddr::V4(Ipv4Addr::from(bits & kept))
        }
        IpAddr::V6(v6) => {
            let bits = u128::from(v6);
            let kept = u128::MAX
                .checked_shl(128 - u32::from(prefix.min(128)))
                .unwrap_or(0);
            IpAddr::V6(Ipv6Addr::from(bits & kept))
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A version 2 header for a TCP connection from `source` to `destination`, with `tlvs` after the addresses.
    pub(crate) fn header(source: SocketAddr, destination: SocketAddr, tlvs: &[u8]) -> Vec<u8> {
        let mut block = Vec::new();
        let family = match (source.ip(), destination.ip()) {
            (IpAddr::V4(from), IpAddr::V4(to)) => {
                block.extend_from_slice(&from.octets());
                block.extend_from_slice(&to.octets());
                0x11
            }
            (IpAddr::V6(from), IpAddr::V6(to)) => {
                block.extend_from_slice(&from.octets());
                block.extend_from_slice(&to.octets());
                0x21
            }
            _ => 0,
        };
        block.extend_from_slice(&source.port().to_be_bytes());
        block.extend_from_slice(&destination.port().to_be_bytes());
        block.extend_from_slice(tlvs);
        let mut bytes = SIGNATURE.to_vec();
        bytes.extend_from_slice(&[0x21, family]);
        bytes.extend_from_slice(&(block.len() as u16).to_be_bytes());
        bytes.extend_from_slice(&block);
        bytes
    }

    async fn read_bytes(bytes: &[u8]) -> Result<Header, ProxyError> {
        let mut io = bytes;
        read(&mut io).await
    }

    fn addr(text: &str) -> SocketAddr {
        text.parse().unwrap_or(SocketAddr::from(([0, 0, 0, 0], 0)))
    }

    #[tokio::test]
    async fn reads_ipv4_ipv6_and_local_headers_and_nothing_more() {
        let v4 = header(addr("203.0.113.7:51234"), addr("10.0.0.2:443"), &[]);
        let mut io: &[u8] = &[v4.as_slice(), b"\x16\x03\x01"].concat();
        let read_v4 = read(&mut io).await;
        assert_eq!(
            read_v4.ok(),
            Some(Header::Proxied {
                source: addr("203.0.113.7:51234"),
                destination: addr("10.0.0.2:443")
            })
        );
        assert_eq!(io, b"\x16\x03\x01");
        // AWS adds a VPC endpoint TLV (0xEA); it is skipped.
        let v6 = header(
            addr("[2001:db8::7]:51234"),
            addr("[2001:db8::2]:443"),
            &[0xea, 0, 3, 1, 2, 3],
        );
        assert_eq!(
            read_bytes(&v6).await.ok(),
            Some(Header::Proxied {
                source: addr("[2001:db8::7]:51234"),
                destination: addr("[2001:db8::2]:443")
            })
        );
        let mut local = SIGNATURE.to_vec();
        local.extend_from_slice(&[0x20, 0x00, 0, 0]);
        assert_eq!(read_bytes(&local).await.ok(), Some(Header::Local));
        let mut local_with_addresses = SIGNATURE.to_vec();
        local_with_addresses.extend_from_slice(&[0x20, 0x11, 0, 12]);
        local_with_addresses.extend_from_slice(&[1; 12]);
        assert_eq!(
            read_bytes(&local_with_addresses).await.ok(),
            Some(Header::Local)
        );
    }

    #[tokio::test]
    async fn refuses_everything_else() {
        let good = header(addr("203.0.113.7:51234"), addr("10.0.0.2:443"), &[]);
        let with = |at: usize, value: u8| {
            let mut bytes = good.clone();
            bytes[at] = value;
            bytes
        };
        let cases: Vec<(&str, Vec<u8>)> = vec![
            (
                "version 1",
                b"PROXY TCP4 203.0.113.7 10.0.0.2 51234 443\r\n".to_vec(),
            ),
            ("tls", vec![0x16, 3, 1, 0, 5]),
            ("signature", with(5, b'x')),
            ("version", with(12, 0x11)),
            ("command", with(12, 0x22)),
            ("udp", with(13, 0x12)),
            ("unix", with(13, 0x31)),
            ("unspec", with(13, 0x00)),
            ("short addresses", {
                let mut bytes = with(15, 11);
                bytes.pop();
                bytes
            }),
            ("v6 in a v4 block", with(13, 0x21)),
            (
                "broken tlv",
                header(addr("1.2.3.4:5"), addr("5.6.7.8:9"), &[0xea, 0, 9, 1]),
            ),
            (
                "short tlv",
                header(addr("1.2.3.4:5"), addr("5.6.7.8:9"), &[0xea, 0]),
            ),
            ("too long", {
                let mut bytes = with(14, 0x04);
                bytes[15] = 1;
                bytes
            }),
        ];
        for (case, bytes) in cases {
            let result = read_bytes(&bytes).await;
            assert!(
                matches!(result, Err(ProxyError::Malformed(_))),
                "{case}: {result:?}"
            );
        }
        assert!(matches!(
            read_bytes(&good[..20]).await,
            Err(ProxyError::Closed)
        ));
        assert!(matches!(read_bytes(&[]).await, Err(ProxyError::Closed)));
    }

    #[test]
    fn matches_address_ranges() {
        let Some(private) = Cidr::parse("10.0.0.0/8") else {
            panic!("a range");
        };
        assert!(private.contains("10.200.3.4".parse().unwrap_or(IpAddr::from([0; 4]))));
        assert!(private.contains("::ffff:10.1.2.3".parse().unwrap_or(IpAddr::from([0; 4]))));
        assert!(!private.contains("11.0.0.1".parse().unwrap_or(IpAddr::from([10; 4]))));
        assert!(!private.contains("::1".parse().unwrap_or(IpAddr::from([10; 4]))));
        let Some(v6) = Cidr::parse("fd00::/8") else {
            panic!("a range");
        };
        assert!(v6.contains("fd12::1".parse().unwrap_or(IpAddr::from([0; 4]))));
        assert!(
            Cidr::parse("0.0.0.0/0").is_some_and(|all| all.contains(IpAddr::from([8, 8, 8, 8])))
        );
        assert!(Cidr::parse("192.0.2.1/32").is_some());
        for text in [
            "10.0.0.1/8",
            "10.0.0.0/33",
            "10.0.0.0",
            "10.0.0.0/",
            "10.0.0.0/+8",
            "fd00::/129",
            "x/8",
        ] {
            assert_eq!(Cidr::parse(text), None, "{text}");
        }
        assert_eq!(
            mask(
                "2001:db8:1:2:3:4:5:6"
                    .parse()
                    .unwrap_or(IpAddr::from([0; 4])),
                64
            ),
            "2001:db8:1:2::".parse().unwrap_or(IpAddr::from([0; 4]))
        );
    }
}
