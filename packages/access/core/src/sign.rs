//! The cloud signs each access list with an Ed25519 key; a home verifies it with the public keys it was given at
//! enrolment, by key id, so a key can be rotated with the old one still accepted for a while. The signature covers a
//! canonical encoding of the list (`canonical.rs`) after a domain, so the same list always signs to the same bytes and
//! no other signed thing reads as a list.

use base64::Engine;
use base64::alphabet::URL_SAFE;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::Serialize;
use serde_json::Value;

use crate::canonical::canonical;
use crate::catalog::CATALOG_VERSION;
use crate::decode::{Decoded, field, inner, is_id, made_of, malformed, object, string};
use crate::list::{AccessList, decode_list};
use crate::time;

const DOMAIN: &str = "althar.access-list.v1\n";

/// Unpadded base64url, as keys and signatures travel. Reading, it takes what Node takes: padding or none, and stray
/// bits after the last byte.
const BASE64URL: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new()
        .with_encode_padding(false)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedAccessList {
    pub key_id: String,
    /// Unpadded base64url Ed25519 signature over the domain and `canonical(list)`.
    pub signature: String,
    pub list: AccessList,
}

/// A signing key as its raw 32 bytes, unpadded base64url, with the public key it makes.
pub struct Key<'a> {
    pub id: &'a str,
    pub private_key: &'a str,
    pub public_key: &'a str,
}

fn signing_input(list: &AccessList) -> Vec<u8> {
    // An access list is plain data: it always becomes a JSON value.
    let value = serde_json::to_value(list).unwrap_or(Value::Null);
    [DOMAIN.as_bytes(), canonical(&value).as_bytes()].concat()
}

fn raw32(text: &str) -> Option<[u8; 32]> {
    BASE64URL.decode(text).ok()?.try_into().ok()
}

/// Why a key can't sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadKey {
    /// Not `key_` and 32 lowercase hex digits.
    Id,
    /// Not 32 bytes of unpadded base64url.
    Private,
    /// Not the public half of the private key: a key configured wrong signs nothing.
    Public,
}

pub fn sign(list: AccessList, key: &Key) -> Result<SignedAccessList, BadKey> {
    if !is_id(key.id, "key") {
        return Err(BadKey::Id);
    }
    let signing = SigningKey::from_bytes(&raw32(key.private_key).ok_or(BadKey::Private)?);
    if raw32(key.public_key) != Some(signing.verifying_key().to_bytes()) {
        return Err(BadKey::Public);
    }
    let signature = signing.sign(&signing_input(&list));
    Ok(SignedAccessList {
        key_id: key.id.to_owned(),
        signature: BASE64URL.encode(signature.to_bytes()),
        list,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListRefusal {
    Malformed,
    UnknownKey,
    BadSignature,
    OtherHome,
    OtherOrganization,
    Older,
    Expired,
    NewerCatalog,
}

/// What the home expects of a list before it keeps it.
pub struct Expected<'a> {
    pub home: &'a str,
    /// The organization this home serves, once it has one; a first list may set it.
    pub organization: Option<&'a str>,
    /// The revision of the list the home holds now, if any. A list must be newer to replace it.
    pub revision: Option<f64>,
    /// Trusted public keys by id.
    pub keys: &'a [(String, String)],
    /// Milliseconds since the epoch.
    pub now: f64,
}

pub fn decode_signed(value: &Value, at: &str) -> Decoded<SignedAccessList> {
    let map = object(value, at)?;
    let key_id = string(field(map, "keyId", at)?, &inner(at, "keyId"))?;
    if !is_id(&key_id, "key") {
        return malformed(&inner(at, "keyId"), "not a key id");
    }
    let base64url = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    Ok(SignedAccessList {
        key_id,
        signature: made_of(
            field(map, "signature", at)?,
            &inner(at, "signature"),
            86,
            86,
            base64url,
        )?,
        list: decode_list(field(map, "list", at)?, &inner(at, "list"))?,
    })
}

/// What a home runs before keeping a list: the signature, then that it is for this home, newer, unexpired and readable.
pub fn verify(input: &Value, expected: &Expected) -> Result<AccessList, ListRefusal> {
    let signed = decode_signed(input, "").map_err(|_| ListRefusal::Malformed)?;
    // The last of a key id named twice, as a Map made from them keeps.
    let key = expected
        .keys
        .iter()
        .rev()
        .find(|(id, _)| *id == signed.key_id)
        .ok_or(ListRefusal::UnknownKey)?;
    let verifying = raw32(&key.1).and_then(|raw| VerifyingKey::from_bytes(&raw).ok());
    let signature = BASE64URL
        .decode(&signed.signature)
        .ok()
        .and_then(|raw| Signature::from_slice(&raw).ok());
    let valid = match (verifying, signature) {
        (Some(verifying), Some(signature)) => verifying
            .verify_strict(&signing_input(&signed.list), &signature)
            .is_ok(),
        _ => false,
    };
    if !valid {
        return Err(ListRefusal::BadSignature);
    }
    let list = signed.list;
    if list.home != expected.home {
        return Err(ListRefusal::OtherHome);
    }
    if expected
        .organization
        .is_some_and(|organization| list.organization != organization)
    {
        return Err(ListRefusal::OtherOrganization);
    }
    if expected
        .revision
        .is_some_and(|revision| list.revision as f64 <= revision)
    {
        return Err(ListRefusal::Older);
    }
    if time::parse(&list.expires_at).is_none_or(|at| at as f64 <= expected.now) {
        return Err(ListRefusal::Expired);
    }
    if list.catalog as u64 > CATALOG_VERSION {
        return Err(ListRefusal::NewerCatalog);
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::list::fixtures::{id, northbank};

    /// The key RFC 8032 signs its first test vector with.
    const PRIVATE: &str = "nWGxne_9WmC6hEr0kuwsxERJxWl7MmkZcDusAxyuf2A";
    const PUBLIC: &str = "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo";

    fn key_id() -> String {
        id("key", 1)
    }

    fn signed() -> SignedAccessList {
        let id = key_id();
        sign(
            decode_list(&northbank(), "").unwrap(),
            &Key {
                id: &id,
                private_key: PRIVATE,
                public_key: PUBLIC,
            },
        )
        .unwrap()
    }

    fn expected(keys: &[(String, String)]) -> Expected<'_> {
        Expected {
            home: "home_00000000000000000000000000000001",
            organization: None,
            revision: None,
            keys,
            now: 1_764_158_400_000.0,
        }
    }

    #[test]
    fn signs_as_rfc_8032_does() {
        // RFC 8032 7.1, test 1: the empty message.
        let signing = SigningKey::from_bytes(&raw32(PRIVATE).unwrap());
        assert_eq!(BASE64URL.encode(signing.verifying_key().to_bytes()), PUBLIC);
        assert_eq!(
            BASE64URL.encode(signing.sign(b"").to_bytes()),
            "5VZDAMNgrHKQhuLMgG6CioSHfx645dl02HPgZSJJAVVfuIIVkKM7rMYeOXAc-bRr0lv18FlbviRlUUFDjnoQCw"
        );
    }

    #[test]
    fn verifies_what_it_signed_whatever_order_the_keys_arrived_in() {
        let keys = [(key_id(), PUBLIC.to_owned())];
        let value = serde_json::to_value(signed()).unwrap();
        let reordered: Value = serde_json::from_str(&serde_json::to_string(&json!({
            "list": value["list"], "signature": value["signature"], "keyId": value["keyId"], "extra": 1
        })).unwrap()).unwrap();
        assert_eq!(
            verify(&reordered, &expected(&keys)),
            Ok(decode_list(&northbank(), "").unwrap())
        );
    }

    #[test]
    fn refuses_a_changed_list_a_stranger_or_a_key_it_cant_read() {
        let keys = [(key_id(), PUBLIC.to_owned())];
        let mut changed = serde_json::to_value(signed()).unwrap();
        changed["list"]["baseAccess"] = json!("admin");
        assert_eq!(
            verify(&changed, &expected(&keys)),
            Err(ListRefusal::BadSignature)
        );
        let mut stranger = serde_json::to_value(signed()).unwrap();
        stranger["keyId"] = json!(id("key", 2));
        assert_eq!(
            verify(&stranger, &expected(&keys)),
            Err(ListRefusal::UnknownKey)
        );
        let unreadable = [(key_id(), "not-a-key".to_owned())];
        assert_eq!(
            verify(
                &serde_json::to_value(signed()).unwrap(),
                &expected(&unreadable)
            ),
            Err(ListRefusal::BadSignature)
        );
        assert_eq!(
            verify(&json!("nonsense"), &expected(&keys)),
            Err(ListRefusal::Malformed)
        );
        // Signed by something that isn't a key id, with what isn't a signature, or over a list that isn't one:
        // unreadable before any key is tried.
        let mut nameless = serde_json::to_value(signed()).unwrap();
        nameless["keyId"] = json!("key_1");
        assert_eq!(
            verify(&nameless, &expected(&keys)),
            Err(ListRefusal::Malformed)
        );
        let mut unsigned = serde_json::to_value(signed()).unwrap();
        unsigned["signature"] = json!("short");
        assert_eq!(
            verify(&unsigned, &expected(&keys)),
            Err(ListRefusal::Malformed)
        );
        let mut listless = serde_json::to_value(signed()).unwrap();
        listless["list"]["people"] = json!({});
        assert_eq!(
            verify(&listless, &expected(&keys)),
            Err(ListRefusal::Malformed)
        );
    }

    #[test]
    fn refuses_another_home_or_organization_an_older_an_expired_or_a_newer_catalog() {
        let keys = [(key_id(), PUBLIC.to_owned())];
        let value = serde_json::to_value(signed()).unwrap();
        let base = expected(&keys);
        let with = |change: fn(&mut Expected)| {
            let mut expected = expected(&keys);
            change(&mut expected);
            verify(&value, &expected)
        };
        assert!(verify(&value, &base).is_ok());
        assert_eq!(
            with(|e| e.home = "home_00000000000000000000000000000002"),
            Err(ListRefusal::OtherHome)
        );
        assert_eq!(
            with(|e| e.organization = Some("org_00000000000000000000000000000002")),
            Err(ListRefusal::OtherOrganization)
        );
        assert_eq!(with(|e| e.revision = Some(7.0)), Err(ListRefusal::Older));
        assert!(with(|e| e.revision = Some(6.0)).is_ok());
        assert_eq!(
            with(|e| e.now = 1_764_241_200_000.0),
            Err(ListRefusal::Expired)
        );
        let id = key_id();
        let mut newer = decode_list(&northbank(), "").unwrap();
        newer.catalog = 99;
        let newer = sign(
            newer,
            &Key {
                id: &id,
                private_key: PRIVATE,
                public_key: PUBLIC,
            },
        )
        .unwrap();
        assert_eq!(
            verify(&serde_json::to_value(newer).unwrap(), &base),
            Err(ListRefusal::NewerCatalog)
        );
    }

    #[test]
    fn signs_nothing_with_a_key_configured_wrong() {
        let list = || decode_list(&northbank(), "").unwrap();
        let id = key_id();
        assert_eq!(
            sign(
                list(),
                &Key {
                    id: "key_1",
                    private_key: PRIVATE,
                    public_key: PUBLIC
                }
            )
            .unwrap_err(),
            BadKey::Id
        );
        assert_eq!(
            sign(
                list(),
                &Key {
                    id: &id,
                    private_key: "short",
                    public_key: PUBLIC
                }
            )
            .unwrap_err(),
            BadKey::Private
        );
        assert_eq!(
            sign(
                list(),
                &Key {
                    id: &id,
                    private_key: PRIVATE,
                    public_key: PRIVATE
                }
            )
            .unwrap_err(),
            BadKey::Public
        );
    }
}
