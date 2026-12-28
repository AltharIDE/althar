//! What a card says in words and lists, held to what the TypeScript says of the same
//! (`apps/runtime/compare/cardVectors.test.ts`).

use althar_git::address::parse_remote;
use serde_json::{Value, json};

use super::errand_words::{Errand, carries_merge, errand_card_lines, not_merged_words};
use super::pull_page::new_pull_request_link;
use super::step_words::{Step, plain_reason, step_words, waits_words};
use crate::json::{is_true, text, text_or_none};
use crate::merge_needs::{needs_of, rules_of};

fn vectors(kept: &str) -> Vec<Value> {
    let kept: Vec<Value> = serde_json::from_str(kept).unwrap();
    assert!(kept.len() > 20);
    kept
}

fn errand(said: &Value) -> Errand {
    let own = |key| text_or_none(said, key).map(str::to_owned);
    Errand {
        tool: text(said, "tool").to_owned(),
        target: text(said, "target").to_owned(),
        paused: is_true(said, "paused"),
        reason: own("reason"),
        stands: own("stands"),
        why: own("why"),
        due: said.get("due").and_then(Value::as_bool),
        blocked: is_true(said, "blocked"),
        says: own("says"),
        request: said["request"].clone(),
        waits: said["waits"].as_array().unwrap().clone(),
        ..Errand::default()
    }
}

#[test]
fn its_errands_are_said_as_the_typescript_says_them() {
    for vector in vectors(include_str!("../../tests/vectors/cardErrands.json")) {
        let (name, given, said) = (&vector["name"], &vector["input"], &vector["output"]);
        if let Some(reason) = given.as_str() {
            assert_eq!(*said, plain_reason(reason), "{name}");
            continue;
        }
        let errands: Vec<Errand> = given["errands"]
            .as_array()
            .unwrap()
            .iter()
            .map(errand)
            .collect();
        let (change, first) = (given["change"].as_object(), &errands[0]);
        let step = Step {
            tool: &first.tool,
            target: &first.target,
            says: first.says.as_deref(),
            request: &first.request,
        };
        let ours = json!({
            "lines": errand_card_lines(&errands, change, is_true(given, "queueShown")),
            "carries": carries_merge(&errands, change),
            "notMerged": not_merged_words(first, "#773"),
            "step": step_words(&step),
            "waits": waits_words(&first.waits),
        });
        assert_eq!(*said, ours, "{name}: {given}");
    }
}

#[test]
fn what_merging_needs_is_listed_as_the_typescript_lists_it() {
    for vector in vectors(include_str!("../../tests/vectors/mergeNeeds.json")) {
        let (name, given) = (&vector["name"], &vector["input"]);
        let change = given["change"].as_object().unwrap();
        let rules = rules_of(given.get("rules")).unwrap();
        let open = text(&given["change"], "state") == "open";
        let mut ours = open.then(|| needs_of(change, &rules)).into();
        crate::cards::whole(&mut ours);
        assert_eq!(vector["output"], ours, "{name}: {given}");
    }
}

#[test]
fn a_new_pull_request_opens_where_the_typescript_opens_it() {
    for vector in vectors(include_str!("../../tests/vectors/newPullPages.json")) {
        let given = &vector["input"];
        let remote = text(given, "remote");
        let page = parse_remote(remote).and_then(|at| {
            new_pull_request_link(remote, &at, text(given, "branch"), text(given, "base"))
        });
        assert_eq!(vector["output"], json!(page), "{given}");
    }
}
