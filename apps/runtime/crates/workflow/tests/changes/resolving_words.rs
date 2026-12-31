//! What a lead is told of a conflict it is to resolve, as the TypeScript says it (packages/runtime/tests/workflow/conflicts/
//! conflictWordsVectors.test.ts).

use althar_rt_workflow::conflicts::words::{
    Again, Conflict, FailedChecks, conflicts_in, fix_note_for, note_for, where_line,
};
use serde_json::Value;

fn vectors(kind: &str) -> Vec<(String, Value, Value)> {
    let all = include_str!("../vectors/conflicts.json");
    let all: Vec<Value> = serde_json::from_str(all).unwrap();
    let mut of: Vec<_> = (all.into_iter())
        .map(|one| {
            let name = one["name"].as_str().unwrap().to_owned();
            (name, one["input"].clone(), one["output"].clone())
        })
        .collect();
    of.retain(|(name, ..)| name.starts_with(kind));
    assert!(!of.is_empty());
    of
}

fn conflicts(of: &Value) -> Vec<Conflict> {
    conflicts_in(&of.to_string()).unwrap()
}

fn failed(of: &Value) -> Option<FailedChecks> {
    let texts = |name: &str| {
        let all = of[name].as_array().unwrap().iter();
        all.map(|one| one.as_str().unwrap().to_owned()).collect()
    };
    of.is_object().then(|| FailedChecks {
        failing: texts("failing"),
        logs: texts("logs"),
    })
}

#[test]
fn it_is_asked_to_resolve_it_and_again_with_why() {
    for (name, given, expected) in vectors("ask ") {
        let uncommitted = conflicts(&given["uncommitted"]);
        let again = given["failure"].as_str().map(|failure| Again {
            failure,
            uncommitted: &uncommitted,
        });
        let said = note_for(
            &conflicts(&given["conflicts"]),
            given["place"].as_str(),
            again,
            failed(&given["failed"]).as_ref(),
        );
        assert_eq!(said, expected.as_str().unwrap(), "{name}");
    }
}

#[test]
fn it_is_asked_to_fix_what_the_merge_broke() {
    for (name, given, expected) in vectors("fix ") {
        let failed = failed(&given["failed"]).unwrap();
        let said = fix_note_for(given["place"].as_str(), &failed);
        assert_eq!(said, expected.as_str().unwrap(), "{name}");
    }
}

#[test]
fn where_it_conflicts_is_said_in_a_line() {
    for (name, given, expected) in vectors("where ") {
        let said = where_line(&conflicts(&given["conflicts"]));
        assert_eq!(said, expected.as_str().unwrap(), "{name}");
    }
}
