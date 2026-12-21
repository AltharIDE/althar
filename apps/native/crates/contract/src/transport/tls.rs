//! TLS pinned to the key a workspace's pairing code named (`@althar/transport-node`'s `https/https.ts`,
//! `workspaceHttpsAgent`): a workspace is taken only where its certificate's key is the one pinned (the SHA-256 of its
//! SubjectPublicKeyInfo) and the certificate is in date; the handshake's own signatures are checked against that key as
//! any TLS client checks them. The pin authenticates the key whatever the certificate's name, so a workspace is reached
//! at its own address or through Althar's relay by its relay name alike.
//!
//! Node verified the chain to the paired certificate too, the system's roots beside it; here the pin alone decides,
//! which is the check the pairing code makes: a chain to the paired certificate adds nothing a matching key doesn't.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_rustls::TlsConnector;
use futures_rustls::client::TlsStream;
use futures_rustls::rustls::client::danger::{
    HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
};
use futures_rustls::rustls::crypto::{
    CryptoProvider, verify_tls12_signature, verify_tls13_signature,
};
use futures_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use futures_rustls::rustls::{self, ClientConfig, DigitallySignedStruct, SignatureScheme};

use super::pairing::TLS_CERTIFICATE_MAX_BYTES;
use crate::ApiError;

/// Where a connection dials, where it isn't the origin's own address: a relay region's nodes. TLS and Host still name
/// the origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dial {
    pub host: String,
    pub port: u16,
}

/// An origin's host and port: `https://host[:port]`, an IPv6 host in brackets.
pub fn host_and_port(origin: &str) -> Option<(String, u16)> {
    let rest = origin.strip_prefix("https://")?;
    if rest.is_empty() || rest.contains(['/', '?', '#', '@']) {
        return None;
    }
    let (host, port) = if let Some(inner) = rest.strip_prefix('[') {
        let (host, after) = inner.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(port) => port.parse().ok()?,
            None if after.is_empty() => 443,
            None => return None,
        };
        (host.to_owned(), port)
    } else {
        match rest.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), port.parse().ok()?),
            None => (rest.to_owned(), 443),
        }
    };
    (!host.is_empty()).then_some((host, port))
}

/// The pin of a certificate's key, in hex: the SHA-256 of its SubjectPublicKeyInfo, as `tlsPublicKeyPin` makes it.
pub fn key_pin(certificate: &[u8]) -> Option<String> {
    let spki = der::spki_and_validity(certificate)?.0;
    Some(hex(
        ring::digest::digest(&ring::digest::SHA256, spki).as_ref()
    ))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A paired workspace's certificate, checked against its pin (`pairedCertificate`): its DER, where it's one and its key
/// is the one pinned.
pub fn paired_certificate(certificate: &str, pin: &str) -> Option<Vec<u8>> {
    let bytes = URL_SAFE_NO_PAD.decode(certificate).ok()?;
    if bytes.len() > TLS_CERTIFICATE_MAX_BYTES || URL_SAFE_NO_PAD.encode(&bytes) != certificate {
        return None;
    }
    (key_pin(&bytes)? == pin).then_some(bytes)
}

/// Takes a server only by the key pinned.
#[derive(Debug)]
struct Pinned {
    pin: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let refused = || {
            rustls::Error::General("The workspace certificate does not match this pairing.".into())
        };
        let (spki, not_before, not_after) =
            der::spki_and_validity(end_entity).ok_or_else(refused)?;
        let pin = hex(ring::digest::digest(&ring::digest::SHA256, spki).as_ref());
        let now = now.as_secs() as i64;
        if pin.len() != self.pin.len()
            || pin
                .bytes()
                .zip(self.pin.bytes())
                .fold(0, |differ, (a, b)| differ | (a ^ b))
                != 0
            || now < not_before
            || now >= not_after
        {
            return Err(refused());
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// A client's TLS that takes only the key pinned, from TLS 1.2.
pub fn pinned_config(pin: &str) -> Arc<ClientConfig> {
    // ring's provider, as the contract pins ring: its key exchanges are those Node's TLS offers a workspace.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .expect("ring's provider has the default versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned {
            pin: pin.to_owned(),
            provider,
        }))
        .with_no_client_auth();
    Arc::new(config)
}

fn unreachable_host(detail: String) -> Box<ApiError> {
    ApiError::new(
        "HostUnavailable",
        "The workspace did not accept this secure request. Check its address, certificate and pairing code.",
    )
    .with_detail(detail)
}

/// A TLS connection to an origin, at its own address or where `dial` says, taking only the key pinned.
pub async fn connect(
    origin: &str,
    pin: &str,
    dial: Option<&Dial>,
) -> Result<TlsStream<async_net::TcpStream>, Box<ApiError>> {
    let (host, port) =
        host_and_port(origin).ok_or_else(|| unreachable_host("not an origin".into()))?;
    let (to_host, to_port) = dial.map_or((host.as_str(), port), |dial| {
        (dial.host.as_str(), dial.port)
    });
    let tcp = async_net::TcpStream::connect((to_host, to_port))
        .await
        .map_err(|error| unreachable_host(error.to_string()))?;
    let name =
        ServerName::try_from(host.clone()).map_err(|error| unreachable_host(error.to_string()))?;
    TlsConnector::from(pinned_config(pin))
        .connect(name, tcp)
        .await
        .map_err(|error| unreachable_host(error.to_string()))
}

/// Just enough of DER to read a certificate's key and the dates it is good between.
mod der {
    /// One TLV: its tag, its contents, what follows it, and itself whole.
    type Tlv<'a> = (u8, &'a [u8], &'a [u8], &'a [u8]);

    fn tlv(bytes: &[u8]) -> Option<Tlv<'_>> {
        let (&tag, rest) = bytes.split_first()?;
        let (&first, rest) = rest.split_first()?;
        let (length, rest) = if first < 0x80 {
            (first as usize, rest)
        } else {
            let count = (first & 0x7f) as usize;
            if count == 0 || count > 4 || rest.len() < count {
                return None;
            }
            let length = rest[..count]
                .iter()
                .fold(0usize, |length, byte| (length << 8) | *byte as usize);
            (length, &rest[count..])
        };
        if rest.len() < length {
            return None;
        }
        let whole = &bytes[..bytes.len() - rest.len() + length];
        Some((tag, &rest[..length], &rest[length..], whole))
    }

    /// A certificate's SubjectPublicKeyInfo, whole, and its notBefore and notAfter in seconds since the epoch.
    pub fn spki_and_validity(certificate: &[u8]) -> Option<(&[u8], i64, i64)> {
        let (0x30, certificate, _, _) = tlv(certificate)? else {
            return None;
        };
        let (0x30, mut tbs, _, _) = tlv(certificate)? else {
            return None;
        };
        // version, where it's said
        if tbs.first() == Some(&0xa0) {
            tbs = tlv(tbs)?.2;
        }
        let (_serial, _, tbs, _) = tlv(tbs)?;
        let (_signature, _, tbs, _) = tlv(tbs)?;
        let (_issuer, _, tbs, _) = tlv(tbs)?;
        let (0x30, validity, tbs, _) = tlv(tbs)? else {
            return None;
        };
        let (_subject, _, tbs, _) = tlv(tbs)?;
        let (0x30, _, _, spki) = tlv(tbs)? else {
            return None;
        };
        let (before_tag, before, rest, _) = tlv(validity)?;
        let (after_tag, after, _, _) = tlv(rest)?;
        Some((spki, time(before_tag, before)?, time(after_tag, after)?))
    }

    /// A UTCTime or a GeneralizedTime, in UTC, in seconds since the epoch.
    fn time(tag: u8, bytes: &[u8]) -> Option<i64> {
        let text = std::str::from_utf8(bytes).ok()?.strip_suffix('Z')?;
        let (year, rest) = match tag {
            0x17 if text.len() == 12 => {
                let year: i64 = text[..2].parse().ok()?;
                (
                    if year < 50 { 2000 + year } else { 1900 + year },
                    &text[2..],
                )
            }
            0x18 if text.len() == 14 => (text[..4].parse().ok()?, &text[4..]),
            _ => return None,
        };
        let field = |at: usize| -> Option<i64> { rest.get(at..at + 2)?.parse().ok() };
        let (month, day, hour, minute, second) =
            (field(0)?, field(2)?, field(4)?, field(6)?, field(8)?);
        Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
    }

    /// Days since 1970-01-01 of a date in the proleptic Gregorian calendar.
    fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let of_era = year - era * 400;
        let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
        let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
        era * 146_097 + of_cycle - 719_468
    }

    #[cfg(test)]
    mod tests {
        use super::days_from_civil;

        #[test]
        fn counts_days_as_the_calendar_does() {
            assert_eq!(days_from_civil(1970, 1, 1), 0);
            assert_eq!(days_from_civil(2000, 3, 1), 11_017);
            assert_eq!(days_from_civil(2026, 12, 21), 20_808);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::host_and_port;

    #[test]
    fn reads_an_origins_host_and_port() {
        assert_eq!(
            host_and_port("https://my-vps.test:6769"),
            Some(("my-vps.test".into(), 6769))
        );
        assert_eq!(
            host_and_port("https://my-vps.test"),
            Some(("my-vps.test".into(), 443))
        );
        assert_eq!(
            host_and_port("https://[::1]:8443"),
            Some(("::1".into(), 8443))
        );
        assert_eq!(host_and_port("https://host/path"), None);
        assert_eq!(host_and_port("http://host"), None);
    }
}
