//! This computer's device key at Althar Cloud: an Ed25519 key whose private half never leaves this computer, kept as a secret the
//! way Node writes one (PKCS #8, in base64url), so either runtime signs in by it.

use althar_rt_store::artifacts::handed::decoded;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{Ed25519KeyPair, KeyPair};

/// What comes before the 32 bytes of an Ed25519 private key in PKCS #8, version 1 (RFC 8410, 10.3), as Node exports it.
const PKCS8: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

/// The key, which nothing prints.
pub(super) struct DeviceKey(Ed25519KeyPair);

impl DeviceKey {
    /// A new one, and how it is kept; none where the system gives no randomness.
    pub fn made() -> Option<(Self, String)> {
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).ok()?;
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).ok()?;
        let whole = [PKCS8.as_slice(), &seed].concat();
        Some((Self(pair), URL_SAFE_NO_PAD.encode(whole)))
    }

    /// The one kept; none where it can't be read as one.
    pub fn read(kept: &str) -> Option<Self> {
        let pair = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&decoded(kept)).ok()?;
        Some(Self(pair))
    }

    /// Its public half, as the cloud knows this computer by.
    pub fn public(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0.public_key())
    }

    fn signed(&self, message: &str) -> String {
        URL_SAFE_NO_PAD.encode(self.0.sign(message.as_bytes()))
    }

    /// Its signature to poll by: over the cloud's domain for it first, so the device's code alone gives nothing.
    pub fn polls(&self, device_code: &str) -> String {
        self.signed(&format!("althar.cloud.device.v1\n{device_code}"))
    }

    /// Its signature to renew a session by, the same way.
    pub fn renews(&self, refresh_token: &str) -> String {
        self.signed(&format!("althar.cloud.refresh.v1\n{refresh_token}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Node's `createPrivateKey` and `sign` say of the same key (`apps/runtime/compare/cloudKey.test.ts`).
    #[test]
    fn signs_as_node_does_and_is_kept_as_node_keeps_it() {
        let vectors = include_str!("../../tests/vectors/cloudKey.json");
        let vectors: Vec<serde_json::Value> = serde_json::from_str(vectors).unwrap();
        assert!(!vectors.is_empty());
        for vector in vectors {
            let (given, said) = (&vector["input"], &vector["output"]);
            let kept = given["kept"].as_str().unwrap();
            let key = DeviceKey::read(kept).unwrap();
            assert_eq!(said["public"], key.public());
            assert_eq!(said["polls"], key.polls(given["code"].as_str().unwrap()));
            assert_eq!(said["renews"], key.renews(given["token"].as_str().unwrap()));
            assert_eq!(&decoded(kept)[..16], PKCS8);
        }
        let (made, kept) = DeviceKey::made().unwrap();
        assert_eq!(DeviceKey::read(&kept).unwrap().public(), made.public());
        assert!(DeviceKey::read("made-up-for-a-test").is_none());
    }
}
