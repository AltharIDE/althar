#![cfg(feature = "wip-finder")]
//! How the finder ranks what it finds (`tests/renderer/features/finder/searchRanking.test.ts`).

use althar_contract::SearchDocument;
use althar_window::features::finder::entries::{Borrowed, entries_for};
use althar_window::features::finder::matching::passage_of;
use althar_window::features::finder::model::{
    Ask, Context, Entry, Found, Go, IconName, Kind, Use, recent, search,
};
use serde_json::json;

/// `Date.now()`, as the test has it.
const NOW: f64 = 1_790_000_000_000.0;

fn context() -> Context {
    Context {
        project: Some("p1".to_owned()),
        task: None,
        projects: Vec::new(),
        usage: Default::default(),
    }
}

fn entry(id: &str, title: &str) -> Entry {
    Entry::new(
        id,
        Kind::Task,
        title,
        IconName::Work,
        Go::Task {
            slug: id.to_owned(),
            at: None,
        },
    )
}

fn ids<'a>(found: &[Found<'a>]) -> Vec<&'a str> {
    found.iter().map(|one| one.entry.id.as_str()).collect()
}

#[test]
fn ranks_exact_keys_ahead_of_habit_supports_initials_and_keeps_ties_stable() {
    let mut keyed = entry("c", "Something unrelated");
    keyed.keys = Some(vec!["DEV-58".to_owned()]);
    let entries = vec![
        entry("b", "Search task files"),
        entry("a", "Search task files"),
        keyed,
    ];
    let mut used = context();
    used.usage.insert(
        "a".to_owned(),
        Use {
            n: 100_000.0,
            at: NOW,
        },
    );
    let found = search(&entries, "DEV-58", &used, &Ask::default(), NOW);
    assert_eq!(found.first().map(|one| one.entry.id.as_str()), Some("c"));
    let found = search(&entries, "stf", &context(), &Ask::default(), NOW);
    assert_eq!(ids(&found), ["a", "b"]);
    let found = search(&entries, "search", &context(), &Ask::default(), NOW);
    assert_eq!(ids(&found), ["a", "b"]);
}

fn finds_a_pull_request_by_its_number_in_a_question(key: &str) {
    let mut pull = entry("pull", "Retry checkout deliveries");
    pull.kind = Kind::Pull;
    pull.keys = Some(vec!["#845".to_owned()]);
    let entries = [pull];
    let ask = Ask {
        any: Some(true),
        ..Ask::default()
    };
    let found = search(&entries, &format!("Where is {key}?"), &context(), &ask, NOW);
    assert_eq!(
        found
            .iter()
            .map(|one| (one.entry.id.as_str(), one.exact))
            .collect::<Vec<_>>(),
        [("pull", key == "#845")]
    );
}

#[test]
fn finds_a_pull_request_by_its_number_in_a_question_845() {
    finds_a_pull_request_by_its_number_in_a_question("#845");
}

#[test]
fn finds_a_pull_request_by_its_number_in_a_question_84() {
    finds_a_pull_request_by_its_number_in_a_question("#84");
}

#[test]
fn shows_the_words_around_a_deep_note_match() {
    let text = format!(
        "{}Never rebase a published branch.",
        "Earlier words. ".repeat(30)
    );
    let found = passage_of(&text, &["rebase"], 60).expect("a passage");
    assert!(
        found
            .iter()
            .any(|one| one.hit && one.text.contains("rebase"))
    );
    let shown: String = found.iter().map(|one| one.text.as_str()).collect();
    assert!(shown.len() < text.len());
}

#[test]
fn lists_the_tasks_changed_last_under_recent_and_says_where_a_pull_request_or_an_issue_stands() {
    let mut old = entry("old", "Old");
    old.ago = Some(9000.0);
    let mut new = entry("new", "New");
    new.ago = Some(5.0);
    let mut mid = entry("mid", "Mid");
    mid.ago = Some(300.0);
    let entries = [old, new, mid];
    let listed = recent(&entries, &context(), 2, NOW);
    assert_eq!(
        listed.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(),
        ["new", "mid"]
    );
    let doc = |id: &str, kind: &str, state: &str| -> SearchDocument {
        serde_json::from_value(json!({
            "id": id, "kind": kind, "projectId": "p1", "threadId": "t", "taskId": null, "itemId": null,
            "title": id, "body": "", "ref": id, "url": null, "changedAt": "2026-09-29T12:00:00.000Z",
            "state": state,
        }))
        .expect("a document")
    };
    let stands = entries_for(
        &[
            doc("a", "pull", "merged"),
            doc("b", "pull", "draft"),
            doc("c", "pull", "closed"),
            doc("d", "issue", "In Progress"),
            doc("e", "issue", ""),
        ],
        &[],
        &context(),
        &[],
        None,
        &Borrowed::default(),
        NOW,
    );
    assert_eq!(
        stands
            .iter()
            .filter(|one| one.id.len() == 1)
            .map(|one| one.stand.as_ref().map(|stand| stand.word.as_str()))
            .collect::<Vec<_>>(),
        [
            Some("Merged"),
            Some("Draft"),
            Some("Closed"),
            Some("In Progress"),
            None
        ]
    );
}
