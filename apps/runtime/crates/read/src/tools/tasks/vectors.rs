//! What an agent is told of the project's tasks, held to what the TypeScript says of the same
//! (`apps/runtime/compare/taskWordVectors.test.ts`).

use std::collections::HashSet;

use serde_json::Value;

use super::listing::found_words;
use super::pull_request_words::PullRequests;
use super::{Stands, as_settled, standing_of};

fn vectors(kept: &str) -> Vec<Value> {
    serde_json::from_str(kept).unwrap()
}

#[test]
fn its_pull_requests_are_said_as_the_typescript_says_them() {
    let all = vectors(include_str!("../../../tests/vectors/pullRequestWords.json"));
    assert_eq!(all.len(), 240);
    for vector in all {
        let (name, said) = (&vector["name"], &vector["output"]);
        let given: PullRequests = serde_json::from_value(vector["input"].clone()).unwrap();
        assert_eq!(said["list"], given.list_words(), "{name}");
        assert_eq!(said["section"], given.section_words(), "{name}");
        assert_eq!(said["finished"], given.is_finished(), "{name}");
    }
}

#[test]
fn what_a_search_found_is_said_as_the_typescript_says_it() {
    let all = vectors(include_str!("../../../tests/vectors/foundWords.json"));
    assert_eq!(all.len(), 4);
    for vector in all {
        let given = vector["input"].clone();
        let found: Vec<_> = serde_json::from_value(given["found"].clone()).unwrap();
        let more = serde_json::from_value(given["more"].clone()).unwrap();
        let asides: HashSet<String> = serde_json::from_value(given["asides"].clone()).unwrap();
        let said = found_words(given["text"].as_str().unwrap(), &found, &more, &asides);
        assert_eq!(vector["output"], said, "{}", vector["name"]);
    }
}

fn pull_requests(states: &[&str], unmerged: usize, unshipped: usize) -> PullRequests {
    let changes = states.iter().enumerate().map(|(at, state)| {
        serde_json::json!({
            "change": { "state": state, "repository": format!("acme/{at}") },
            "seenAt": null,
            "host": null,
        })
    });
    let changes: Vec<Value> = changes.collect();
    serde_json::from_value(serde_json::json!({
        "changes": changes, "merged": [], "unmerged": unmerged, "unshipped": unshipped,
    }))
    .unwrap()
}

/// Where a task of a state stands by its run and its pull requests.
fn stands(state: &str, run: Option<&str>, planned: bool, seen: Option<PullRequests>) -> String {
    let task = Stands {
        state,
        run,
        planned,
    };
    standing_of(&task, as_settled(state, seen).as_ref())
}

#[test]
fn a_task_stands_where_its_plan_its_run_and_its_pull_requests_put_it() {
    let none = || Some(PullRequests::default());
    let of = |states: &[&str]| Some(pull_requests(states, 0, 0));
    assert_eq!(stands("draft", None, true, none()), "planned");
    assert_eq!(
        stands("draft", None, false, of(&["merged"])),
        "drafted, no plan yet (call propose_plan)"
    );
    assert_eq!(stands("open", Some("running"), false, none()), "open");
    assert_eq!(stands("open", Some("succeeded"), false, none()), "ready");
    assert_eq!(stands("open", Some("succeeded"), false, None), "ready");
    let open = stands("open", Some("succeeded"), false, of(&["merged", "open"]));
    assert_eq!(open, "ready");
    let merged = stands("open", Some("failed"), false, of(&["merged", "merged"]));
    assert_eq!(merged, "finished, merged");
    // A repository with work in none keeps an open one unfinished, but not one that was settled.
    let left = || Some(pull_requests(&["merged"], 1, 0));
    assert_eq!(stands("open", Some("succeeded"), false, left()), "ready");
    assert_eq!(stands("done", None, false, left()), "finished, merged");
    assert_eq!(stands("done", None, false, none()), "finished");
    assert_eq!(stands("done", None, false, None), "finished");
    assert_eq!(stands("done", None, false, of(&["closed"])), "finished");
    // Nor is one with commits after its last.
    let after = || Some(pull_requests(&["merged"], 0, 2));
    assert_eq!(stands("done", None, false, after()), "done");
    assert_eq!(stands("open", Some("succeeded"), false, after()), "ready");
    assert_eq!(
        stands("abandoned", None, false, of(&["merged"])),
        "abandoned"
    );
}
