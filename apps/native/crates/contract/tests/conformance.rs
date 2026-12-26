//! Every type the wire has, held to the contract's schemas: samples of each (tests/fixtures/samples.json, made by Effect's
//! Arbitrary from the schemas and encoded by them, as a workspace sends them) read as the generated types and are written
//! back as they came, as Bun reads both; and what's written back reads as the contract's schemas read it. Then what a
//! newer workspace sends: fields, members and literals this client doesn't know, kept whole.

#[path = "support/types.rs"]
#[rustfmt::skip]
mod types;

use std::collections::{BTreeSet, HashMap};
use std::process::Command;

use althar_contract::wire::{Float, mended};
use althar_contract::*;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Sample {
    #[serde(rename = "type")]
    kind: String,
    json: Value,
    /// Made from the JSON form's own side: what crosses, unknown members and all, not held to the contract's patterns.
    #[serde(default)]
    crossing: bool,
}

fn samples() -> Vec<Sample> {
    // The samples' text has what a workspace's strings can: halves of emoji, which only read mended.
    serde_json::from_slice(&mended(include_bytes!("fixtures/samples.json")))
        .expect("samples.json reads")
}

/// JSON as the contract means it: an optional field sent as null is one left out (the JSON form writes `undefined` as
/// null, and the client leaves it out), and a number is its value, however it's written.
fn meant(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(_, part)| !part.is_null())
                .map(|(key, part)| (key.clone(), meant(part)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(meant).collect()),
        Value::Number(number) => json!(number.as_f64()),
        other => other.clone(),
    }
}

#[test]
fn every_sample_reads_as_its_type_and_is_written_back_as_it_came() {
    let table: HashMap<&str, types::Round> = types::TYPES.iter().copied().collect();
    let mut failed = Vec::new();
    let mut written = Vec::new();
    let mut seen = BTreeSet::new();
    let samples = samples();
    for (at, sample) in samples.iter().enumerate() {
        let Some(round) = table.get(sample.kind.as_str()) else {
            failed.push(format!("{}: no such type", sample.kind));
            continue;
        };
        seen.insert(sample.kind.as_str());
        match round(sample.json.clone()) {
            Ok(back) if meant(&back) == meant(&sample.json) => {
                written.push(json!({ "type": sample.kind, "json": back, "at": at, "crossing": sample.crossing }));
            }
            Ok(back) => failed.push(format!(
                "{}: written back otherwise\n  was {}\n  now {}",
                sample.kind, sample.json, back
            )),
            Err(error) => failed.push(format!(
                "{}: {error}\n  {}",
                sample.kind,
                truncated(&sample.json)
            )),
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} samples:\n{}",
        failed.len(),
        samples.len(),
        failed.join("\n")
    );
    let unsampled: Vec<_> = types::TYPES
        .iter()
        .map(|(kind, _)| *kind)
        .filter(|kind| !seen.contains(kind))
        .collect();
    assert!(
        unsampled.is_empty(),
        "types without a sample: {unsampled:?}"
    );
    eprintln!(
        "{} samples of {} types read and written back",
        samples.len(),
        seen.len()
    );
    read_back_by_the_contract(&written);
}

/// What the Rust side wrote back, held to the samples by Bun: each read by JavaScript and compared with the sample as
/// JavaScript reads the text it wrote, so a number this side read a bit off is caught by a reader other than the one that
/// read it; and each made of the type's own side read by the contract's schemas.
fn read_back_by_the_contract(written: &[Value]) {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/contractFixtures.ts"
    );
    if Command::new("bun").arg("--version").output().is_err() {
        // Passing without Bun is said, never assumed: CI has it, and a run without it says so.
        assert!(
            std::env::var_os("ALTHAR_CONTRACT_WITHOUT_BUN").is_some(),
            "Bun isn't here to hold what was written back to the samples: install it, or set ALTHAR_CONTRACT_WITHOUT_BUN=1 to go without"
        );
        eprintln!(
            "no bun here: what was written back isn't held to the samples by JavaScript, nor read by the contract's schemas"
        );
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("written.json");
    std::fs::write(&file, serde_json::to_vec(written).unwrap()).unwrap();
    let output = Command::new("bun")
        .arg(script)
        .arg("--verify")
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the contract doesn't read what was written back:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn truncated(value: &Value) -> String {
    value.to_string().chars().take(400).collect()
}

#[test]
fn keeps_a_field_it_does_not_know() {
    let said = json!({
        "workspaceId": format!("home_{}", "a".repeat(32)),
        "actorId": format!("act_{}", "b".repeat(32)),
        "deviceId": format!("dev_{}", "c".repeat(32)),
        "role": "socket",
        "addedLater": { "by": ["a newer workspace"] },
    });
    let identity: ClientIdentity = serde_json::from_value(said.clone()).unwrap();
    assert_eq!(
        identity.extra["addedLater"],
        json!({ "by": ["a newer workspace"] })
    );
    assert_eq!(serde_json::to_value(&identity).unwrap(), said);
}

#[test]
fn keeps_a_member_of_an_open_union_it_does_not_know() {
    let event = json!({ "_tag": "Teleported", "to": "elsewhere" });
    let heard: HeardEvent = serde_json::from_value(event.clone()).unwrap();
    assert_eq!(heard, HeardEvent::Unknown(event.clone()));
    assert_eq!(serde_json::to_value(&heard).unwrap(), event);

    let item = json!({ "kind": "hologram", "id": "i1", "sequence": 1 });
    let read: ThreadItem = serde_json::from_value(item.clone()).unwrap();
    assert!(matches!(read, ThreadItem::Unknown(_)));
    assert_eq!(serde_json::to_value(&read).unwrap(), item);
}

#[test]
fn refuses_a_known_member_that_does_not_read() {
    // A member it knows, of another shape, fails as Effect's union fails: only an error's code is read leniently.
    let changed = json!({ "_tag": "Changed", "cursor": "not a number" });
    assert!(serde_json::from_value::<HeardEvent>(changed).is_err());
}

#[test]
fn reads_a_code_leniently() {
    let known = json!({ "_tag": "WorkspaceLacks", "call": "Teleport" });
    let code: ErrorCode = serde_json::from_value(known).unwrap();
    assert!(matches!(&code, ErrorCode::WorkspaceLacks(lacks) if lacks.call == "Teleport"));

    // A known code whose facts don't read costs its words, never the error.
    let misshapen = json!({ "_tag": "ApiVersionMismatch", "runtimeVersion": "two" });
    let code: ErrorCode = serde_json::from_value(misshapen.clone()).unwrap();
    assert_eq!(code, ErrorCode::Unknown(misshapen));
    let newer = json!({ "_tag": "Teleported", "where": "far" });
    let error: ApiError = serde_json::from_value(json!({
        "_tag": "ApiError", "reason": "Teleported", "message": "It went far.", "code": newer,
    }))
    .unwrap();
    assert_eq!(error.code, Some(ErrorCode::Unknown(newer)));
    assert_eq!(error.code_name().as_deref(), Some("Teleported"));
    assert_eq!(error.message, "It went far.");
}

#[test]
fn keeps_a_literal_it_does_not_know() {
    let why: ErrorCodeDeviceRefusedWhy = serde_json::from_value(json!("lost_in_space")).unwrap();
    assert_eq!(
        why,
        ErrorCodeDeviceRefusedWhy::Unknown("lost_in_space".into())
    );
    assert!(!why.is_known());
    assert_eq!(serde_json::to_value(&why).unwrap(), json!("lost_in_space"));
    // A closed set refuses one.
    assert!(serde_json::from_value::<ClientRole>(json!("ghost")).is_err());
}

#[test]
fn reads_a_number_that_is_not_finite() {
    for (said, number) in [
        (json!("Infinity"), f64::INFINITY),
        (json!("-Infinity"), f64::NEG_INFINITY),
        (json!(1.5), 1.5),
        (json!(3), 3.0),
    ] {
        let read: Float = serde_json::from_value(said.clone()).unwrap();
        assert_eq!(read.get(), number);
        assert_eq!(serde_json::to_value(read).unwrap(), said);
    }
    let nan: Float = serde_json::from_value(json!("NaN")).unwrap();
    assert!(nan.get().is_nan());
    assert_eq!(serde_json::to_value(nan).unwrap(), json!("NaN"));
    assert!(serde_json::from_value::<Float>(json!("lots")).is_err());
}

#[test]
fn tells_a_field_left_out_from_one_sent_as_null_where_a_payload_means_them_differently() {
    let rules = |said: Value| -> SetProjectRulesPayload { serde_json::from_value(said).unwrap() };
    let base = json!({ "commandId": format!("cmd_{}", "a".repeat(32)), "projectId": "p1" });
    let mut cleared = base.clone();
    cleared["branchPattern"] = Value::Null;
    let mut given = base.clone();
    given["branchPattern"] = json!("feature/*");
    assert_eq!(rules(base.clone()).branch_pattern, None);
    assert_eq!(rules(cleared.clone()).branch_pattern, Some(None));
    assert_eq!(
        rules(given.clone()).branch_pattern,
        Some(Some("feature/*".into()))
    );
    for said in [base, cleared, given] {
        assert_eq!(serde_json::to_value(rules(said.clone())).unwrap(), said);
    }
}

#[test]
fn tries_a_union_no_field_tells_apart_in_order() {
    // The first member leaves out what the others have: it reads only where neither is there.
    let place = json!({ "key": { "of": "projects" }, "before": ["t", 1] });
    let ask: CollectionAsk = serde_json::from_value(place.clone()).unwrap();
    assert!(matches!(ask, CollectionAsk::Before(_)), "{ask:?}");
    assert_eq!(meant(&serde_json::to_value(&ask).unwrap()), meant(&place));
    let latest: CollectionAsk =
        serde_json::from_value(json!({ "key": { "of": "projects" } })).unwrap();
    assert!(
        !matches!(latest, CollectionAsk::Before(_) | CollectionAsk::Since(_)),
        "{latest:?}"
    );
}

#[test]
fn knows_each_call_by_its_rules() {
    let get_thread = rpc::rules("GetThread").unwrap();
    assert_eq!(get_thread.kind, CallKind::Call);
    assert!(get_thread.socket);
    let watch = rpc::rules("WatchFrom").unwrap();
    assert_eq!(watch.kind, CallKind::Stream);
    assert!(rpc::rules("Teleport").is_none());
    assert_eq!(generated::calls::CALLS.len(), 361);
    let background = generated::calls::CALLS
        .iter()
        .filter(|rules| rules.lane == Lane::Background)
        .count();
    assert!(background > 0);
}
