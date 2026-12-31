//! What an attestation proves, held to what the TypeScript makes of the same (packages/runtime/tests/api/clients/
//! attestationVectors.test.ts, which writes them).

use std::sync::Arc;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SteppedClock;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::cbor::{self, Cbor};
use super::der::{self, Der, Read};
use super::revocations::{Listed, ReadsList, Revocations};
use super::*;
use crate::encoded::hex;

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../../tests/vectors/attestation.json")).unwrap()
}

/// The verifier a vector is checked by.
fn verifier(vector: &Value, revocations: Option<Revocations>) -> Verifier {
    let expecting = &vector["expecting"];
    let root = |name: &str, own: Vec<Vec<u8>>| match expecting[name].as_str() {
        Some(root) => vec![STANDARD.decode(root).unwrap()],
        None => own,
    };
    let text = |name: &str, own: &str| expecting[name].as_str().unwrap_or(own).to_owned();
    let signers = expecting["signers"].as_array().into_iter().flatten();
    let clock = SteppedClock::at(vector["at"].as_i64().unwrap()).shared();
    let android = android::Expected {
        package: text("package", ALTHAR_ANDROID_PACKAGE),
        signers: signers
            .map(|one| one.as_str().unwrap().to_owned())
            .collect(),
        roots: root(
            "android",
            android::GOOGLE_ROOTS.map(<[u8]>::to_vec).to_vec(),
        ),
    };
    let apple = apple::Expected {
        app_id: text("appId", ALTHAR_APPLE_APP_ID),
        development: expecting["development"] == true,
        root: root("apple", vec![apple::APPLE_ROOT.to_vec()]).remove(0),
    };
    Verifier {
        android,
        apple,
        revocations,
        clock,
    }
}

fn checked(vector: &Value, verifier: &Verifier) -> Result<Attested, Refused> {
    let input = &vector["input"];
    let text = |name: &str| input[name].as_str().unwrap();
    let parts = input["attestation"].as_array().unwrap().iter();
    let parts: Vec<String> = parts
        .map(|part| part.as_str().unwrap().to_owned())
        .collect();
    verifier.verify(&Given {
        platform: match text("platform") {
            "ios" => Platform::Ios,
            _ => Platform::Android,
        },
        attestation: &parts,
        public_key: text("publicKey"),
        nonce: text("nonce"),
        unlock: input["unlock"].as_str().map(|unlock| match unlock {
            "biometric" => Unlock::Biometric,
            _ => Unlock::Passcode,
        }),
    })
}

#[test]
fn an_attestation_proves_what_it_does_to_the_typescript() {
    for vector in vectors()["attestations"].as_array().unwrap() {
        let comes = match checked(vector, &verifier(vector, None)) {
            Ok(attested) => json!({
                "protection": attested.protection.as_str(),
                "unlock": attested.unlock.as_str(),
                "summary": attested.summary.text(),
            }),
            Err(refused) => json!({ "refused": refused.why() }),
        };
        assert_eq!(comes, vector["comes"], "{}", vector["name"]);
    }
}

fn read_as(kind: &str, value: &Der<'_>) -> Read<Value> {
    Ok(match kind {
        "integer" => value.integer(der::INTEGER)?.into(),
        "enumerated" => value.integer(der::ENUMERATED)?.into(),
        "serial" => value.hexadecimal()?.into(),
        "identifier" => value.identifier()?.into(),
        "time" => value.time()?.into(),
        "boolean" => value.boolean()?.into(),
        "bits" => hex(value.bits()?).into(),
        _ => panic!("no reading is {kind}"),
    })
}

fn said(value: &Cbor<'_>) -> Value {
    match value {
        Cbor::Number(number) => (*number).into(),
        Cbor::Text(text) => (*text).into(),
        Cbor::Boolean(said) => (*said).into(),
        Cbor::Null => Value::Null,
        Cbor::Undefined => json!({ "undefined": true }),
        Cbor::Bytes(bytes) => json!({ "bytes": hex(bytes) }),
        Cbor::List(items) => items.iter().map(said).collect(),
        Cbor::Map(entries) => {
            let entries = entries
                .iter()
                .map(|(key, value)| json!([said(key), said(value)]));
            json!({ "map": entries.collect::<Vec<_>>() })
        }
    }
}

fn bytes_of(hex: &Value) -> Vec<u8> {
    let digits = hex.as_str().unwrap().as_bytes().chunks(2);
    let byte = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap();
    digits.map(byte).collect()
}

#[test]
fn what_is_under_it_reads_as_it_does_to_the_typescript() {
    for vector in vectors()["der"].as_array().unwrap() {
        let kind = vector["as"].as_str().unwrap();
        let read = der::read(&bytes_of(&vector["hex"])).and_then(|value| read_as(kind, &value));
        assert_eq!(read.unwrap_or(Value::Null), vector["reads"], "{vector}");
    }
    for vector in vectors()["cbor"].as_array().unwrap() {
        let bytes = bytes_of(&vector["hex"]);
        let read = cbor::read(&bytes).map(|value| json!({ "value": said(&value) }));
        assert_eq!(read.unwrap_or(Value::Null), vector["reads"], "{vector}");
    }
}

#[tokio::test]
async fn a_chain_googles_list_names_is_refused_and_an_enrollment_never_waits_for_the_list() {
    let vectors = vectors();
    let vector = &vectors["attestations"][0];
    let background = Background::new(SteppedClock::at(vector["at"].as_i64().unwrap()).shared());
    let answer = Arc::new(std::sync::Mutex::new(Err("offline".to_owned())));
    let (answers, asked) = (
        answer.clone(),
        Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    );
    let counted = asked.clone();
    let reads: ReadsList = Arc::new(move || {
        counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Box::pin(std::future::ready(answers.lock().unwrap().clone()))
    });
    let times = || asked.load(std::sync::atomic::Ordering::Relaxed);
    let revocations = Revocations::new(reads, &background, Scope::new());
    let verifier = verifier(vector, Some(revocations));
    // Offline: no list, and the key is taken all the same.
    verifier.freshen();
    background.settled().await;
    let taken = checked(vector, &verifier).unwrap();
    assert_eq!(taken.summary.get("revocationsReadAt"), Some(&Json::Null));
    // Online, a list that names none of the chain's.
    let list = |serial: &str| Listed {
        text: json!({ "entries": { serial: { "status": "REVOKED" } } }).to_string(),
        cache_control: Some("public, max-age=86400".to_owned()),
    };
    *answer.lock().unwrap() = Ok(list("ffff"));
    verifier.freshen();
    background.settled().await;
    let taken = checked(vector, &verifier).unwrap();
    assert_eq!(
        taken.summary.text_of("revocationsReadAt"),
        Some("2026-12-20T00:00:00.000Z")
    );
    // Read once a day, as its Cache-Control says.
    verifier.freshen();
    background.settled().await;
    assert_eq!(times(), 2);
    // The leaf's serial number is 1.
    *answer.lock().unwrap() = Ok(list("1"));
    let background = Background::new(SteppedClock::at(vector["at"].as_i64().unwrap()).shared());
    let again = answer.clone();
    let reads: ReadsList =
        Arc::new(move || Box::pin(std::future::ready(again.lock().unwrap().clone())));
    let naming = self::verifier(
        vector,
        Some(Revocations::new(reads, &background, Scope::new())),
    );
    naming.freshen();
    background.settled().await;
    assert_eq!(checked(vector, &naming).unwrap_err().why(), "invalid");
}
