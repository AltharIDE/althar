#![cfg(feature = "wip-finder")]
//! What changed in the entries, as the ranking worker is sent them (`tests/renderer/features/finder/rankedEntries.test.tsx`):
//! the cases of `what changed in the entries`, which call only `held`'s functions. The cases of `ranking as the catalog
//! is read again` run the ranking hook (`useRanked`) against a stand-in worker, which is not ported.

use althar_window::features::finder::held::{
    EntryChanges, changes_to, entries_of, nothing_held, same, with_changes,
};
use althar_window::features::finder::model::{Entry, Go, IconName, Kind};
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
