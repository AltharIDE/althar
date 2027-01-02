//! What a security key proves in a browser (WebAuthn), as `@simplewebauthn/server` checks it for the TypeScript: that it holds
//! the key a device's decisions are confirmed with, for one challenge, at this workspace's address, its owner verified
//! ([`confirmed`]); and a new key of one, for an administrator to install ([`registered`]).
//!
//! A few things that library takes are refused here, none of which a key registered on the workspace's page has or is asked for:
//! an attestation signed by a maker's certificate (the page asks for none), a P-521 or an RSA key shorter than 2,048 bits, an
//! elliptic key's signature over SHA-512, and a signature or a text said in more than one way.
//!
//! No key is refused at registration for how it is attested: asked for none, a browser gives one of two, both taken. It
//! replaces whatever the key said of itself with `none`, its statement empty, unless the key signed for itself alone, which
//! names no maker: that `packed` statement, with no certificate, it may pass on as it is (WebAuthn, "Create a new credential",
//! where the attestation asked for is `none`). Any other format would be a browser's that doesn't do as it was asked.

use ring::digest::{SHA256, digest};
use ring::signature::{self, RsaParameters, RsaPublicKeyComponents, UnparsedPublicKey};
use serde_json::Value;

use super::super::attestation::LENIENT;
use super::super::attestation::cbor::{Cbor, first, first_as_said};
use crate::encoded::{base64url, bytes};
use base64::Engine;

/// The algorithms a new key may have, by COSE's numbers: ES256, EdDSA and RS256.
pub(super) const ALGORITHMS: [i64; 3] = [-7, -8, -257];

/// What a proof must be for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Expected<'a> {
    pub challenge: &'a str,
    /// The workspace's own address, whole, and its name alone.
    pub origin: &'a str,
    pub name: &'a str,
}

/// Text of base64url's own letters, at least one and at most `most`.
pub(super) fn letters(value: Option<&Value>, most: usize) -> Option<&str> {
    let is_one = |one: u8| one.is_ascii_alphanumeric() || matches!(one, b'-' | b'_');
    let text = value?.as_str()?;
    let fits = !text.is_empty() && text.len() <= most && text.bytes().all(is_one);
    fits.then_some(text)
}

/// A credential's id, where it is one.
pub(super) fn credential_id(value: Option<&Value>) -> Option<&str> {
    letters(value, 1368)
}

fn lenient(text: &str) -> Option<Vec<u8>> {
    LENIENT.decode(text).ok()
}

/// Whether JavaScript takes a value as true.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(is) => *is,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// What the browser says was signed, where it says what is expected: this ceremony, this challenge, at this address, in no
/// other page's frame. Its bytes, which the signature is over a digest of.
fn client_data(
    encoded: &str,
    ceremony: &str,
    bindings: [&str; 3],
    expected: Expected<'_>,
) -> Option<Vec<u8>> {
    let read = bytes(encoded)?;
    let text = std::str::from_utf8(&read).ok()?;
    let data: Value = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()?;
    let data = data.as_object()?;
    let is = |name: &str, value: &str| data.get(name).and_then(Value::as_str) == Some(value);
    let framed = data.contains_key("topOrigin")
        || (data.get("crossOrigin")).is_some_and(|crossed| *crossed != Value::Bool(false));
    let bound = match data.get("tokenBinding").filter(|binding| truthy(binding)) {
        None => true,
        Some(binding) => {
            let status = binding.get("status").and_then(Value::as_str);
            status.is_some_and(|status| bindings.contains(&status))
        }
    };
    let expected = is("type", ceremony)
        && is("challenge", expected.challenge)
        && is("origin", expected.origin);
    (expected && bound && !framed).then_some(read)
}

/// What an authenticator says of itself and of the key it used.
struct Said<'a> {
    counter: u32,
    /// The key it made, as it registers one: its id, and its bytes as COSE has them.
    made: Option<(&'a [u8], &'a [u8], Cbor<'a>)>,
}

const PRESENT: u8 = 1;
const VERIFIED: u8 = 1 << 2;
const COPIES: u8 = (1 << 3) | (1 << 4);
const HAS_KEY: u8 = 1 << 6;
const HAS_MORE: u8 = 1 << 7;

/// Reads it, where it is this workspace's, its owner was there and verified, and its key can't be copied off it.
fn authenticator<'a>(data: &'a [u8], name: &str) -> Option<Said<'a>> {
    let (hash, rest) = data.split_first_chunk::<32>()?;
    let (&[flags], rest) = rest.split_first_chunk::<1>()?;
    let (counter, mut rest) = rest.split_first_chunk::<4>()?;
    let its = digest(&SHA256, name.as_bytes()).as_ref() == hash;
    let has = |all: u8| flags & all == all;
    if !(its && has(PRESENT | VERIFIED)) || flags & COPIES != 0 {
        return None;
    }
    let mut made = None;
    if has(HAS_KEY) {
        let (_, after) = rest.split_first_chunk::<16>()?;
        let (length, after) = after.split_first_chunk::<2>()?;
        let (id, after) = after.split_at_checked(u16::from_be_bytes(*length).into())?;
        let (key, said, after) = first_as_said(after).ok()?;
        made = Some((id, said, key));
        rest = after;
    }
    if has(HAS_MORE) {
        rest = first_as_said(rest).ok()?.2;
    }
    rest.is_empty().then_some(Said {
        counter: u32::from_be_bytes(*counter),
        made,
    })
}

fn blob<'a>(key: &'a Cbor<'a>, part: i64) -> Option<&'a [u8]> {
    match key.part(part)? {
        Cbor::Bytes(bytes) if !bytes.is_empty() => Some(bytes),
        _ => None,
    }
}

fn number(key: &Cbor<'_>, part: i64) -> Option<i64> {
    match key.part(part)? {
        Cbor::Number(number) => Some(*number),
        _ => None,
    }
}

/// The bits of the digest an algorithm signs, by COSE's number for it; none for one that isn't known here.
fn digest_of(algorithm: i64) -> Option<u32> {
    match algorithm {
        -7 | -37 | -257 => Some(256),
        -35 | -38 | -258 => Some(384),
        -8 | -36 | -39 | -259 => Some(512),
        _ => None,
    }
}

/// Whether `key`, as COSE has it, signed `message`, over the digest its algorithm has or the one `said` to have been used.
fn signed(key: &Cbor<'_>, said: Option<i64>, message: &[u8], signature: &[u8]) -> Option<bool> {
    let algorithm = number(key, 3)?;
    let bits = digest_of(said.unwrap_or(algorithm))?;
    let verified = match number(key, 1)? {
        1 if number(key, -1)? == 6 => {
            UnparsedPublicKey::new(&signature::ED25519, blob(key, -2)?).verify(message, signature)
        }
        2 => {
            let (by, length): (&signature::EcdsaVerificationAlgorithm, usize) =
                match (number(key, -1)?, bits) {
                    (1, 256) => (&signature::ECDSA_P256_SHA256_ASN1, 32),
                    (1, 384) => (&signature::ECDSA_P256_SHA384_ASN1, 32),
                    (2, 256) => (&signature::ECDSA_P384_SHA256_ASN1, 48),
                    (2, 384) => (&signature::ECDSA_P384_SHA384_ASN1, 48),
                    _ => return None,
                };
            let (x, y) = (blob(key, -2)?, blob(key, -3)?);
            if x.len() != length || y.len() != length {
                return None;
            }
            let point = [&[4], x, y].concat();
            UnparsedPublicKey::new(by, point).verify(message, signature)
        }
        3 => {
            let by: &RsaParameters = match (algorithm, bits) {
                (-259..=-257, 256) => &signature::RSA_PKCS1_2048_8192_SHA256,
                (-259..=-257, 384) => &signature::RSA_PKCS1_2048_8192_SHA384,
                (-259..=-257, 512) => &signature::RSA_PKCS1_2048_8192_SHA512,
                (-39..=-37, 256) => &signature::RSA_PSS_2048_8192_SHA256,
                (-39..=-37, 384) => &signature::RSA_PSS_2048_8192_SHA384,
                (-39..=-37, 512) => &signature::RSA_PSS_2048_8192_SHA512,
                _ => return None,
            };
            let whole = |part| {
                let bytes = blob(key, part)?;
                let from = bytes.iter().position(|byte| *byte != 0)?;
                bytes.get(from..)
            };
            let (n, e) = (whole(-1)?, whole(-2)?);
            RsaPublicKeyComponents { n, e }.verify(by, message, signature)
        }
        _ => return None,
    };
    Some(verified.is_ok())
}

/// What is signed: what the authenticator says, then a digest of what the browser says.
fn signed_over(authenticator: &[u8], client: &[u8]) -> Vec<u8> {
    [authenticator, digest(&SHA256, client).as_ref()].concat()
}

/// A key a decision is confirmed with.
#[derive(Clone, Copy, Debug)]
pub(super) struct Key<'a> {
    pub id: &'a str,
    /// Its public key, as COSE has it.
    pub public_key: &'a [u8],
    /// How many times it said it was used, when it last was.
    pub counter: u32,
}

/// Whether a proof is the key's, for what is expected: how many times it has been used by its own count, which may never
/// stand still once it counts. None where it proves nothing.
pub(super) fn confirmed(proof: &Value, key: Key<'_>, expected: Expected<'_>) -> Option<u32> {
    let id = credential_id(proof.get("id"))?;
    let raw_id = credential_id(proof.get("rawId"))?;
    if id != key.id || raw_id != id || proof.get("type")?.as_str()? != "public-key" {
        return None;
    }
    let said = proof.get("response")?;
    let part = |name: &str, most| letters(said.get(name), most);
    if said.get("userHandle").is_some() {
        part("userHandle", 128)?;
    }
    let client = part("clientDataJSON", 4096)?;
    let data = lenient(part("authenticatorData", 1024)?)?;
    let signature = lenient(part("signature", 1024)?)?;
    let bindings = ["present", "supported", "notSupported"];
    let client = client_data(client, "webauthn.get", bindings, expected)?;
    let counter = authenticator(&data, expected.name)?.counter;
    if (counter > 0 || key.counter > 0) && counter <= key.counter {
        return None;
    }
    let (public_key, _) = first(key.public_key).ok()?;
    signed(&public_key, None, &signed_over(&data, &client), &signature)?.then_some(counter)
}

/// A new key's id and its public key as COSE has it, each as base64url.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Registered {
    pub id: String,
    pub public_key: String,
}

/// The key a browser registered, where the proof is of one, for what is expected.
pub(super) fn registered(proof: &Value, expected: Expected<'_>) -> Option<Registered> {
    let id = credential_id(proof.get("id"))?;
    let raw_id = credential_id(proof.get("rawId"))?;
    if raw_id != id || proof.get("type")?.as_str()? != "public-key" {
        return None;
    }
    let said = proof.get("response")?;
    let client = letters(said.get("clientDataJSON"), 4096)?;
    let object = lenient(letters(said.get("attestationObject"), 8192)?)?;
    let bindings = ["present", "supported", "not-supported"];
    let client = client_data(client, "webauthn.create", bindings, expected)?;
    let (object, _) = first(&object).ok()?;
    let at = |name: &str| object.at(name).ok().flatten();
    let Some(Cbor::Bytes(data)) = at("authData") else {
        return None;
    };
    let (id, public_key, key) = authenticator(data, expected.name)?.made?;
    if !ALGORITHMS.contains(&number(&key, 3)?) {
        return None;
    }
    let (Some(Cbor::Text(format)), Some(Cbor::Map(statement))) = (at("fmt"), at("attStmt")) else {
        return None;
    };
    let vouched = match *format {
        "none" => statement.is_empty(),
        // By itself alone, as some keys do though they are asked for nothing.
        "packed" => {
            let statement = Cbor::Map(statement.clone());
            let of = |name: &str| statement.at(name).ok().flatten();
            let Some(Cbor::Bytes(signature)) = of("sig") else {
                return None;
            };
            let Some(Cbor::Number(by)) = of("alg") else {
                return None;
            };
            of("x5c").is_none() && signed(&key, Some(*by), &signed_over(data, &client), signature)?
        }
        _ => false,
    };
    vouched.then(|| Registered {
        id: base64url(id),
        public_key: base64url(public_key),
    })
}
