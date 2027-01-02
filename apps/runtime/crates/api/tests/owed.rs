//! `apps/runtime/owed.json` names the calls this runtime doesn't serve yet, as the router has them. It only shrinks: a
//! call served leaves it (`ALTHAR_OWED=update cargo test -p althar-rt-api --test owed` takes it out), and nothing puts one
//! in but a person, for a call the contract gains before it is served here.

use std::path::PathBuf;

use althar_rt_api::router::{SERVED, owed};
use althar_wire::rpc::rules;
use serde_json::{Value, json};

fn ledger() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../owed.json")
}

fn written(calls: &[&str]) -> String {
    let about = "The API's calls the Rust runtime doesn't serve yet, each answered with one \"not yet served\" error \
                 (crates/api/src/errors.rs). It only shrinks: crates/api/tests/owed.rs holds it to the router.";
    let text = serde_json::to_string_pretty(&json!({ "about": about, "calls": calls }));
    format!("{}\n", text.unwrap())
}

#[test]
fn the_ledger_names_what_the_router_leaves_out() {
    let owed = owed();
    let text = std::fs::read_to_string(ledger()).unwrap();
    let ledger_now: Value = serde_json::from_str(&text).unwrap();
    let kept: Vec<&str> = ledger_now["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|call| call.as_str().unwrap())
        .collect();
    let new: Vec<_> = owed.iter().filter(|call| !kept.contains(call)).collect();
    assert!(
        new.is_empty(),
        "The contract has calls this runtime neither serves nor owes. Serve them, or write them in apps/runtime/owed.json: {new:?}"
    );
    if std::env::var("ALTHAR_OWED").is_ok_and(|asked| asked == "update") {
        std::fs::write(ledger(), written(&owed)).unwrap();
        return;
    }
    // By what it says: the repository's formatter puts a short list on one line.
    let says: Value = serde_json::from_str(&written(&owed)).unwrap();
    assert_eq!(
        ledger_now, says,
        "apps/runtime/owed.json names calls served now: ALTHAR_OWED=update takes them out"
    );
}

#[test]
fn serves_only_calls_the_contract_has() {
    for call in SERVED {
        assert!(rules(call).is_some(), "{call}");
    }
}
