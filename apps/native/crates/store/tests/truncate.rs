//! TanStack DB's cases of a collection's synced rows under its optimistic ones as its sync truncates, held to this
//! store, and the store's own rules of where an ordered part begins (packages/client-store/tests/store/tanstack.test.ts,
//! one for one). Held to this store, a sync transaction is a batch of the feed or a read, a truncate a log the workspace
//! can't go on with, an optimistic mutation a press, and a transaction settling the workspace naming the press's
//! command. The cases ported are TanStack DB's (@tanstack/db 1.0.0-rc.1.7, packages/db/tests/collection-truncate.test.ts),
//! under its licence, MIT, Copyright (c) 2025 Kyle Mathews, which the TypeScript file carries whole.

mod support;

use althar_store::store::{Press, Store};
use althar_store::wire::HeardEvent;
use support::*;

fn truncated() -> HeardEvent {
    restarted(PROJECT, "moved", None)
}

fn members_of(store: &Store, name: &str) -> Vec<String> {
    titles_of(store, name)
}

fn open_name() -> String {
    format!("open:{PROJECT}")
}

fn items_name() -> String {
    format!("items:{THREAD}")
}

fn press(n: i64, edits: Vec<althar_store::store::Edit>) -> Press {
    Press {
        command_id: command_of(n),
        edits,
    }
}

// A truncate.

#[test]
fn a_truncate_keeps_a_press_made_before_it_through_the_read_that_follows_until_what_the_press_caused_arrives()
 {
    let mut store = Store::new();
    store.hold(&items().key);
    store.watching([THREAD.to_owned()]);
    store.read(
        &[items()],
        answer(5, vec![range(vec![item("item_1", 1, 5)]).version(1)]),
        0,
        None,
    );
    store.press(press(1, vec![sending(&item("item_mine", 2, 5), false)]), 0);
    store.heard(vec![truncated()], 1);
    store.read(
        &[items()],
        answer(6, vec![range(vec![item("item_1", 1, 5)]).version(1)]),
        2,
        None,
    );
    assert_eq!(members_of(&store, &items_name()), ["item_1", "item_mine"]);
    store.heard(
        vec![
            said(7, &item("item_2", 2, 7))
                .command(&command_of(1))
                .heard(),
        ],
        3,
    );
    assert_eq!(members_of(&store, &items_name()), ["item_1", "item_2"]);
}

#[test]
fn a_truncate_drops_an_object_a_press_confirmed_that_the_read_after_it_no_longer_has() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_01", 5)])]),
        0,
        None,
    );
    store.heard(
        vec![
            changed(6)
                .command(&command_of(1))
                .objects(vec![card("task_02", 6)])
                .heard(),
        ],
        0,
    );
    store.heard(vec![truncated()], 1);
    store.read(
        &[open()],
        answer(7, vec![range(vec![card("task_01", 4)])]),
        2,
        None,
    );
    assert_eq!(members_of(&store, &open_name()), ["task_01"]);
}

#[test]
fn a_truncate_of_an_empty_collection_then_the_sync_of_a_press() {
    let mut store = Store::new();
    store.hold(&items().key);
    store.watching([THREAD.to_owned()]);
    store.read(
        &[items()],
        answer(5, vec![range(vec![]).version(1)]),
        0,
        None,
    );
    store.heard(vec![truncated()], 0);
    store.press(press(1, vec![sending(&item("item_mine", 1, 5), false)]), 1);
    store.read(
        &[items()],
        answer(5, vec![range(vec![]).version(1)]),
        2,
        None,
    );
    assert_eq!(members_of(&store, &items_name()), ["item_mine"]);
    store.heard(
        vec![
            said(6, &item("item_1", 1, 6))
                .command(&command_of(1))
                .heard(),
        ],
        3,
    );
    assert_eq!(members_of(&store, &items_name()), ["item_1"]);
}

#[test]
fn a_truncate_shows_a_presss_value_over_the_workspaces_while_the_press_is_held() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "server")])]),
        0,
        None,
    );
    store.press(press(1, vec![renaming("task_01", "pressed")]), 0);
    store.heard(vec![truncated()], 1);
    store.read(
        &[open()],
        answer(6, vec![range(vec![titled("task_01", 6, "server again")])]),
        2,
        None,
    );
    assert_eq!(members_of(&store, &open_name()), ["pressed"]);
}

#[test]
fn a_truncate_keeps_an_object_a_press_hides_hidden() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_01", 5), card("task_02", 5)])]),
        0,
        None,
    );
    store.press(press(1, vec![hiding("task_01")]), 0);
    store.heard(vec![truncated()], 1);
    store.read(
        &[open()],
        answer(6, vec![range(vec![card("task_01", 6), card("task_02", 6)])]),
        2,
        None,
    );
    assert_eq!(members_of(&store, &open_name()), ["task_02"]);
}

#[test]
fn several_truncates_in_a_row_what_the_last_read_says_stands() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_01", 5)])]),
        0,
        None,
    );
    store.heard(vec![truncated()], 1);
    store.heard(vec![truncated()], 1);
    store.read(
        &[open()],
        answer(6, vec![range(vec![card("task_02", 6)])]),
        2,
        None,
    );
    store.heard(vec![truncated()], 3);
    assert_eq!(members_of(&store, &open_name()), ["task_02"]);
    store.read(
        &[open()],
        answer(7, vec![range(vec![card("task_03", 7)])]),
        4,
        None,
    );
    assert_eq!(members_of(&store, &open_name()), ["task_03"]);
    assert!(!store.snapshot().collections[&open_name()].stale);
}

#[test]
fn a_truncate_with_a_press_settling_between_it_and_the_read() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        0,
        None,
    );
    store.press(press(1, vec![renaming("task_01", "new")]), 0);
    store.heard(vec![truncated()], 1);
    store.heard(
        vec![
            changed(6)
                .sequence(1)
                .command(&command_of(1))
                .objects(vec![titled("task_01", 6, "new")])
                .heard(),
        ],
        2,
    );
    assert!(store.snapshot().presses.is_empty());
    assert_eq!(members_of(&store, &open_name()), ["new"]);
    store.read(
        &[open()],
        answer(6, vec![range(vec![titled("task_01", 6, "new")])]),
        3,
        None,
    );
    assert_eq!(members_of(&store, &open_name()), ["new"]);
}

#[test]
fn a_truncate_then_a_new_press_on_the_same_object() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        0,
        None,
    );
    store.heard(vec![truncated()], 1);
    store.read(
        &[open()],
        answer(6, vec![range(vec![titled("task_01", 6, "read")])]),
        2,
        None,
    );
    store.press(press(1, vec![renaming("task_01", "pressed")]), 3);
    assert_eq!(members_of(&store, &open_name()), ["pressed"]);
}

// An ordered part.

fn tied(n: i64) -> althar_store::wire::FeedObject {
    settled_card(&format!("task_0{n}"), 5, "2026-01-02T00:00:00.000Z")
}

fn settled_name() -> String {
    format!("settled:{PROJECT}")
}

#[test]
fn an_ordered_part_ends_at_a_place_never_inside_a_tie_the_older_page_goes_on_from_it_with_nothing_twice_and_nothing_missed()
 {
    let mut store = Store::new();
    store.hold(&settled().key);
    let boundary = place!["2026-01-02T00:00:00.000Z", "task_04"];
    store.read(
        &[settled()],
        answer(
            5,
            vec![range(vec![tied(4), tied(5), tied(6)]).starting(boundary.clone())],
        ),
        0,
        None,
    );
    store.read(
        &[before(settled().key, boundary)],
        answer(5, vec![range(vec![tied(1), tied(2), tied(3)])]),
        0,
        None,
    );
    assert_eq!(
        members_of(&store, &settled_name()),
        [
            "task_01", "task_02", "task_03", "task_04", "task_05", "task_06"
        ]
    );
}

#[test]
fn an_ordered_part_holds_a_member_that_arrives_before_where_it_begins_and_shows_it_once_the_page_it_is_in_is_read()
 {
    let mut store = Store::new();
    store.hold(&settled().key);
    let boundary = place!["2026-01-02T00:00:00.000Z", "task_04"];
    store.read(
        &[settled()],
        answer(
            5,
            vec![range(vec![tied(4), tied(5)]).starting(boundary.clone())],
        ),
        0,
        None,
    );
    store.heard(
        vec![
            changed(6)
                .objects(vec![settled_card("task_02", 6, "2026-01-02T00:00:00.000Z")])
                .heard(),
        ],
        0,
    );
    assert_eq!(members_of(&store, &settled_name()), ["task_04", "task_05"]);
    store.read(
        &[before(settled().key, boundary)],
        answer(
            6,
            vec![range(vec![
                tied(1),
                settled_card("task_02", 6, "2026-01-02T00:00:00.000Z"),
            ])],
        ),
        0,
        None,
    );
    assert_eq!(
        members_of(&store, &settled_name()),
        ["task_01", "task_02", "task_04", "task_05"]
    );
}

#[test]
fn an_ordered_part_reads_its_newest_part_afresh_when_it_missed_a_change_dropping_the_older_pages_it_can_no_longer_vouch_for()
 {
    let mut store = Store::new();
    store.hold(&items().key);
    store.read(
        &[items()],
        answer(
            5,
            vec![
                range(vec![item("item_3", 3, 5)])
                    .starting(place![3])
                    .version(1),
            ],
        ),
        0,
        None,
    );
    store.read(
        &[before(items().key, place![3])],
        answer(
            5,
            vec![range(vec![item("item_1", 1, 5), item("item_2", 2, 5)]).version(1)],
        ),
        0,
        None,
    );
    assert!(store.snapshot().collections[&items_name()].whole);
    store.heard(vec![said(6, &item("item_4", 4, 6)).unsent().heard()], 0);
    store.read(
        &[items()],
        answer(
            6,
            vec![
                range(vec![item("item_3", 3, 5), item("item_4", 4, 6)])
                    .starting(place![3])
                    .version(1),
            ],
        ),
        0,
        None,
    );
    let read = store.snapshot().collections[&items_name()].clone();
    assert!(!read.whole);
    assert_eq!(titles(&read.members), ["item_3", "item_4"]);
}
