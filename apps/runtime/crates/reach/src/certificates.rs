//! The certificates a workspace makes itself for the devices that reach it (packages/transport-node/src/https/
//! selfSigned.ts), and reading one kept. Nothing public vouches for them: a device takes the workspace's certificate, or its
//! own authority's, from its pairing code, and checks the server's key against its pin. So the key is what stays, and the
//! certificate is made again from it before it ends.
//!
//! One for a server meets what iOS asks of each: a P-256 key signed with SHA-256, its names among its subject alternative
//! names, serverAuth, and 825 days or fewer.

use std::net::IpAddr;

use althar_kit::js;
use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DistinguishedName, DnType, DnValue,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyIdMethod, KeyPair, KeyUsagePurpose,
    PKCS_ECDSA_P256_SHA256, PublicKeyData, SanType, SerialNumber, SignatureAlgorithm,
};
use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey, agree_ephemeral};
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::CertifiedKey;
use sha1::{Digest, Sha1};
use time::OffsetDateTime;
use x509_parser::extensions::ParsedExtension;
use x509_parser::prelude::{FromDer, X509Certificate};

use crate::encoded::hex;
use crate::pairings::Trust;

const DAY: i64 = 24 * 60 * 60_000;
/// How far before it is made a certificate starts, for a client whose clock runs behind.
const BACKDATED: i64 = DAY;
/// How long a workspace's server certificate lasts, from its start: within the 398 days iOS lets a public one last.
const SERVER_CERTIFICATE: i64 = 397 * DAY;
/// 31 December 2049, 23:59:59: the last a certificate's short form of a time says.
const UNTIL: i64 = 2_524_607_999_000;

/// Why a certificate wasn't made, or doesn't read. It names nothing of the key.
#[derive(Debug, thiserror::Error)]
pub enum CertificateError {
    #[error("the certificate couldn't be made: {0}")]
    Making(#[from] rcgen::Error),
    #[error("the certificate or its key doesn't read")]
    Unreadable,
    #[error("the authority given did not sign the certificate")]
    AnotherAuthoritys,
    #[error("this computer gave no random bytes")]
    NoRandom,
}

/// A certificate and its private key, each PEM.
#[derive(Clone, PartialEq, Eq)]
pub struct Certified {
    pub certificate: String,
    pub key: String,
}

impl std::fmt::Debug for Certified {
    /// Never the key.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Certified")
    }
}

/// How long a server's certificate lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasting {
    /// As iOS asks at any name but a .local one.
    Short,
    /// Into 2049.
    Long,
}

fn moment(millis: i64) -> OffsetDateTime {
    // Within what it holds: the runtime's clock, a day off, or 2049.
    OffsetDateTime::from_unix_timestamp(millis.div_euclid(1000))
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

/// The kept key, or a new P-256 one.
fn key_pair(kept: Option<&str>) -> Result<KeyPair, CertificateError> {
    Ok(match kept {
        Some(kept) => KeyPair::from_pem(kept)?,
        None => KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?,
    })
}

/// What every certificate here says: its name, a serial number of its own, when it holds, and its key's identifier as
/// RFC 5280 has it.
fn parameters(
    name: &str,
    key: &impl PublicKeyData,
    now: i64,
    until: i64,
) -> Result<CertificateParams, CertificateError> {
    let mut parameters = CertificateParams::default();
    let name = js::slice_to(name, 64);
    let name = if name.is_empty() {
        "Althar".to_owned()
    } else {
        name
    };
    let mut named = DistinguishedName::new();
    named.push(DnType::CommonName, DnValue::Utf8String(name));
    parameters.distinguished_name = named;
    let mut serial = [0_u8; 16];
    getrandom::fill(&mut serial).map_err(|_| CertificateError::NoRandom)?;
    // Positive, and its first byte never 0.
    serial[0] = serial[0] & 0x7f | 0x40;
    parameters.serial_number = Some(SerialNumber::from_slice(&serial));
    parameters.not_before = moment(now - BACKDATED);
    parameters.not_after = moment(until.min(UNTIL));
    let id = Sha1::digest(key.der_bytes());
    parameters.key_identifier_method = KeyIdMethod::PreSpecified(id.to_vec());
    Ok(parameters)
}

/// What a server's certificate says: its names, each a DNS name or an address.
fn for_server(
    name: &str,
    hosts: &[String],
    key: &KeyPair,
    now: i64,
    until: i64,
) -> Result<CertificateParams, CertificateError> {
    let mut parameters = parameters(name, key, now, until)?;
    for host in hosts {
        parameters
            .subject_alt_names
            .push(match host.parse::<IpAddr>() {
                Ok(address) => SanType::IpAddress(address),
                Err(_) => SanType::DnsName(host.as_str().try_into()?),
            });
    }
    parameters.is_ca = IsCa::ExplicitNoCa;
    parameters.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    parameters.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    Ok(parameters)
}

/// PEM with a line's end the same on every computer.
fn plain(pem: &str) -> String {
    pem.replace("\r\n", "\n")
}

/// A new P-256 private key: PKCS #8, PEM.
pub fn new_key() -> Result<String, CertificateError> {
    Ok(plain(&key_pair(None)?.serialize_pem()))
}

/// The public key of a private one, as SPKI in DER.
pub fn public_key_of(key: &str) -> Result<Vec<u8>, CertificateError> {
    Ok(key_pair(Some(key))?.subject_public_key_info())
}

/// A new authority of the workspace's own, into 2049: what phones and other clients take as their only root. The workers' is
/// another.
pub fn new_authority(name: &str, now: i64) -> Result<Certified, CertificateError> {
    let key = key_pair(None)?;
    let mut parameters = parameters(name, &key, now, UNTIL)?;
    parameters.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    parameters.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    let kept = plain(&key.serialize_pem());
    let made = CertifiedIssuer::self_signed(parameters, key)?;
    Ok(Certified {
        certificate: plain(&made.pem()),
        key: kept,
    })
}

/// A server's certificate signed with its own key, into 2049, of the kept key or a new one: a workspace's at a .local name,
/// which clients released before the workspace had an authority trust by its bytes.
pub fn self_signed(
    name: &str,
    hosts: &[String],
    now: i64,
    kept: Option<&str>,
) -> Result<Certified, CertificateError> {
    let key = key_pair(kept)?;
    let made = for_server(name, hosts, &key, now, UNTIL)?.self_signed(&key)?;
    Ok(Certified {
        certificate: plain(&made.pem()),
        key: kept.map_or_else(|| plain(&key.serialize_pem()), str::to_owned),
    })
}

/// A server's certificate signed by the workspace's authority, of the kept key or a new one.
pub fn authority_signed(
    name: &str,
    hosts: &[String],
    now: i64,
    authority: &Certified,
    kept: Option<&str>,
    lasting: Lasting,
) -> Result<Certified, CertificateError> {
    let key = key_pair(kept)?;
    let until = match lasting {
        Lasting::Short => now - BACKDATED + SERVER_CERTIFICATE,
        Lasting::Long => UNTIL,
    };
    let mut parameters = for_server(name, hosts, &key, now, until)?;
    parameters.use_authority_key_identifier_extension = true;
    let issuer = Issuer::from_ca_cert_pem(&authority.certificate, key_pair(Some(&authority.key))?)?;
    let made = parameters.signed_by(&key, &issuer)?;
    Ok(Certified {
        certificate: plain(&made.pem()),
        key: kept.map_or_else(|| plain(&key.serialize_pem()), str::to_owned),
    })
}

/// What comes before a P-256 public key's point in its SPKI, as every maker of one writes it.
const P256: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

/// Another computer's P-256 public key.
pub struct TheirKey([u8; 65]);

impl TheirKey {
    /// The key of an SPKI in DER; none where it isn't one.
    pub fn read(spki: &[u8]) -> Option<Self> {
        let point: [u8; 65] = spki.strip_prefix(&P256)?.try_into().ok()?;
        // Agreeing on a secret with it, which nobody keeps, is refused of a point that isn't on the curve.
        let own = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new()).ok()?;
        agree_ephemeral(own, &UnparsedPublicKey::new(&ECDH_P256, point), |_| ()).ok()?;
        Some(Self(point))
    }

    /// The SHA-256 of its SPKI, in hexadecimal.
    pub fn fingerprint(&self) -> String {
        hex(digest(&SHA256, &[P256.as_slice(), &self.0].concat()).as_ref())
    }
}

impl PublicKeyData for TheirKey {
    fn der_bytes(&self) -> &[u8] {
        &self.0
    }

    fn algorithm(&self) -> &'static SignatureAlgorithm {
        &PKCS_ECDSA_P256_SHA256
    }
}

/// A client's certificate for another computer's key, signed by an authority of the workspace's, into 2049: PEM.
pub fn client_signed(
    name: &str,
    key: &TheirKey,
    now: i64,
    authority: &Certified,
) -> Result<String, CertificateError> {
    let mut parameters = parameters(name, key, now, UNTIL)?;
    parameters.is_ca = IsCa::ExplicitNoCa;
    parameters.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    parameters.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    parameters.use_authority_key_identifier_extension = true;
    let issuer = Issuer::from_ca_cert_pem(&authority.certificate, key_pair(Some(&authority.key))?)?;
    Ok(plain(&parameters.signed_by(key, &issuer)?.pem()))
}

/// What a listener serves: a certificate and its key, and the authority that signed it, where a pairing code is to carry it.
#[derive(Clone)]
pub struct Served {
    /// PEM, the certificate first where it is a chain.
    pub certificate: Vec<u8>,
    /// PEM.
    pub key: Vec<u8>,
    /// PEM.
    pub authority: Option<Vec<u8>>,
}

impl Served {
    /// The chain it serves and the key it proves it by.
    pub(crate) fn read(
        &self,
    ) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), CertificateError> {
        let chain: Result<Vec<_>, _> = CertificateDer::pem_slice_iter(&self.certificate).collect();
        let chain = chain.map_err(|_| CertificateError::Unreadable)?;
        let key = PrivateKeyDer::from_pem_slice(&self.key);
        let key = key.map_err(|_| CertificateError::Unreadable)?;
        if chain.is_empty() {
            return Err(CertificateError::Unreadable);
        }
        Ok((chain, key))
    }

    /// Whether its key is its certificate's.
    pub fn is_whole(&self) -> bool {
        let Ok((chain, key)) = self.read() else {
            return false;
        };
        let signs = rustls::crypto::ring::sign::any_supported_type(&key);
        signs.is_ok_and(|signs| CertifiedKey::new(chain, signs).keys_match().is_ok())
    }

    /// How a pairing code has clients trust it. An authority that didn't sign it is refused, never carried: a client would turn
    /// the code away.
    pub fn trust(&self) -> Result<Trust, CertificateError> {
        let certificate = der_of(&self.certificate)?;
        let authority = self.authority.as_deref().map(der_of).transpose()?;
        if let Some(authority) = &authority
            && !issued_by(&certificate, authority)?
        {
            return Err(CertificateError::AnotherAuthoritys);
        }
        Ok(Trust {
            key_pin: key_pin(&certificate)?,
            certificate,
            authority,
        })
    }
}

/// The first certificate of a PEM.
pub fn der_of(pem: &[u8]) -> Result<Vec<u8>, CertificateError> {
    let read = CertificateDer::from_pem_slice(pem);
    Ok(read.map_err(|_| CertificateError::Unreadable)?.to_vec())
}

fn read(der: &[u8]) -> Result<X509Certificate<'_>, CertificateError> {
    match X509Certificate::from_der(der) {
        Ok(([], certificate)) => Ok(certificate),
        _ => Err(CertificateError::Unreadable),
    }
}

/// The SHA-256 of a certificate's key, which a device pins as it pairs.
pub fn key_pin(der: &[u8]) -> Result<String, CertificateError> {
    let certificate = read(der)?;
    Ok(hex(digest(&SHA256, certificate.public_key().raw).as_ref()))
}

/// Whether a certificate's key is one every client takes: RSA's, or one on an elliptic curve.
pub fn is_widely_taken(der: &[u8]) -> Result<bool, CertificateError> {
    const TAKEN: [&str; 3] = [
        "1.2.840.113549.1.1.1",
        "1.2.840.113549.1.1.10",
        "1.2.840.10045.2.1",
    ];
    let of = read(der)?.public_key().algorithm.algorithm.to_id_string();
    Ok(TAKEN.contains(&of.as_str()))
}

/// Whether a certificate is an authority's.
pub fn is_authority(der: &[u8]) -> Result<bool, CertificateError> {
    Ok(read(der)?.is_ca())
}

/// From when to when a certificate holds, in milliseconds since the epoch.
pub fn holds(der: &[u8]) -> Result<(i64, i64), CertificateError> {
    let certificate = read(der)?;
    let validity = certificate.validity();
    let millis = |seconds: i64| seconds.saturating_mul(1000);
    Ok((
        millis(validity.not_before.timestamp()),
        millis(validity.not_after.timestamp()),
    ))
}

/// Whether an authority signed a certificate: it is the one the certificate names, may sign, and its key did.
pub fn issued_by(der: &[u8], authority: &[u8]) -> Result<bool, CertificateError> {
    let (certificate, authority) = (read(der)?, read(authority)?);
    let named = certificate.issuer().as_raw() == authority.subject().as_raw();
    let may = (authority.key_usage())
        .map_err(|_| CertificateError::Unreadable)?
        .is_none_or(|usage| usage.value.key_cert_sign());
    let by =
        certificate
            .extensions()
            .iter()
            .find_map(|extension| match extension.parsed_extension() {
                ParsedExtension::AuthorityKeyIdentifier(by) => by.key_identifier.as_ref(),
                _ => None,
            });
    let its =
        authority
            .extensions()
            .iter()
            .find_map(|extension| match extension.parsed_extension() {
                ParsedExtension::SubjectKeyIdentifier(its) => Some(its),
                _ => None,
            });
    let same = by.zip(its).is_none_or(|(by, its)| by == its);
    Ok(named
        && may
        && same
        && certificate
            .verify_signature(Some(authority.public_key()))
            .is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_115_600_000;

    fn hosts(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn served(made: &Certified, authority: Option<&Certified>) -> Served {
        Served {
            certificate: made.certificate.clone().into_bytes(),
            key: made.key.clone().into_bytes(),
            authority: authority.map(|authority| authority.certificate.clone().into_bytes()),
        }
    }

    #[test]
    fn a_certificate_made_again_keeps_its_key_and_its_authority() {
        let authority = new_authority("Althar workspace clients", NOW).unwrap();
        let names = hosts(&["mac.example.com", "127.0.0.1", "::1"]);
        let make = |kept: Option<&str>, now| {
            authority_signed(
                "Althar on mac",
                &names,
                now,
                &authority,
                kept,
                Lasting::Short,
            )
            .unwrap()
        };
        let first = make(None, NOW);
        let again = make(Some(&first.key), NOW + DAY);
        assert_eq!(first.key, again.key);
        let (one, other) = (
            served(&first, Some(&authority)),
            served(&again, Some(&authority)),
        );
        let (one, other) = (one.trust().unwrap(), other.trust().unwrap());
        assert_eq!(one.key_pin, other.key_pin);
        assert_eq!(one.authority, other.authority);
        assert_ne!(one.certificate, other.certificate);
        assert_eq!(
            holds(&one.certificate).unwrap(),
            (NOW - DAY, NOW + 396 * DAY)
        );
        let (one, other) = (
            read(&one.certificate).unwrap(),
            read(&other.certificate).unwrap(),
        );
        assert_ne!(one.raw_serial(), other.raw_serial());
        assert_eq!(one.raw_serial().len(), 16);
    }

    #[test]
    fn an_authority_that_did_not_sign_is_refused() {
        let [own, other] = [0, 1].map(|_| new_authority("Althar workspace clients", NOW).unwrap());
        let names = hosts(&["mac.example.com"]);
        let made = authority_signed("mac", &names, NOW, &own, None, Lasting::Long).unwrap();
        assert!(served(&made, Some(&own)).trust().is_ok());
        assert!(matches!(
            served(&made, Some(&other)).trust(),
            Err(CertificateError::AnotherAuthoritys)
        ));
        let alone = self_signed("mac", &names, NOW, Some(&made.key)).unwrap();
        assert!(served(&alone, Some(&own)).trust().is_err());
        let der = der_of(alone.certificate.as_bytes()).unwrap();
        assert_eq!(holds(&der).unwrap().1, UNTIL);
        assert_eq!(
            served(&alone, None).trust().unwrap().key_pin,
            served(&made, None).trust().unwrap().key_pin
        );
    }

    #[test]
    fn says_what_ios_asks_of_a_server() {
        let made = self_signed("", &hosts(&["mac.local", "127.0.0.1"]), NOW, None).unwrap();
        let der = der_of(made.certificate.as_bytes()).unwrap();
        let certificate = read(&der).unwrap();
        assert_eq!(certificate.subject().to_string(), "CN=Althar");
        assert!(!certificate.is_ca());
        let usage = certificate.extended_key_usage().unwrap().unwrap().value;
        assert!(usage.server_auth && !usage.client_auth && !usage.any);
        let usage = certificate.key_usage().unwrap().unwrap().value;
        assert!(usage.digital_signature() && !usage.key_cert_sign());
        let names = certificate.subject_alternative_name().unwrap().unwrap();
        assert_eq!(names.value.general_names.len(), 2);
        assert!(certificate.verify_signature(None).is_ok());
    }
}
