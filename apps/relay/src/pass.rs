//! The relay pass (PROTOCOL.md §5): Althar Cloud's signed statement that a home may hold its relay name, checked
//! against the trust bundle in the order §3.2 gives.
//!
//! A pass is read strictly: every field the protocol names, of the right shape, and nothing else. A field the relay
//! doesn't know may be one that narrows what the pass allows, so a pass that carries one is refused rather than
//! half-understood. Duplicate keys are refused too, so the relay and every other reader see one pass.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    canonical::canonical,
    keys::{self, PublicKey, Signature},
    names::{HomeId, valid_region},
    time::Timestamp,
    trust::Bundle,
};

/// What a pass's signature is over, before its canonical JSON.
pub const DOMAIN: &str = "althar.relay-pass.v1\n";
/// The most regions a pass may list.
const MAX_REGIONS: usize = 16;
/// The longest `kid` read, in bytes, in a pass or a bundle.
pub const MAX_KID: usize = 256;

/// Who a home belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    /// An organization, `org_<32 hex>`.
    Organization(String),
    /// A person's own account, `act_<32 hex>`.
    Person(String),
}

/// A pass's statement, read and checked for shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    /// The home the pass is for.
    pub home: HomeId,
    /// The home's relay key, which signs the link's proof.
    pub key: PublicKey,
    /// Who the home belongs to.
    pub owner: Owner,
    /// Where the home may link, in the order its clients try them.
    pub regions: Vec<String>,
    /// Unique per pass, and what a single pass is revoked by.
    pub serial: String,
    /// When Althar Cloud issued it, which the signing key's window must cover.
    pub issued_at: Timestamp,
    /// The pass is valid from this instant.
    pub not_before: Timestamp,
    /// …until this one, which is past it.
    pub not_after: Timestamp,
}

/// A pass with its signature, as a home sends it.
#[derive(Clone, Debug)]
pub struct SignedPass {
    /// The statement.
    pub pass: Pass,
    /// The signing key it names.
    pub kid: String,
    signature: Signature,
    message: Vec<u8>,
}

/// Why a pass isn't accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum PassProblem {
    /// Not a pass of the protocol's shape.
    #[error("malformed pass: {0}")]
    Malformed(&'static str),
    /// Its `kid` isn't in the trust bundle.
    #[error("the pass's signing key isn't in the trust bundle")]
    UnknownKey,
    /// It was issued outside its signing key's window.
    #[error("the pass was issued outside its signing key's window")]
    KeyWindow,
    /// The signature isn't the signing key's over this pass.
    #[error("the pass's signature doesn't verify")]
    Signature,
    /// Its window hasn't started.
    #[error("the pass isn't valid yet")]
    NotYetValid,
    /// Its window has ended.
    #[error("the pass has expired")]
    Expired,
    /// The trust bundle revokes its home or its serial.
    #[error("the pass is revoked")]
    Revoked,
    /// It doesn't list this node's region.
    #[error("the pass doesn't list this region")]
    Region,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PassWire {
    v: u64,
    home: String,
    key: String,
    owner: OwnerWire,
    regions: Vec<String>,
    serial: String,
    issued_at: String,
    not_before: String,
    not_after: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OwnerWire {
    kind: String,
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedPassWire {
    pass: PassWire,
    kid: String,
    sig: String,
}

impl SignedPass {
    /// Reads a signed pass from its JSON, checking its shape but not its signature.
    pub fn from_json(json: &str) -> Result<Self, PassProblem> {
        let wire: SignedPassWire =
            serde_json::from_str(json).map_err(|_| PassProblem::Malformed("not a signed pass"))?;
        // A kid is only ever looked up, never read for what it says; it is bounded only so a log line stays a line.
        if wire.kid.len() > MAX_KID {
            return Err(PassProblem::Malformed("kid"));
        }
        let signature = keys::signature(&wire.sig).ok_or(PassProblem::Malformed("sig"))?;
        // Every field is held, none unknown: re-serialized, the statement is the object that was signed.
        let value = serde_json::to_value(&wire.pass).map_err(|_| PassProblem::Malformed("pass"))?;
        let message = format!("{DOMAIN}{}", canonical(&value)).into_bytes();
        Ok(Self {
            pass: Pass::from_wire(wire.pass)?,
            kid: wire.kid,
            signature,
            message,
        })
    }

    /// Checks the pass as a link's hello is checked, in PROTOCOL.md §3.2's order: signature, `kid` and its window;
    /// the pass's own window; revocation; region.
    pub fn check(&self, bundle: &Bundle, now: Timestamp, region: &str) -> Result<(), PassProblem> {
        self.check_signature(bundle)?;
        if now < self.pass.not_before {
            return Err(PassProblem::NotYetValid);
        }
        if now >= self.pass.not_after {
            return Err(PassProblem::Expired);
        }
        if self.revoked(bundle) {
            return Err(PassProblem::Revoked);
        }
        if !self.pass.regions.iter().any(|listed| listed == region) {
            return Err(PassProblem::Region);
        }
        Ok(())
    }

    /// Whether the bundle holds the pass's signing key, the pass was issued in that key's window, and the
    /// signature is that key's.
    pub fn check_signature(&self, bundle: &Bundle) -> Result<(), PassProblem> {
        let key = bundle.key(&self.kid).ok_or(PassProblem::UnknownKey)?;
        if self.pass.issued_at < key.from || self.pass.issued_at >= key.until {
            return Err(PassProblem::KeyWindow);
        }
        if !keys::verify(&key.key, &self.message, &self.signature) {
            return Err(PassProblem::Signature);
        }
        Ok(())
    }

    /// Whether the bundle revokes the pass's home or its serial.
    pub fn revoked(&self, bundle: &Bundle) -> bool {
        bundle.revokes_home(&self.pass.home) || bundle.revokes_serial(&self.pass.serial)
    }
}

impl Pass {
    fn from_wire(wire: PassWire) -> Result<Self, PassProblem> {
        let malformed = PassProblem::Malformed;
        if wire.v != 1 {
            return Err(malformed("v"));
        }
        let home = HomeId::from_id(&wire.home).ok_or(malformed("home"))?;
        let key = keys::public_key(&wire.key).ok_or(malformed("key"))?;
        let owner = match wire.owner.kind.as_str() {
            "organization" if keys::is_id(&wire.owner.id, "org_") => {
                Owner::Organization(wire.owner.id)
            }
            "person" if keys::is_id(&wire.owner.id, "act_") => Owner::Person(wire.owner.id),
            _ => return Err(malformed("owner")),
        };
        if wire.regions.is_empty()
            || wire.regions.len() > MAX_REGIONS
            || !wire.regions.iter().all(|region| valid_region(region))
            || wire
                .regions
                .iter()
                .enumerate()
                .any(|(index, region)| wire.regions[..index].contains(region))
        {
            return Err(malformed("regions"));
        }
        if !valid_serial(&wire.serial) {
            return Err(malformed("serial"));
        }
        let time = |text: &str, field| Timestamp::parse(text).ok_or(malformed(field));
        let issued_at = time(&wire.issued_at, "issuedAt")?;
        let not_before = time(&wire.not_before, "notBefore")?;
        let not_after = time(&wire.not_after, "notAfter")?;
        if not_before >= not_after {
            return Err(malformed("window"));
        }
        Ok(Self {
            home,
            key,
            owner,
            regions: wire.regions,
            serial: wire.serial,
            issued_at,
            not_before,
            not_after,
        })
    }
}

/// Whether `serial` is a pass's serial as homes read it: a decimal of at most 20 digits with no leading zero, so
/// one serial has one spelling and a revocation can't miss it by a zero.
pub fn valid_serial(serial: &str) -> bool {
    let bytes = serial.as_bytes();
    (1..=20).contains(&bytes.len())
        && bytes.iter().all(u8::is_ascii_digit)
        && (bytes[0] != b'0' || bytes.len() == 1)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::trust::tests::{Edit, bundle_with, vectors};
    use serde_json::{Value, json};

    fn at(text: &str) -> Timestamp {
        Timestamp::parse(text).unwrap_or(Timestamp::from_millis(0))
    }

    fn pass(value: &Value) -> Result<SignedPass, PassProblem> {
        SignedPass::from_json(&value.to_string())
    }

    /// A pass like the vectors', changed by `edit` and signed again with the vectors' signing key.
    pub(crate) fn signed(edit: impl FnOnce(&mut Value)) -> Value {
        let vectors = vectors();
        let mut body = vectors["pass"]["signed"]["pass"].clone();
        edit(&mut body);
        let message = format!("{DOMAIN}{}", canonical(&body));
        let seed = vectors["keys"]["signing"]["seed"]
            .as_str()
            .unwrap_or_default();
        json!({
            "pass": body,
            "kid": vectors["keys"]["signing"]["kid"],
            "sig": keys::encode(&keys::sign(seed, message.as_bytes())),
        })
    }

    #[test]
    fn accepts_the_vectors_pass_inside_its_window_in_each_listed_region() {
        let vectors = vectors();
        let bundle = bundle_with(|_| {});
        let Ok(signed) = pass(&vectors["pass"]["signed"]) else {
            panic!("the vectors' pass reads");
        };
        let valid_at = at(vectors["pass"]["validAt"].as_str().unwrap_or_default());
        assert_eq!(signed.check(&bundle, valid_at, "eu"), Ok(()));
        assert_eq!(signed.check(&bundle, valid_at, "na"), Ok(()));
        assert_eq!(
            signed.check(&bundle, valid_at, "ap"),
            Err(PassProblem::Region)
        );
        assert_eq!(
            signed.pass.home.to_string(),
            "home_0f3a9c2e5b7d4e8a9c217d4e5f6a8b90"
        );
        assert_eq!(
            signed.pass.owner,
            Owner::Organization("org_5d1e0b9a7c3f42e8b6a1d0c9e8f7a6b5".into())
        );
        // The window starts at notBefore and ends just before notAfter, with no leeway either side.
        assert_eq!(signed.check(&bundle, signed.pass.not_before, "eu"), Ok(()));
        let last = signed.pass.not_after.add_millis(-1);
        assert_eq!(signed.check(&bundle, last, "eu"), Ok(()));
        assert_eq!(
            signed.check(&bundle, signed.pass.not_after, "eu"),
            Err(PassProblem::Expired)
        );
        assert_eq!(
            signed.check(&bundle, signed.pass.not_before.add_millis(-1), "eu"),
            Err(PassProblem::NotYetValid)
        );
    }

    #[test]
    fn refuses_outside_its_window() {
        let vectors = vectors();
        let bundle = bundle_with(|_| {});
        let Ok(signed) = pass(&vectors["pass"]["signed"]) else {
            panic!("the vectors' pass reads");
        };
        let early = at(vectors["pass"]["notYetValidAt"]
            .as_str()
            .unwrap_or_default());
        let late = at(vectors["pass"]["expiredAt"].as_str().unwrap_or_default());
        assert_eq!(
            signed.check(&bundle, early, "eu"),
            Err(PassProblem::NotYetValid)
        );
        assert_eq!(signed.check(&bundle, late, "eu"), Err(PassProblem::Expired));
    }

    #[test]
    fn refuses_a_tampered_pass_and_one_signed_for_another_purpose() {
        let vectors = vectors();
        let bundle = bundle_with(|_| {});
        let now = at("2026-12-01T09:00:00.000Z");
        for case in ["tampered", "wrongDomain"] {
            let Ok(signed) = pass(&vectors["pass"][case]) else {
                panic!("{case} reads");
            };
            assert_eq!(
                signed.check(&bundle, now, "eu"),
                Err(PassProblem::Signature),
                "{case}"
            );
        }
    }

    #[test]
    fn refuses_an_unknown_key_and_a_pass_issued_outside_the_keys_window() {
        let now = at("2026-12-01T09:00:00.000Z");
        let Ok(signed) = pass(&signed(|_| {})) else {
            panic!("a re-signed pass reads");
        };
        let without = bundle_with(|bundle| bundle["keys"] = json!([]));
        assert_eq!(
            signed.check(&without, now, "eu"),
            Err(PassProblem::UnknownKey)
        );
        let narrow = bundle_with(|bundle| {
            bundle["keys"][0]["until"] = json!("2026-11-30T14:19:59.999Z");
        });
        assert_eq!(
            signed.check(&narrow, now, "eu"),
            Err(PassProblem::KeyWindow)
        );
        let later = bundle_with(|bundle| {
            bundle["keys"][0]["from"] = json!("2026-11-30T14:20:00.001Z");
        });
        assert_eq!(signed.check(&later, now, "eu"), Err(PassProblem::KeyWindow));
        // from ≤ issuedAt < until: a key whose window ends at the pass's issue didn't sign it.
        let ends_at_issue = bundle_with(|bundle| {
            bundle["keys"][0]["until"] = json!("2026-11-30T14:20:00.000Z");
        });
        assert_eq!(
            signed.check(&ends_at_issue, now, "eu"),
            Err(PassProblem::KeyWindow)
        );
        let exact = bundle_with(|bundle| {
            bundle["keys"][0]["from"] = json!("2026-11-30T14:20:00.000Z");
            bundle["keys"][0]["until"] = json!("2026-11-30T14:20:00.001Z");
        });
        assert_eq!(signed.check(&exact, now, "eu"), Ok(()));
        // The key's window is about the issue, never about now: a key retired since still vouches for the pass.
        let retired = bundle_with(|bundle| {
            bundle["keys"][0]["until"] = json!("2026-12-01T00:00:00.000Z");
        });
        assert_eq!(signed.check(&retired, now, "eu"), Ok(()));
    }

    #[test]
    fn looks_a_kid_up_without_reading_anything_into_it() {
        let now = at("2026-12-01T09:00:00.000Z");
        let kid = "not shaped like an id at all";
        let mut value = signed(|_| {});
        value["kid"] = json!(kid);
        let Ok(signed) = pass(&value) else {
            panic!("any kid reads");
        };
        assert_eq!(signed.kid, kid);
        let bundle = bundle_with(|bundle| bundle["keys"][0]["kid"] = json!(kid));
        assert_eq!(signed.check(&bundle, now, "eu"), Ok(()));
        value["kid"] = json!("k".repeat(MAX_KID + 1));
        assert_eq!(pass(&value).err(), Some(PassProblem::Malformed("kid")));
    }

    #[test]
    fn refuses_a_revoked_home_or_serial() {
        let now = at("2026-12-01T09:00:00.000Z");
        let Ok(signed) = pass(&signed(|_| {})) else {
            panic!("a re-signed pass reads");
        };
        let home = bundle_with(|bundle| {
            bundle["revoked"]["homes"] = json!(["home_0f3a9c2e5b7d4e8a9c217d4e5f6a8b90"]);
        });
        assert_eq!(signed.check(&home, now, "eu"), Err(PassProblem::Revoked));
        let serial = bundle_with(|bundle| bundle["revoked"]["serials"] = json!(["1842003"]));
        assert_eq!(signed.check(&serial, now, "eu"), Err(PassProblem::Revoked));
        // Revocation is checked after the window: an expired, revoked pass reads as expired.
        assert_eq!(
            signed.check(&serial, at("2026-12-04T00:00:00.000Z"), "eu"),
            Err(PassProblem::Expired)
        );
    }

    #[test]
    fn reads_times_with_or_without_milliseconds() {
        let bundle = bundle_with(|_| {});
        let whole = signed(|pass| {
            pass["issuedAt"] = json!("2026-11-30T14:20:00Z");
            pass["notBefore"] = json!("2026-11-30T14:15:00Z");
            pass["notAfter"] = json!("2026-12-03T14:20:00Z");
        });
        let Ok(signed) = pass(&whole) else {
            panic!("a pass with whole-second times reads");
        };
        assert_eq!(signed.pass.not_after, at("2026-12-03T14:20:00.000Z"));
        assert_eq!(
            signed.check(&bundle, at("2026-12-01T09:00:00Z"), "eu"),
            Ok(())
        );
    }

    #[test]
    fn reads_serials_with_one_spelling() {
        for serial in ["0", "7", "1842003", "99999999999999999999"] {
            assert!(valid_serial(serial), "{serial}");
        }
        for serial in [
            "",
            "00",
            "07",
            "1".repeat(21).as_str(),
            "-1",
            "1e3",
            " 1",
            "１",
        ] {
            assert!(!valid_serial(serial), "{serial}");
        }
    }

    #[test]
    fn refuses_anything_but_the_protocols_shape() {
        let edits: Vec<(&str, Edit)> = vec![
            ("v", Box::new(|pass| pass["v"] = json!(2))),
            ("v", Box::new(|pass| pass["v"] = json!("1"))),
            (
                "home",
                Box::new(|pass| pass["home"] = json!("home_0F3A9C2E5B7D4E8A9C217D4E5F6A8B90")),
            ),
            (
                "key",
                Box::new(|pass| pass["key"] = json!(keys::encode(&[1; 31]))),
            ),
            (
                "owner",
                Box::new(|pass| pass["owner"]["kind"] = json!("team")),
            ),
            (
                "owner",
                Box::new(|pass| {
                    pass["owner"]["id"] = json!("act_5d1e0b9a7c3f42e8b6a1d0c9e8f7a6b5")
                }),
            ),
            ("regions", Box::new(|pass| pass["regions"] = json!([]))),
            (
                "regions",
                Box::new(|pass| pass["regions"] = json!(["eu", "eu"])),
            ),
            ("regions", Box::new(|pass| pass["regions"] = json!(["EU"]))),
            ("serial", Box::new(|pass| pass["serial"] = json!("18x"))),
            ("serial", Box::new(|pass| pass["serial"] = json!(""))),
            (
                "serial",
                Box::new(|pass| pass["serial"] = json!("01842003")),
            ),
            (
                "serial",
                Box::new(|pass| pass["serial"] = json!("1".repeat(21))),
            ),
            ("serial", Box::new(|pass| pass["serial"] = json!(1842003))),
            (
                "notAfter",
                Box::new(|pass| pass["notAfter"] = json!("2026-12-03T14:20:00.0Z")),
            ),
            (
                "window",
                Box::new(|pass| pass["notBefore"] = json!("2026-12-04T00:00:00.000Z")),
            ),
            ("extra", Box::new(|pass| pass["nodes"] = json!(["eu-1"]))),
            (
                "missing",
                Box::new(|pass| {
                    if let Some(object) = pass.as_object_mut() {
                        object.remove("serial");
                    }
                }),
            ),
        ];
        for (field, edit) in edits {
            let result = pass(&signed(|pass| edit(pass)));
            assert!(matches!(result, Err(PassProblem::Malformed(_))), "{field}");
        }
        let person = pass(&signed(|pass| {
            pass["owner"] = json!({"kind": "person", "id": "act_5d1e0b9a7c3f42e8b6a1d0c9e8f7a6b5"});
        }));
        assert!(matches!(
            person,
            Ok(SignedPass {
                pass: Pass {
                    owner: Owner::Person(_),
                    ..
                },
                ..
            })
        ));
        let good = signed(|_| {}).to_string();
        let duplicated = good.replacen("\"v\":1", "\"v\":1,\"v\":1", 1);
        assert_ne!(duplicated, good);
        assert!(matches!(
            SignedPass::from_json(&duplicated),
            Err(PassProblem::Malformed(_))
        ));
        let extra = good.replacen("\"kid\"", "\"note\":\"x\",\"kid\"", 1);
        assert!(matches!(
            SignedPass::from_json(&extra),
            Err(PassProblem::Malformed(_))
        ));
        for broken in ["", "null", "[]", "{\"pass\":{}}", &good[..good.len() - 1]] {
            assert!(matches!(
                SignedPass::from_json(broken),
                Err(PassProblem::Malformed(_))
            ));
        }
        let mut small_order = signed(|_| {});
        let mut identity = [0u8; 32];
        identity[0] = 1;
        small_order["pass"]["key"] = json!(keys::encode(&identity));
        assert_eq!(
            pass(&small_order).err(),
            Some(PassProblem::Malformed("key"))
        );
    }
}
