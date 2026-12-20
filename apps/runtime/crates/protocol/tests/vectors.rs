//! The call-authority table as vectors (`tests/vectors/callAuthority.json`, written by the TypeScript runtime's
//! `tests/api/clients/callAuthority.test.ts`, which holds the TypeScript to the same file): every call against each kind
//! of client, the rule that refuses it each call it may not make, the error each rule refuses with, and the refusal of a
//! request by the API version its headers say.

use althar_protocol::rules::{Headers, Refusal, Workspace, api_version_refusal, refused_by};
use althar_wire::generated::ClientIdentity;
use althar_wire::generated::calls::CALLS;
use serde_json::Value;

fn vectors() -> Value {
    serde_json::from_str(include_str!("vectors/callAuthority.json")).expect("the vectors' JSON")
}

#[test]
fn has_the_calls_the_typescript_has() {
    let vectors = vectors();
    let mut calls: Vec<&str> = CALLS.iter().map(|rules| rules.tag).collect();
    calls.sort_unstable();
    let theirs: Vec<&str> = vectors["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tag| tag.as_str().unwrap())
        .collect();
    assert_eq!(calls, theirs);
}

#[test]
fn refuses_each_kind_of_client_what_the_typescript_refuses_it() {
    let vectors = vectors();
    let workspace = Workspace {
        person_id: vectors["workspace"]["personId"].as_str().unwrap().into(),
        device_id: vectors["workspace"]["deviceId"].as_str().unwrap().into(),
    };
    let clients = vectors["clients"].as_array().unwrap();
    assert!(clients.len() >= 8);
    for client in clients {
        let name = client["name"].as_str().unwrap();
        let identity: ClientIdentity = serde_json::from_value(client["identity"].clone()).unwrap();
        let listener = client["listener"].as_bool().unwrap();
        for rules in &CALLS {
            let ours = refused_by(rules, &identity, &workspace, listener).map(Refusal::as_str);
            let theirs = client["refused"].get(rules.tag).and_then(Value::as_str);
            assert_eq!(ours, theirs, "{name}: {}", rules.tag);
        }
    }
}

#[test]
fn refuses_with_the_errors_the_typescript_makes() {
    let vectors = vectors();
    for refusal in [Refusal::Socket, Refusal::Here, Refusal::Admin] {
        let ours = serde_json::to_value(refusal.error("OpenInEditor")).unwrap();
        assert_eq!(ours, vectors["errors"][refusal.as_str()], "{refusal:?}");
    }
}

#[test]
fn refuses_a_request_of_another_version_as_the_typescript_does() {
    let vectors = vectors();
    for case in vectors["versions"].as_array().unwrap() {
        let pairs: Vec<(&str, &str)> = case["headers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| (pair[0].as_str().unwrap(), pair[1].as_str().unwrap()))
            .collect();
        let ours = api_version_refusal(&Headers::from_pairs(pairs.iter().copied()))
            .map_or(Value::Null, |refusal| {
                serde_json::to_value(refusal).unwrap()
            });
        assert_eq!(ours, case["refusal"], "{pairs:?}");
    }
}
