//! Ed25519 keys and signatures as the protocol writes them, in unpadded base64url, and the random ids the relay
//! makes. Nothing here signs.
//!
//! Verification is strict, as `verify_strict` in ed25519-dalek is: a key must decode to a point outside the curve's
//! small subgroup (checked when it is read, so a [`PublicKey`] can't hold one), and a signature's `R` likewise, with
//! `S` below the group's order. Only then does `ring` check the equation. Without the first check, anyone could
//! sign anything under a small-order key: the identity key, with `R` the identity and `S` zero, verifies every
//! message.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{ED25519, UnparsedPublicKey},
};

use crate::edwards::{Point, canonical_scalar};

/// An Ed25519 public key that decodes to a point outside the small subgroup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    /// The key in `bytes`, unless they aren't a point (RFC 8032 §5.1.3) or are one of small order.
    pub fn from_bytes(bytes: [u8; 32]) -> Option<Self> {
        let point = Point::decode(&bytes)?;
        (!point.has_small_order()).then_some(Self(bytes))
    }

    /// The key's 32 bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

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

/// An Ed25519 public key in unpadded base64url: 32 bytes that make a key [`PublicKey::from_bytes`] accepts.
pub fn public_key(text: &str) -> Option<PublicKey> {
    PublicKey::from_bytes(decode(text)?.try_into().ok()?)
}

/// A 64-byte Ed25519 signature in unpadded base64url.
pub fn signature(text: &str) -> Option<Signature> {
    decode(text)?.try_into().ok()
}

/// Whether `signature` is `key`'s over exactly `message`, strictly: `S` below the group's order, `R` a point
/// outside the small subgroup, then the equation.
pub fn verify(key: &PublicKey, message: &[u8], signature: &Signature) -> bool {
    let mut r = [0u8; 32];
    let mut s = [0u8; 32];
    r.copy_from_slice(&signature[..32]);
    s.copy_from_slice(&signature[32..]);
    if !canonical_scalar(&s) || Point::decode(&r).is_none_or(|point| point.has_small_order()) {
        return false;
    }
    UnparsedPublicKey::new(&ED25519, key.as_bytes())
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
    use crate::edwards::tests::{BASE, small_order_points};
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
        assert_eq!(public_key(&encode(&BASE[..31])), None);
        assert_eq!(
            public_key(&encode(&BASE)).map(|key| *key.as_bytes()),
            Some(BASE)
        );
        assert_eq!(signature(&encode(&[7; 65])), None);
    }

    #[test]
    fn refuses_every_key_of_small_order() {
        for point in small_order_points() {
            assert_eq!(PublicKey::from_bytes(point), None, "{point:02x?}");
            assert_eq!(public_key(&encode(&point)), None);
        }
        // Not a point at all.
        let mut off = BASE;
        off[0] ^= 1;
        let decodes = PublicKey::from_bytes(off).is_some();
        assert_eq!(decodes, crate::edwards::Point::decode(&off).is_some());
    }

    #[test]
    fn refuses_a_forged_proof_under_the_identity_key() {
        // R = the identity, S = 0: [S]B = R + [k]A holds for any message when A is the identity.
        let mut identity = [0u8; 32];
        identity[0] = 1;
        let mut forged = [0u8; 64];
        forged[0] = 1;
        let message = b"althar.relay-link.v1\nany exporter value at all";
        // ring alone accepts it: this is what the checks above guard against.
        let ring_alone = UnparsedPublicKey::new(&ED25519, &identity).verify(message, &forged);
        assert!(ring_alone.is_ok());
        assert_eq!(public_key(&encode(&identity)), None);
        // Even handed a small-order R under a real key, verification refuses before the equation.
        let Some(real) = public_key(&encode(&BASE)) else {
            panic!("the base point is a key");
        };
        assert!(!verify(&real, message, &forged));
    }

    #[test]
    fn refuses_a_signature_whose_s_is_not_below_the_order() {
        let vectors = vectors();
        let seed = vectors["keys"]["home"]["seed"].as_str().unwrap_or_default();
        let Some(key) = public_key(
            vectors["keys"]["home"]["publicKey"]
                .as_str()
                .unwrap_or_default(),
        ) else {
            panic!("the vectors' home key");
        };
        let message = b"a message";
        let good = sign(seed, message);
        assert!(verify(&key, message, &good));
        // S + ℓ verifies in a lax verifier that reduces S; a strict one refuses it.
        let mut malleated = good;
        let mut carry = 0u16;
        for index in 0..32 {
            let sum =
                u16::from(malleated[32 + index]) + u16::from(crate::edwards::ORDER[index]) + carry;
            malleated[32 + index] = sum as u8;
            carry = sum >> 8;
        }
        assert_eq!(carry, 0);
        assert!(!verify(&key, message, &malleated));
    }

    /// `value` (little-endian, any length) reduced mod ℓ, bit by bit.
    fn mod_order(value: &[u8]) -> [u64; 4] {
        let order = {
            let mut limbs = [0u64; 4];
            for (index, limb) in limbs.iter_mut().enumerate() {
                let mut word = [0u8; 8];
                word.copy_from_slice(&crate::edwards::ORDER[index * 8..index * 8 + 8]);
                *limb = u64::from_le_bytes(word);
            }
            limbs
        };
        let at_least = |a: &[u64; 4]| {
            (0..4)
                .rev()
                .find(|&i| a[i] != order[i])
                .is_none_or(|i| a[i] > order[i])
        };
        let subtract = |a: &mut [u64; 4]| {
            let mut borrow = false;
            for index in 0..4 {
                let (difference, first) = a[index].overflowing_sub(order[index]);
                let (difference, second) = difference.overflowing_sub(u64::from(borrow));
                a[index] = difference;
                borrow = first || second;
            }
        };
        let mut result = [0u64; 4];
        for bit in (0..value.len() * 8).rev() {
            // ℓ < 2^253, so doubling a value below it can't overflow four limbs.
            let mut carry = (value[bit / 8] >> (bit % 8)) & 1 == 1;
            for limb in &mut result {
                let next = *limb >> 63 == 1;
                *limb = (*limb << 1) | u64::from(carry);
                carry = next;
            }
            if at_least(&result) {
                subtract(&mut result);
            }
        }
        result
    }

    /// `value` mod ℓ, as 32 little-endian bytes.
    fn reduce(value: &[u8]) -> [u8; 32] {
        let mut bytes = [0u8; 32];
        for (index, limb) in mod_order(value).iter().enumerate() {
            bytes[index * 8..index * 8 + 8].copy_from_slice(&limb.to_le_bytes());
        }
        bytes
    }

    /// `a * b mod ℓ`, by doubling and adding over `b`'s bits.
    fn multiply_mod_order(a: &[u8], b: &[u8]) -> [u8; 32] {
        let a = reduce(a);
        let mut product = [0u8; 32];
        for bit in (0..b.len() * 8).rev() {
            let mut doubled = [0u8; 33];
            let mut carry = 0u8;
            for index in 0..32 {
                doubled[index] = (product[index] << 1) | carry;
                carry = product[index] >> 7;
            }
            doubled[32] = carry;
            product = reduce(&doubled);
            if (b[bit / 8] >> (bit % 8)) & 1 == 1 {
                let mut sum = [0u8; 33];
                let mut carry = 0u16;
                for index in 0..32 {
                    let total = u16::from(product[index]) + u16::from(a[index]) + carry;
                    sum[index] = total as u8;
                    carry = total >> 8;
                }
                sum[32] = carry as u8;
                product = reduce(&sum);
            }
        }
        product
    }

    #[test]
    fn refuses_a_valid_equation_with_a_small_order_r() {
        // With the private key, R = the identity and S = k·a satisfy [S]B = R + [k]A for any message: a
        // cofactorless verifier such as ring accepts it, a strict one refuses R.
        use ring::digest::{SHA512, digest};
        let vectors = vectors();
        let seed = decode(vectors["keys"]["home"]["seed"].as_str().unwrap_or_default())
            .unwrap_or_default();
        let Some(key) = public_key(
            vectors["keys"]["home"]["publicKey"]
                .as_str()
                .unwrap_or_default(),
        ) else {
            panic!("the vectors' home key");
        };
        let mut scalar = [0u8; 32];
        scalar.copy_from_slice(&digest(&SHA512, &seed).as_ref()[..32]);
        scalar[0] &= 248;
        scalar[31] &= 127;
        scalar[31] |= 64;
        let mut identity = [0u8; 32];
        identity[0] = 1;
        let message = b"signed by the key holder, with a small-order R";
        let challenge = digest(&SHA512, &[&identity[..], key.as_bytes(), message].concat());
        let s = multiply_mod_order(challenge.as_ref(), &scalar);
        let mut signature = [0u8; 64];
        signature[..32].copy_from_slice(&identity);
        signature[32..].copy_from_slice(&s);
        let ring_alone =
            UnparsedPublicKey::new(&ED25519, key.as_bytes()).verify(message, &signature);
        assert!(ring_alone.is_ok(), "the equation holds");
        assert!(!verify(&key, message, &signature));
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
