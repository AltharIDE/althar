//! Ed25519 keys and signatures as the protocol writes them, in unpadded base64url, and the random ids the relay
//! makes. Verification is `ring`'s; nothing here signs.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{ED25519, UnparsedPublicKey},
};

/// An Ed25519 public key.
pub type PublicKey = [u8; 32];
/// An Ed25519 signature.
pub type Signature = [u8; 64];

/// Unpadded base64url, strictly: no padding, no other alphabet, no stray bits in the last character.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// Unpadded base64url, as the protocol writes keys, signatures and the link proof.
pub fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// A 32-byte Ed25519 public key in unpadded base64url.
pub fn public_key(text: &str) -> Option<PublicKey> {
    decode(text)?.try_into().ok()
}

/// A 64-byte Ed25519 signature in unpadded base64url.
pub fn signature(text: &str) -> Option<Signature> {
    decode(text)?.try_into().ok()
}

/// Whether `signature` is `key`'s over exactly `message`.
pub fn verify(key: &PublicKey, message: &[u8], signature: &Signature) -> bool {
    UnparsedPublicKey::new(&ED25519, key)
        .verify(message, signature)
        .is_ok()
}

/// `prefix` and 32 lower-case hex digits of fresh randomness, the shape of every Althar id. `None` only when the
/// system's random source fails, which the caller treats as a fault of its own, never as a guess.
pub fn random_id(prefix: &str) -> Option<String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).ok()?;
    Some(format!("{prefix}{}", hex(&bytes)))
}

/// A number in `0..bound` from the system's random source, for jitter; 0 if the source fails.
pub fn random_below(bound: u64) -> u64 {
    let mut bytes = [0u8; 8];
    if bound == 0 || SystemRandom::new().fill(&mut bytes).is_err() {
        return 0;
    }
    u64::from_le_bytes(bytes) % bound
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0xf)]));
    }
    out
}

/// Whether `text` is `prefix` followed by exactly 32 lower-case hex digits.
pub fn is_id(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix).is_some_and(|rest| {
        rest.len() == 32
            && rest
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// Signs `message` with the key grown from `seed` (unpadded base64url, as vectors.json holds seeds): what Althar
/// Cloud and the home do, which the relay's own tests stand in for.
#[cfg(test)]
pub(crate) fn sign(seed: &str, message: &[u8]) -> Signature {
    let seed = decode(seed).unwrap_or_default();
    let Ok(pair) = ring::signature::Ed25519KeyPair::from_seed_unchecked(&seed) else {
        panic!("a 32-byte seed");
    };
    pair.sign(message).as_ref().try_into().unwrap_or([0; 64])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn vectors() -> Value {
        serde_json::from_str(include_str!("../testdata/vectors.json")).unwrap_or(Value::Null)
    }

    #[test]
    fn checks_the_vectors_link_proof() {
        let vectors = vectors();
        let key = public_key(
            vectors["keys"]["home"]["publicKey"]
                .as_str()
                .unwrap_or_default(),
        );
        let message = decode(
            vectors["linkProof"]["signingInput"]
                .as_str()
                .unwrap_or_default(),
        );
        let proof = signature(vectors["linkProof"]["proof"].as_str().unwrap_or_default());
        let (Some(key), Some(message), Some(proof)) = (key, message, proof) else {
            panic!("the vectors hold a key, a message and a proof");
        };
        assert!(message.starts_with(b"althar.relay-link.v1\n"));
        assert!(verify(&key, &message, &proof));
        let mut tampered = message.clone();
        if let Some(last) = tampered.last_mut() {
            *last ^= 1;
        }
        assert!(!verify(&key, &tampered, &proof));
    }

    #[test]
    fn decodes_only_unpadded_canonical_base64url() {
        assert_eq!(decode("AAEC"), Some(vec![0, 1, 2]));
        assert_eq!(decode("AQ"), Some(vec![1]));
        for text in ["AQ==", "AR", "A+/=", "A/", "A", "AAE C", "AAEC\n"] {
            assert_eq!(decode(text), None, "{text}");
        }
        assert_eq!(public_key(&encode(&[7; 31])), None);
        assert_eq!(public_key(&encode(&[7; 32])), Some([7; 32]));
        assert_eq!(signature(&encode(&[7; 65])), None);
    }

    #[test]
    fn makes_ids_of_the_althar_shape() {
        let id = random_id("lnk_").unwrap_or_default();
        assert!(is_id(&id, "lnk_"), "{id}");
        assert_ne!(random_id("lnk_"), random_id("lnk_"));
        assert!(!is_id("lnk_0123456789ABCDEF0123456789abcdef", "lnk_"));
        assert!(!is_id("lnk_0123456789abcdef0123456789abcde", "lnk_"));
        assert!(!is_id("rk_0123456789abcdef0123456789abcdef", "lnk_"));
        assert!(random_below(10) < 10);
        assert_eq!(random_below(0), 0);
        assert_eq!(hex(&[0, 0xab, 0xff]), "00abff");
    }
}
