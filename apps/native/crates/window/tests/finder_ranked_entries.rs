#![cfg(feature = "wip-finder")]
//! What changed in the entries, as the ranking worker is sent them (`tests/renderer/features/finder/rankedEntries.test.tsx`):
//! the cases of `what changed in the entries`, which call only `held`'s functions. The cases of `ranking as the catalog
//! is read again` run the ranking hook (`useRanked`) against a stand-in worker, which is not ported: each is here as its
//! part that asks what the hook is to send the worker (`ranked`'s `given` and what follows from it); the ranking itself and
//! the worker's replies are the model's.

use althar_window::features::finder::held::{
    EntryChanges, changes_to, entries_of, nothing_held, same, with_changes,
};
use althar_window::features::finder::model::{Act, Entry, Go, IconName, Kind};
use althar_window::features::finder::ranked::{Given, changes_to_send, for_new_worker, given};
use serde_json::json;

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

#[test]
fn tells_entries_that_share_an_id_apart_by_which_of_them_each_is() {
    let one = entry("x", "One");
    let two = entry("x", "Two");
    let changes = changes_to(&nothing_held(), &[one.clone(), two.clone()]).expect("changes");
    assert_eq!(
        changes.order.as_deref(),
        Some(&["x".to_owned(), "x\u{0}1".to_owned()][..])
    );
    let held = with_changes(&nothing_held(), &changes as &EntryChanges);
    assert_eq!(entries_of(&held), [one, two]);
    assert_eq!(
        changes_to(&held, &[entry("x", "One"), entry("x", "Two")]),
        None
    );
}

#[test]
fn reads_values_alike_all_the_way_down_and_tells_apart_any_that_differ() {
    assert!(same(
        &json!({ "a": [1, { "b": "c" }] }),
        &json!({ "a": [1, { "b": "c" }] })
    ));
    assert!(!same(
        &json!({ "a": [1, { "b": "c" }] }),
        &json!({ "a": [1, { "b": "d" }] })
    ));
    // `same({ a: 1 }, { a: 1, b: undefined })` is false in the renderer, where a field may be undefined and present;
    // a JSON value has no such field, so that case has nothing to say here. A field that is null stands for it.
    assert!(!same(&json!({ "a": 1 }), &json!({ "a": 1, "b": null })));
    assert!(!same(
        &json!({ "a": 1, "c": 2 }),
        &json!({ "a": 1, "b": 2 })
    ));
    assert!(!same(&json!([1, 2]), &json!([1, 2, 3])));
    assert!(!same(&json!([1]), &json!({ "0": 1 })));
    assert!(!same(&json!(null), &json!({})));
    assert!(same(&json!("a"), &json!("a")));
}

fn catalog() -> Vec<Entry> {
    let task = |slug: &str| Go::Task {
        slug: slug.to_owned(),
        at: None,
    };
    vec![
        Entry {
            facts: Some(vec!["#845".to_owned()]),
            acts: Some(vec![Act {
                id: "open".to_owned(),
                title: "Open".to_owned(),
                icon: IconName::Arrow,
                go: task("a"),
                shortcut: None,
                danger: None,
            }]),
            ..entry("a", "Retry checkout deliveries")
        },
        entry("b", "Compact the database"),
        entry("c", "Rate-limit refunds"),
    ]
}

fn keys(order: &[&str]) -> Option<Vec<String>> {
    Some(order.iter().map(|key| (*key).to_owned()).collect())
}

#[test]
fn sends_the_entries_once_and_nothing_again_for_a_catalog_read_again_unchanged() {
    let first = Given::first(&catalog());
    // The worker is sent them all, once.
    let sent = changes_to_send(&first, 0).expect("sent");
    assert_eq!(
        sent.put,
        catalog()
            .into_iter()
            .map(|one| (one.id.clone(), one))
            .collect::<Vec<_>>()
    );
    assert_eq!(sent.order, keys(&["a", "b", "c"]));
    // Read again, unchanged: nothing to send, and the version stands.
    let again = given(&first, &catalog());
    assert_eq!(again.version, first.version);
    assert_eq!(changes_to_send(&again, first.version), None);
}

#[test]
fn sends_only_an_entry_that_changed_and_ranks_again() {
    let first = Given::first(&catalog());
    let changed: Vec<Entry> = catalog()
        .into_iter()
        .map(|one| {
            if one.id == "c" {
                Entry {
                    title: "Rate-limit the database".to_owned(),
                    ..one
                }
            } else {
                one
            }
        })
        .collect();
    let next = given(&first, &changed);
    // What is ranked moves on (the hook is pending until the worker answers for it).
    assert_ne!(next.version, first.version);
    let sent = changes_to_send(&next, first.version).expect("sent");
    assert_eq!(sent.put, [("c".to_owned(), changed[2].clone())]);
    assert_eq!(sent.order, None);
}

#[test]
fn sends_the_order_where_entries_come_go_or_move_and_the_worker_holds_just_those() {
    let first = Given::first(&catalog());
    let [a, b, c]: [Entry; 3] = catalog().try_into().expect("three");
    let d = entry("d", "Database backups");
    let next = given(&first, &[c.clone(), d.clone(), a.clone()]);
    let sent = changes_to_send(&next, first.version).expect("sent");
    assert_eq!(sent.put, [("d".to_owned(), d.clone())]);
    assert_eq!(sent.order, keys(&["c", "d", "a"]));
    // The worker holds just those.
    let worker = with_changes(&with_changes(&nothing_held(), &all_of_given(&first)), sent);
    assert_eq!(entries_of(&worker), [c, d, a.clone()]);
    let last = given(&next, &[a.clone(), b.clone()]);
    let sent = changes_to_send(&last, next.version).expect("sent");
    let worker = with_changes(&worker, sent);
    assert_eq!(entries_of(&worker), [a, b]);
}

fn all_of_given(given: &Given) -> EntryChanges {
    for_new_worker(&given.held).expect("held")
}

#[test]
fn sends_a_worker_started_again_all_that_the_last_one_held() {
    let held = Given::first(&catalog());
    let all = for_new_worker(&held.held).expect("all");
    let second = with_changes(&nothing_held(), &all);
    assert_eq!(entries_of(&second), catalog());
    // A worker started before anything is held is sent nothing.
    assert_eq!(for_new_worker(&nothing_held()), None);
}
