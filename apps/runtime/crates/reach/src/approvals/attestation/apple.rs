//! Apple's App Attest attestation of the app that enrolls an approval key on an iPhone (packages/runtime/src/api/clients/
//! appAttest.ts), checked as Apple's "Validating apps that connect to your server" says: the attestation object's
//! certificates to Apple's App Attestation root, its nonce over what the app was asked to attest, the App Attest key's id,
//! Althar's App ID, a counter at zero, and whether it was made by a build from the App Store or a development one.
//!
//! What it proves is narrower than Android's chain: that a genuine copy of Althar's app, on a genuine Apple device, asked for
//! this enrollment and named this approval key. App Attest's key is its own, not the approval key, and iOS attests nothing of
//! a Secure Enclave key's storage or access control: that the approval key is in the Secure Enclave, and what unlocks it, is
//! the app's word.

use ring::digest::{Context, SHA256};

use super::Refused;
use super::cbor::{Cbor, bytes, read as cbor};
use super::der::{self, Read, Unread, there};
use super::x509::{Certificate, PublicKey};

/// Apple's App Attestation Root CA, pinned: from https://www.apple.com/certificateauthority/Apple_App_Attestation_Root_CA.pem,
/// read on 20 Dec 2026; P-384, valid from 2020 to 2045.
pub const APPLE_ROOT: &[u8] = include_bytes!("roots/apple-app-attest.der");

/// The credential certificate's extension that holds the attestation's nonce.
const NONCE: &str = "1.2.840.113635.100.8.2";
/// Who made the attestation: App Attest in production, padded to 16 bytes, or in development.
const PRODUCTION: &[u8] = b"appattest\0\0\0\0\0\0\0";
const DEVELOPMENT: &[u8] = b"appattestdevelop";

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Context::new(&SHA256);
    for part in parts {
        hash.update(part);
    }
    let mut digest = [0; 32];
    digest.copy_from_slice(hash.finish().as_ref());
    digest
}

/// What the app has App Attest attest over when it enrolls an approval key, its client data hash: SHA-256 of the key's
/// SubjectPublicKeyInfo and then the enrollment's nonce, its bytes. So the attestation names this key and this enrollment.
pub fn client_data(public_key: &[u8], nonce: &[u8]) -> [u8; 32] {
    sha256(&[public_key, nonce])
}

/// What the workspace expects: Althar's App ID, whether a development build's is taken, and the root, its DER.
#[derive(Clone, Debug)]
pub struct Expected {
    pub app_id: String,
    pub development: bool,
    pub root: Vec<u8>,
}

/// What an attestation proved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attested {
    pub environment: &'static str,
    /// The credential certificate's serial number.
    pub serial: String,
}

/// Checks an App Attest attestation (`object`, the CBOR the app was given) of the App Attest key `key_id` over
/// `client_data_hash`: whose it is, or why it isn't taken.
pub fn verify(
    key_id: &[u8],
    object: &[u8],
    client_data_hash: &[u8; 32],
    now: i64,
    expected: &Expected,
) -> Result<Attested, Refused> {
    let invalid = |because| Err(Refused::invalid(because));
    let object = cbor(object)?;
    if object.at("fmt")? != Some(&Cbor::Text("apple-appattest")) {
        return invalid("Not an App Attest attestation");
    }
    let statement = object.at("attStmt")?.ok_or(Unread("Not a map"))?;
    let x5c = match statement.at("x5c")? {
        Some(Cbor::List(x5c)) if (2..=4).contains(&x5c.len()) => x5c,
        _ => return invalid("No certificates"),
    };
    let auth_data = bytes(object.at("authData")?)?;
    // 1. The credential certificate, signed by each next one, the last by Apple's root; each in its dates.
    let chain = x5c.iter().map(|one| Certificate::read(bytes(Some(one))?));
    let certificates = chain
        .chain([Certificate::read(&expected.root)])
        .collect::<Read<Vec<_>>>()?;
    for (at, certificate) in certificates.iter().enumerate() {
        let issuer = certificates.get(at + 1).unwrap_or(certificate);
        let issuer = PublicKey::read(issuer.public_key);
        if !issuer.is_some_and(|issuer| certificate.signed_with(&issuer)) {
            return invalid("The chain is broken");
        }
        if !(certificate.not_before..=certificate.not_after).contains(&now) {
            return invalid("A certificate of the chain is out of its dates");
        }
    }
    let credential = &certificates[0];
    // 2–4. Its nonce is SHA-256 of the authenticator data and then the client data hash.
    let extension = credential.extension(NONCE)?;
    let held = extension.map(|held| held.sequence()).transpose()?;
    let tagged = match held.as_deref() {
        Some([tagged]) if tagged.class == der::CONTEXT && tagged.tag == 1 => tagged,
        _ => return invalid("No nonce"),
    };
    let nonce = there(tagged.children()?.first())?.octets()?;
    if nonce != sha256(&[auth_data, client_data_hash]) {
        return invalid("The nonce is another attestation’s");
    }
    // 5. The key's id is SHA-256 of the credential's public key, its EC point.
    if sha256(&[credential.key_bits]) != key_id {
        return invalid("The attestation is of another key");
    }
    // The authenticator data: the App ID's hash, flags, a counter, who made it, and the key's id.
    let Some((said, id)) = auth_data.split_at_checked(55) else {
        return invalid("The authenticator data is too short");
    };
    // 6. Althar's App ID.
    if said[..32] != sha256(&[expected.app_id.as_bytes()]) {
        return invalid("Another app");
    }
    // 7. A new key's counter is zero.
    if said[33..37] != [0; 4] {
        return invalid("The key has been used");
    }
    // 8. Made by App Attest in production, or in development where the workspace runs as development.
    let environment = match &said[37..53] {
        PRODUCTION => "production",
        DEVELOPMENT if !expected.development => return Err(Refused::weak("A development build")),
        DEVELOPMENT => "development",
        _ => return invalid("Not made by App Attest"),
    };
    // 9. The credential's id is the key's.
    let length = usize::from(u16::from_be_bytes([said[53], said[54]]));
    if id.get(..length) != Some(key_id) {
        return invalid("The credential is another key’s");
    }
    Ok(Attested {
        environment,
        serial: credential.serial.clone(),
    })
}
