//! An X.509 certificate as a phone's attestation carries it, read from its DER (packages/runtime/src/kit/encoding/x509.ts;
//! RFC 5280): what it says, and whether a key signed it. Only what checking an attestation needs: no path building, policies
//! or names beyond their attributes' types, and a signature is checked over the very bytes it covers.

use ring::signature::{self, UnparsedPublicKey, VerificationAlgorithm};

use super::der::{Der, INTEGER, Read, Unread, read as element, there};

const ECDSA_SHA256: &str = "1.2.840.10045.4.3.2";
const ECDSA_SHA384: &str = "1.2.840.10045.4.3.3";
const RSA_SHA256: &str = "1.2.840.113549.1.1.11";
const RSA_SHA384: &str = "1.2.840.113549.1.1.12";
const RSA_SHA512: &str = "1.2.840.113549.1.1.13";
const EC_KEY: &str = "1.2.840.10045.2.1";
const RSA_KEY: &str = "1.2.840.113549.1.1.1";
const P_256: &str = "1.2.840.10045.3.1.7";
const P_384: &str = "1.3.132.0.34";

/// A certificate read.
#[derive(Clone, Debug)]
pub struct Certificate<'a> {
    /// Its serial number, as Google's revocation list keys it.
    pub serial: String,
    pub not_before: i64,
    pub not_after: i64,
    /// The types of its subject's attributes, each an object identifier.
    pub subject_attributes: Vec<String>,
    /// Its key's SubjectPublicKeyInfo.
    pub public_key: &'a [u8],
    /// Its key's own bits: an EC key's point.
    pub key_bits: &'a [u8],
    /// Its extensions, by object identifier: each one's value, the DER inside its OCTET STRING.
    extensions: Vec<(String, &'a [u8])>,
    signed: &'a [u8],
    algorithm: String,
    signature: &'a [u8],
}

impl<'a> Certificate<'a> {
    pub fn read(bytes: &'a [u8]) -> Read<Self> {
        let parts = element(bytes)?.sequence()?;
        let [tbs, algorithm, signature] = parts.as_slice() else {
            return Err(Unread("Not a certificate"));
        };
        let fields = tbs.sequence()?;
        // Version 3 alone carries extensions, and every certificate an attestation needs has them.
        let old = Unread("Not a version 3 certificate");
        let (Some(version), Some(inner)) = (fields.first(), fields.get(2)) else {
            return Err(old);
        };
        if version.explicit(0)?.integer(INTEGER)? != 2 {
            return Err(old);
        }
        // What it says it is signed with, inside what is signed, is what it is signed with.
        if inner.bytes != algorithm.bytes {
            return Err(Unread(
                "The signature algorithm differs from what was signed",
            ));
        }
        let validity = there(fields.get(4))?.sequence()?;
        if validity.len() > 2 {
            return Err(Unread("A validity of more than two times"));
        }
        let spki = there(fields.get(6))?;
        let key = spki.sequence()?;
        let [_, key] = key.as_slice() else {
            return Err(Unread("Not a public key"));
        };
        let mut attributes = Vec::new();
        for relative in there(fields.get(5))?.sequence()? {
            for attribute in relative.set()? {
                attributes.push(there(attribute.sequence()?.first())?.identifier()?);
            }
        }
        Ok(Self {
            serial: there(fields.get(1))?.hexadecimal()?,
            not_before: there(validity.first())?.time()?,
            not_after: there(validity.get(1))?.time()?,
            subject_attributes: attributes,
            public_key: spki.bytes,
            key_bits: key.bits()?,
            extensions: extensions_of(&fields[7..])?,
            signed: tbs.bytes,
            algorithm: there(algorithm.sequence()?.first())?.identifier()?,
            signature: signature.bits()?,
        })
    }

    pub fn has_extension(&self, id: &str) -> bool {
        self.extensions.iter().any(|(there, _)| there == id)
    }

    /// The element an extension's value holds.
    pub fn extension(&self, id: &str) -> Read<Option<Der<'a>>> {
        let found = self.extensions.iter().find(|(there, _)| there == id);
        found.map(|(_, value)| element(value)).transpose()
    }

    /// Whether `key` signed it, with an algorithm read here: its issuer's key, or its own for a root.
    pub fn signed_with(&self, key: &PublicKey<'_>) -> bool {
        let algorithm: &'static dyn VerificationAlgorithm = match (key, self.algorithm.as_str()) {
            (PublicKey::P256(_), ECDSA_SHA256) => &signature::ECDSA_P256_SHA256_ASN1,
            (PublicKey::P256(_), ECDSA_SHA384) => &signature::ECDSA_P256_SHA384_ASN1,
            (PublicKey::P384(_), ECDSA_SHA256) => &signature::ECDSA_P384_SHA256_ASN1,
            (PublicKey::P384(_), ECDSA_SHA384) => &signature::ECDSA_P384_SHA384_ASN1,
            (PublicKey::Rsa(_), RSA_SHA256) => &signature::RSA_PKCS1_2048_8192_SHA256,
            (PublicKey::Rsa(_), RSA_SHA384) => &signature::RSA_PKCS1_2048_8192_SHA384,
            (PublicKey::Rsa(_), RSA_SHA512) => &signature::RSA_PKCS1_2048_8192_SHA512,
            _ => return false,
        };
        let (PublicKey::P256(bits) | PublicKey::P384(bits) | PublicKey::Rsa(bits)) = key;
        UnparsedPublicKey::new(algorithm, bits)
            .verify(self.signed, self.signature)
            .is_ok()
    }
}

fn extensions_of<'a>(optional: &[Der<'a>]) -> Read<Vec<(String, &'a [u8])>> {
    let mut found: Vec<(String, &'a [u8])> = Vec::new();
    for field in optional {
        if field.class != super::der::CONTEXT {
            return Err(Unread("A field of a certificate out of place"));
        }
        if field.tag != 3 {
            continue;
        }
        for extension in field.explicit(3)?.sequence()? {
            let parts = extension.sequence()?;
            let id = there(parts.first())?.identifier()?;
            let value = match parts.as_slice() {
                [_, value] => value,
                [_, critical, value] => {
                    critical.boolean()?;
                    value
                }
                _ => return Err(Unread("Not an extension")),
            };
            if found.iter().any(|(there, _)| *there == id) {
                return Err(Unread("An extension comes twice"));
            }
            found.push((id, value.octets()?));
        }
    }
    Ok(found)
}

/// A key a certificate is signed with, or an approval key: the kinds phones' keystores and their authorities make, each by
/// the bits its algorithm checks with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicKey<'a> {
    P256(&'a [u8]),
    P384(&'a [u8]),
    Rsa(&'a [u8]),
}

impl<'a> PublicKey<'a> {
    /// One from its SubjectPublicKeyInfo; none where it is of no kind taken here.
    pub fn read(spki: &'a [u8]) -> Option<Self> {
        let parts = element(spki).ok()?.sequence().ok()?;
        let [algorithm, bits] = parts.as_slice() else {
            return None;
        };
        let algorithm = algorithm.sequence().ok()?;
        let bits = bits.bits().ok()?;
        // An uncompressed point, as every keystore writes one.
        let point = |length: usize| bits.len() == length && bits[0] == 4;
        match algorithm.first()?.identifier().ok()?.as_str() {
            RSA_KEY => Some(Self::Rsa(bits)),
            EC_KEY => match algorithm.get(1)?.identifier().ok()?.as_str() {
                P_256 if algorithm.len() == 2 && point(65) => Some(Self::P256(bits)),
                P_384 if algorithm.len() == 2 && point(97) => Some(Self::P384(bits)),
                _ => None,
            },
            _ => None,
        }
    }
}
