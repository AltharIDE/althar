//! A device's key, as `@althar/transport-node`'s `https/pairing.ts` makes and uses one: Ed25519, its public half raw and
//! its private half PKCS#8 (version 1, as WebCrypto exports it: 48 bytes), both in unpadded base64url, so a key Electron's
//! Althar made and sealed opens and signs here the same. A signature is over the message's UTF-8, in base64url.
//!
//! Software credentials authenticate a connection; they never claim protected approval authority. Whoever holds a key
//! signs with it ([`Sign`]): the shell, which keeps keys sealed, hands a transport only something that signs.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};

use crate::ApiError;

/// PKCS#8 version 1's DER for an Ed25519 private key, before its 32-byte seed: what WebCrypto's `exportKey('pkcs8')` writes.
const PKCS8_V1_PREFIX: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

/// A device's key pair: the public half raw, the private half PKCS#8, both unpadded base64url.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceKey {
    pub public_key: String,
    pub private_key: String,
}

impl std::fmt::Debug for DeviceKey {
    /// Never the private half.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeviceKey")
            .field("public_key", &self.public_key)
            .finish_non_exhaustive()
    }
}

/// What signs a message as a device: with its key, wherever that is kept.
pub trait Sign {
    /// The message's signature, base64url, or why the key couldn't sign.
    fn sign(&self, message: &str) -> Result<String, Box<ApiError>>;
}

impl Sign for DeviceKey {
    fn sign(&self, message: &str) -> Result<String, Box<ApiError>> {
        sign(&self.private_key, message)
    }
}

impl<F: Fn(&str) -> Result<String, Box<ApiError>>> Sign for F {
    fn sign(&self, message: &str) -> Result<String, Box<ApiError>> {
        self(message)
    }
}

fn unsigned() -> Box<ApiError> {
    ApiError::new(
        "AuthenticationFailed",
        "This device key could not sign. Pair the device again.",
    )
}

fn invalid() -> Box<ApiError> {
    ApiError::new(
        "InvalidConnection",
        "Use a new pairing code from the host. This code is invalid or expired.",
    )
}

/// Whether text is a private key as a device keeps one: 48 bytes of PKCS#8, as 64 characters of base64url.
fn is_private(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The pair a private key is half of.
fn pair_of(private_key: &str) -> Option<Ed25519KeyPair> {
    if !is_private(private_key) {
        return None;
    }
    let mut bytes = URL_SAFE_NO_PAD.decode(private_key).ok()?;
    let pair = if bytes.len() == 48 && bytes[..16] == PKCS8_V1_PREFIX {
        Ed25519KeyPair::from_seed_unchecked(&bytes[16..]).ok()
    } else {
        None
    };
    bytes.fill(0);
    pair
}

impl DeviceKey {
    /// A new key, from the system's randomness.
    pub fn create() -> Result<DeviceKey, Box<ApiError>> {
        let mut seed = [0u8; 32];
        SystemRandom::new().fill(&mut seed).map_err(|_| invalid())?;
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|_| invalid())?;
        let mut pkcs8 = PKCS8_V1_PREFIX.to_vec();
        pkcs8.extend_from_slice(&seed);
        seed.fill(0);
        let key = DeviceKey {
            public_key: URL_SAFE_NO_PAD.encode(pair.public_key().as_ref()),
            private_key: URL_SAFE_NO_PAD.encode(&pkcs8),
        };
        pkcs8.fill(0);
        Ok(key)
    }

    /// Whether the two halves are of one key.
    pub fn matches(&self) -> bool {
        pair_of(&self.private_key).is_some_and(|pair| {
            URL_SAFE_NO_PAD.encode(pair.public_key().as_ref()) == self.public_key
        })
    }
}

/// Signs a message with a device's private key, as `signDeviceMessage` does: its signature in base64url.
pub fn sign(private_key: &str, message: &str) -> Result<String, Box<ApiError>> {
    let pair = pair_of(private_key).ok_or_else(unsigned)?;
    Ok(URL_SAFE_NO_PAD.encode(pair.sign(message.as_bytes()).as_ref()))
}

/// Whether a signature is a device's, by its public key: what a test, or a workspace, checks.
pub fn verify(public_key: &str, message: &str, signature: &str) -> bool {
    let (Ok(key), Ok(signature)) = (
        URL_SAFE_NO_PAD.decode(public_key),
        URL_SAFE_NO_PAD.decode(signature),
    ) else {
        return false;
    };
    UnparsedPublicKey::new(&ED25519, key)
        .verify(message.as_bytes(), &signature)
        .is_ok()
}

/// A workspace's challenge to a device (the contract's `ClientChallenge`), sent before the two agree on a version, so
/// its id keeps the key `homeId` a client of another release reads.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientChallenge {
    pub protocol: i64,
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub device_id: String,
    pub api_version: i64,
    pub nonce: String,
    pub expires_at: i64,
}

impl ClientChallenge {
    /// A challenge as the contract's schema takes one, or none: protocol 1, the ids' shapes, a version from 1, a nonce of
    /// 43 base64url characters and an expiry from 0.
    pub fn read(value: serde_json::Value) -> Option<ClientChallenge> {
        let challenge: ClientChallenge = serde_json::from_value(value).ok()?;
        let nonce = challenge.nonce.len() == 43
            && challenge
                .nonce
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        (challenge.protocol == 1
            && super::ssh::is_identity(&challenge.workspace_id, "home")
            && super::ssh::is_identity(&challenge.device_id, "dev")
            && challenge.api_version >= 1
            && nonce
            && challenge.expires_at >= 0)
            .then_some(challenge)
    }

    /// What a device signs to answer it (`clientChallengeMessage`): domain-separated and unambiguous, every field of it
    /// authenticated.
    pub fn message(&self) -> String {
        serde_json::json!([
            "althar.client.authentication",
            self.protocol,
            self.workspace_id,
            self.device_id,
            self.api_version,
            self.nonce,
            self.expires_at,
        ])
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_made_here_signs_and_its_public_half_verifies() {
        let key = DeviceKey::create().unwrap();
        assert_eq!(key.public_key.len(), 43);
        assert_eq!(key.private_key.len(), 64);
        assert!(key.matches());
        let signature = key.sign("althar").unwrap();
        assert_eq!(signature.len(), 86);
        assert!(verify(&key.public_key, "althar", &signature));
        assert!(!verify(&key.public_key, "another", &signature));
    }

    #[test]
    fn a_key_that_is_not_one_doesnt_sign() {
        assert!(sign("short", "message").is_err());
        assert!(sign(&"A".repeat(64), "message").is_err());
    }
}
