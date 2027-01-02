//! The store's own cases (packages/client-store/tests/store/store.test.ts), one for one.

mod support;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use althar_store::kept::Kept;
use althar_store::store::{CollectionView, Need, Press, Store, WAITS, Want};
use althar_store::testing::{MemoryKept, own_card};
use althar_store::wire::{CollectionKey, FeedPosition, KeptObject, ObjectKind};
use futures_lite::future::block_on;
use serde_json::Value;
use support::*;

fn view(store: &Store, name: &str) -> Option<Arc<CollectionView>> {
    store.snapshot().collections.get(name).cloned()
}

fn open_name() -> String {
    format!("open:{PROJECT}")
}

fn settled_name() -> String {
    format!("settled:{PROJECT}")
}

fn items_name() -> String {
    format!("items:{THREAD}")
}

/// How many times the store told its listeners.
fn told(store: &mut Store) -> Arc<AtomicUsize> {
    let told = Arc::new(AtomicUsize::new(0));
    let counting = told.clone();
    store.subscribe(move |_| {
        counting.fetch_add(1, Ordering::SeqCst);
    });
    told
}

/// Each title a card had, as each snapshot the store told of showed it.
fn seen(store: &mut Store, id: &'static str) -> Arc<Mutex<Vec<Option<String>>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seeing = seen.clone();
    store.subscribe(move |snapshot| {
        seeing
            .lock()
            .unwrap()
            .push(snapshot.cards.get(id).map(|card| title_of(card)));
    });
    seen
}

fn presses(store: &Store) -> Vec<String> {
    store.snapshot().presses.to_vec()
}

fn press(command_id: String, edits: Vec<althar_store::store::Edit>) -> Press {
    Press { command_id, edits }
}

fn card_title(store: &Store, id: &str) -> Option<String> {
    store.snapshot().cards.get(id).map(|card| title_of(card))
}

fn standing(store: &Store, log: &str) -> Option<FeedPosition> {
    store
        .positions()?
        .logs
        .into_iter()
        .find(|one| one.log == log)
}

/// A store holding a thread's items, read at cursor 10, and following the thread.
fn holding_thread(members: Vec<althar_store::wire::FeedObject>) -> Store {
    let mut store = Store::new();
    store.hold(&items().key);
    store.watching([THREAD.to_owned()]);
    store.read(
        &[items()],
        answer(10, vec![range(members).version(1)]),
        0,
        None,
    );
    store
}

#[test]
fn shows_a_collection_held_at_once_as_its_outline_until_it_is_read() {
    let mut store = Store::new();
    store.hold(&open().key);
    let outline = view(&store, &open_name()).unwrap();
    assert_eq!(
        (outline.read, outline.whole, outline.members.len()),
        (false, false, 0)
    );
    assert_eq!(store.needs(&open().key), newest(&open().key));
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_02", 4), card("task_01", 3)])]),
        0,
        None,
    );
    let read = view(&store, &open_name()).unwrap();
    assert_eq!(titles(&read.members), ["task_01", "task_02"]);
    assert_eq!((read.read, read.whole, read.stale), (true, true, false));
    assert_eq!(store.needs(&open().key), None);
}

#[test]
fn takes_a_batch_of_the_feed_whole_in_one_update() {
    let mut store = holding_thread(vec![item("item_1", 1, 9)]);
    let told = told(&mut store);
    store.heard(
        vec![
            said(11, &item("item_2", 2, 11)).heard(),
            said(12, &item("item_3", 3, 12)).heard(),
            changed(13).objects(vec![card("task_01", 13)]).heard(),
        ],
        0,
    );
    assert_eq!(told.load(Ordering::SeqCst), 1);
    assert_eq!(
        titles_of(&store, &items_name()),
        ["item_1", "item_2", "item_3"]
    );
    assert_eq!(
        store.snapshot().cards.get("task_01").map(|card| card.at()),
        Some(13)
    );
}

#[test]
fn keeps_the_newer_of_two_by_where_each_holds_for_and_what_went_gone_against_an_older_read() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "first")])]),
        0,
        None,
    );
    store.heard(
        vec![
            changed(6)
                .objects(vec![titled("task_01", 6, "second")])
                .heard(),
        ],
        0,
    );
    // A read made before the change lands after it: what it says of the card is older.
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "first")])]),
        0,
        None,
    );
    assert_eq!(titles_of(&store, &open_name()), ["second"]);
    // Asked before the card went, and answered after: what went stays gone.
    let asked = store.mark();
    store.heard(
        vec![changed(7).objects(vec![gone("card", "task_01", 7)]).heard()],
        0,
    );
    store.read(
        &[open()],
        answer(6, vec![range(vec![titled("task_01", 6, "second")])]),
        0,
        Some(asked),
    );
    assert!(view(&store, &open_name()).unwrap().members.is_empty());
}

#[test]
fn holds_a_card_the_workspace_worked_out_before_the_change_that_sends_it_as_new_as_that_change() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(8, vec![range(vec![titled("task_01", 8, "read")])]),
        0,
        None,
    );
    // The watcher read the card at 7, and says it moved with the change at 9.
    store.heard(
        vec![
            changed(9)
                .objects(vec![titled("task_01", 7, "sent")])
                .heard(),
        ],
        0,
    );
    assert_eq!(titles_of(&store, &open_name()), ["sent"]);
}

#[test]
fn lets_go_of_what_a_read_no_longer_has_within_the_part_it_read() {
    let mut store = holding_thread(vec![
        item("item_1", 1, 5),
        item("item_2", 2, 6),
        item("item_3", 3, 7),
    ]);
    // The newest page from 2: item 3 hidden meanwhile, item 1 before the page, so kept.
    store.read(
        &[items()],
        answer(
            12,
            vec![
                range(vec![item("item_2", 2, 6)])
                    .starting(place![2])
                    .version(1),
            ],
        ),
        0,
        None,
    );
    let read = view(&store, &items_name()).unwrap();
    assert_eq!(titles(&read.members), ["item_1", "item_2"]);
    assert!(read.whole);
}

#[test]
fn marks_what_a_change_touched_out_of_date_where_the_feed_sent_nothing_of_it_and_catches_it_up_from_there()
 {
    let mut store = Store::new();
    store.hold(&items().key);
    store.read(
        &[items()],
        answer(10, vec![range(vec![item("item_1", 1, 9)]).version(1)]),
        0,
        None,
    );
    // Not followed: the feed sends nothing of the thread's items.
    store.heard(
        vec![
            said(11, &item("item_2", 2, 11)).unsent().heard(),
            said(12, &item("item_3", 3, 12)).unsent().heard(),
        ],
        0,
    );
    assert!(view(&store, &items_name()).unwrap().stale);
    assert_eq!(
        store.needs(&items().key),
        wants_since(&items().key, 10, Some(1))
    );
    store.read(
        &[since(items().key, 10, Some(1))],
        answer(
            12,
            vec![changes(
                vec![item("item_2", 2, 11), item("item_3", 3, 12)],
                1,
            )],
        ),
        0,
        None,
    );
    let read = view(&store, &items_name()).unwrap();
    assert_eq!(titles(&read.members), ["item_1", "item_2", "item_3"]);
    assert!(!read.stale);
}

#[test]
fn takes_objects_sent_as_the_whole_of_what_a_followed_thread_moved_and_none_as_not_knowing() {
    let mut store = holding_thread(vec![item("item_1", 1, 9)]);
    // Sent with a later change of the batch: the first is given none, and the thread stays current.
    store.heard(
        vec![
            changed(11)
                .aggregate_type("user_input")
                .thread(THREAD)
                .objects(vec![])
                .heard(),
            said(12, &item("item_2", 2, 12)).heard(),
        ],
        0,
    );
    assert!(!view(&store, &items_name()).unwrap().stale);
    // A turn's change the workspace can't tell the items of: it comes with none, and the thread catches up.
    store.heard(
        vec![
            changed(13)
                .aggregate_type("provider_session")
                .thread(THREAD)
                .heard(),
        ],
        0,
    );
    assert!(view(&store, &items_name()).unwrap().stale);
}

#[test]
fn marks_a_read_that_lands_behind_the_feed_out_of_date_from_the_first_change_it_missed() {
    let mut store = Store::new();
    store.hold(&items().key);
    store.hold(&open().key);
    store.read(&[open()], answer(10, vec![range(vec![])]), 0, None);
    // The feed reaches 13, a change at 12 touching the thread, unfollowed; the thread's first read was made at 11. Each
    // is the next of the project's log; the workspace's order went on elsewhere between.
    store.heard(
        vec![
            changed(12)
                .sequence(11)
                .aggregate_type("user_input")
                .thread(THREAD)
                .heard(),
            changed(13)
                .sequence(12)
                .objects(vec![card("task_01", 13)])
                .heard(),
        ],
        0,
    );
    store.read(
        &[items()],
        answer(11, vec![range(vec![item("item_1", 1, 9)]).version(1)]),
        0,
        None,
    );
    assert!(view(&store, &items_name()).unwrap().stale);
    assert_eq!(
        store.needs(&items().key),
        wants_since(&items().key, 11, Some(1))
    );
    // One made after it is current.
    store.read(
        &[items()],
        answer(13, vec![range(vec![item("item_1", 1, 9)]).version(1)]),
        0,
        None,
    );
    assert!(!view(&store, &items_name()).unwrap().stale);
}

#[test]
fn reads_a_conversation_afresh_whose_version_moved() {
    let mut store = holding_thread(vec![item("item_1", 1, 9), item("item_2", 2, 10)]);
    store.heard(
        vec![
            changed(11)
                .aggregate_type("thread")
                .aggregate_id(THREAD)
                .thread(THREAD)
                .objects(vec![])
                .heard(),
        ],
        0,
    );
    assert_eq!(
        store.needs(&items().key),
        wants_since(&items().key, 10, Some(1))
    );
    store.read(
        &[since(items().key, 10, Some(1))],
        answer(11, vec![changes(vec![], 2)]),
        0,
        None,
    );
    assert!(!view(&store, &items_name()).unwrap().read);
    assert_eq!(store.needs(&items().key), newest(&items().key));
    store.read(
        &[items()],
        answer(11, vec![range(vec![item("item_1", 1, 9)]).version(2)]),
        0,
        None,
    );
    assert_eq!(titles_of(&store, &items_name()), ["item_1"]);
}

fn settled_at(n: i64) -> althar_store::wire::FeedObject {
    settled_card(
        &format!("task_0{n}"),
        5,
        &format!("2026-01-02T00:00:0{n}.000Z"),
    )
}

#[test]
fn reads_older_pages_back_to_the_start() {
    let mut store = Store::new();
    store.hold(&settled().key);
    let boundary = place!["2026-01-02T00:00:03.000Z", "task_03"];
    store.read(
        &[settled()],
        answer(
            5,
            vec![range(vec![settled_at(3), settled_at(4)]).starting(boundary.clone())],
        ),
        0,
        None,
    );
    assert!(!view(&store, &settled_name()).unwrap().whole);
    let older = store.older(&settled().key);
    assert_eq!(
        older,
        Some(Need {
            key: settled().key,
            want: Want::Older {
                before: boundary.clone()
            }
        })
    );
    store.read(
        &[before(settled().key, boundary)],
        answer(6, vec![range(vec![settled_at(1), settled_at(2)])]),
        0,
        None,
    );
    let read = view(&store, &settled_name()).unwrap();
    assert_eq!(
        titles(&read.members),
        ["task_01", "task_02", "task_03", "task_04"]
    );
    assert!(read.whole);
    assert_eq!(store.older(&settled().key), None);
}

#[test]
fn lets_what_it_holds_go_where_an_older_page_is_of_another_version_and_takes_none_of_what_it_holds_no_part_of()
 {
    let mut store = Store::new();
    store.hold(&items().key);
    // Before anything is read, an older page stands for nothing.
    store.read(
        &[before(items().key, place![5])],
        answer(9, vec![range(vec![item("item_1", 1, 9)]).version(1)]),
        0,
        None,
    );
    assert!(!view(&store, &items_name()).unwrap().read);
    store.read(
        &[items()],
        answer(
            10,
            vec![
                range(vec![item("item_5", 5, 10)])
                    .version(1)
                    .starting(place![5]),
            ],
        ),
        0,
        None,
    );
    // The conversation was rewritten meanwhile: what is held is of the version before, and its newest is read again.
    store.read(
        &[before(items().key, place![5])],
        answer(11, vec![range(vec![item("item_1", 1, 11)]).version(2)]),
        0,
        None,
    );
    assert!(!view(&store, &items_name()).unwrap().read);
    assert_eq!(store.needs(&items().key), newest(&items().key));
}

#[test]
fn marks_every_coordinator_held_out_of_date_by_a_change_to_every_project() {
    let mut store = Store::new();
    let coordinator = ask(CollectionKey::items("thread_c"));
    store.hold(&projects().key);
    store.hold(&coordinator.key);
    store.read(
        &[projects(), coordinator.clone()],
        answer(
            5,
            vec![
                range(vec![project_with(
                    PROJECT,
                    5,
                    ProjectMore {
                        coordinator: Some("thread_c"),
                        ..ProjectMore::default()
                    },
                )])
                .log(None),
                range(vec![]).version(1),
            ],
        ),
        0,
        None,
    );
    // A connection changed: what every coordinator says of it moves, and the feed can't say how.
    store.heard(
        vec![
            changed(6)
                .aggregate_type("connection")
                .aggregate_id("connection_1")
                .project(None)
                .log(HOME)
                .heard(),
        ],
        0,
    );
    assert!(view(&store, "items:thread_c").unwrap().stale);
    assert_eq!(
        store.needs(&coordinator.key),
        wants_since(&coordinator.key, 5, Some(1))
    );
}

#[test]
fn moves_a_card_that_settles_from_the_open_cards_to_the_settled_ones_in_the_same_update_with_no_read()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.hold(&settled().key);
    store.read(
        &[open(), settled()],
        answer(5, vec![range(vec![card("task_01", 5)]), range(vec![])]),
        0,
        None,
    );
    store.heard(
        vec![
            changed(6)
                .objects(vec![settled_card("task_01", 6, "2026-01-02T00:00:00.000Z")])
                .heard(),
        ],
        0,
    );
    assert!(view(&store, &open_name()).unwrap().members.is_empty());
    assert_eq!(titles_of(&store, &settled_name()), ["task_01"]);
}

#[test]
fn truncates_a_logs_collections_where_it_cant_go_on_showing_what_they_held_until_they_are_read_again()
 {
    let mut store = Store::new();
    let other = ask(CollectionKey::open(OTHER));
    store.hold(&open().key);
    store.hold(&other.key);
    store.read(
        &[open(), other.clone()],
        answer(
            5,
            vec![
                range(vec![card("task_01", 4), card("task_02", 5)]),
                range(vec![card_with(
                    "task_09",
                    5,
                    CardMore {
                        project_id: Some(OTHER),
                        ..CardMore::default()
                    },
                )])
                .log(Some(OTHER)),
            ],
        ),
        0,
        None,
    );
    let position = FeedPosition {
        log: PROJECT.into(),
        sequence: 20,
        checkpoint: Some("0".repeat(32)),
    };
    store.heard(vec![restarted(PROJECT, "too_old", Some(position))], 0);
    let truncated = view(&store, &open_name()).unwrap();
    assert_eq!((truncated.stale, truncated.members.len()), (true, 2));
    assert!(!view(&store, &format!("open:{OTHER}")).unwrap().stale);
    assert_eq!(store.needs(&open().key), newest(&open().key));
    assert_eq!(standing(&store, PROJECT).map(|one| one.sequence), Some(20));
    // Read again: what it holds now takes the place of all it held, in one update.
    let told = told(&mut store);
    store.read(
        &[open()],
        answer(6, vec![range(vec![card("task_03", 6)])]),
        0,
        None,
    );
    assert_eq!(told.load(Ordering::SeqCst), 1);
    assert_eq!(titles_of(&store, &open_name()), ["task_03"]);
}

#[test]
fn tells_who_waits_on_where_it_stands_of_each_batch_it_takes_in_though_nothing_a_screen_reads_moved()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_01", 5)])]),
        0,
        None,
    );
    let drawn = told(&mut store);
    let heard = Arc::new(AtomicUsize::new(0));
    let hearing = heard.clone();
    let stop = store.on_heard(move || {
        hearing.fetch_add(1, Ordering::SeqCst);
    });
    // Another project's change: nothing held moves, but the store stands further on.
    store.heard(
        vec![
            changed(6)
                .log(OTHER)
                .project(Some(OTHER))
                .aggregate_id("task_09")
                .objects(vec![])
                .heard(),
        ],
        0,
    );
    assert_eq!(
        (
            drawn.load(Ordering::SeqCst),
            heard.load(Ordering::SeqCst),
            store.cursor()
        ),
        (0, 1, 6)
    );
    store.stop_hearing(stop);
    store.heard(
        vec![
            changed(7)
                .log(OTHER)
                .project(Some(OTHER))
                .aggregate_id("task_09")
                .objects(vec![])
                .heard(),
        ],
        0,
    );
    assert_eq!(heard.load(Ordering::SeqCst), 1);
}

#[test]
fn reads_a_logs_collections_again_where_a_change_isnt_the_one_after_where_it_stands_and_goes_on_from_that_change()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_01", 5)])]),
        0,
        None,
    );
    let shows = |store: &Store| {
        (
            view(store, &open_name()).unwrap().stale,
            titles_of(store, &open_name()),
        )
    };
    // The one where it stands, heard again: passed over.
    store.heard(
        vec![
            changed(5)
                .objects(vec![titled("task_01", 5, "again")])
                .heard(),
        ],
        0,
    );
    assert_eq!(shows(&store), (false, vec!["task_01".to_owned()]));
    // One past the next: the log went on without the store. What it moved isn't taken from it; the log is read again.
    store.heard(
        vec![
            changed(8)
                .objects(vec![titled("task_01", 8, "skipped to")])
                .heard(),
        ],
        0,
    );
    assert_eq!(shows(&store), (true, vec!["task_01".to_owned()]));
    assert_eq!(store.needs(&open().key), newest(&open().key));
    assert_eq!(
        standing(&store, PROJECT),
        Some(FeedPosition {
            log: PROJECT.into(),
            sequence: 8,
            checkpoint: Some(checkpoint_of(8))
        })
    );
    store.read(
        &[open()],
        answer(8, vec![range(vec![titled("task_01", 8, "read again")])]),
        0,
        None,
    );
    // From there it goes on as the log does.
    store.heard(
        vec![
            changed(9)
                .objects(vec![titled("task_01", 9, "next")])
                .heard(),
        ],
        0,
    );
    assert_eq!(shows(&store), (false, vec!["next".to_owned()]));
}

#[test]
fn reads_a_logs_collections_again_where_a_change_says_another_history_back_under_where_it_stood_or_another_at_its_place()
 {
    for (sequence, checkpoint) in [(4, checkpoint_of(4)), (5, "0".repeat(32))] {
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
                    .objects(vec![titled("task_01", 6, "elsewhere")])
                    .sequence(sequence)
                    .checkpoint(&checkpoint)
                    .heard(),
            ],
            0,
        );
        assert_eq!(
            (
                view(&store, &open_name()).unwrap().stale,
                titles_of(&store, &open_name())
            ),
            (true, vec!["task_01".to_owned()])
        );
        assert_eq!(
            standing(&store, PROJECT),
            Some(FeedPosition {
                log: PROJECT.into(),
                sequence,
                checkpoint: Some(checkpoint)
            })
        );
    }
}

fn projections(card: i64, item: i64, project: i64) -> BTreeMap<String, i64> {
    BTreeMap::from([
        ("card".to_owned(), card),
        ("item".to_owned(), item),
        ("project".to_owned(), project),
    ])
}

#[test]
fn lets_go_of_a_kind_the_workspace_now_works_out_anew() {
    let mut store = Store::new();
    store.projections(&projections(1, 1, 1));
    store.hold(&open().key);
    store.hold(&projects().key);
    store.read(
        &[open(), projects()],
        answer(
            5,
            vec![
                range(vec![card("task_01", 5)]),
                range(vec![project(PROJECT, 5)]).log(None),
            ],
        ),
        0,
        None,
    );
    store.projections(&projections(2, 1, 1));
    assert!(!view(&store, &open_name()).unwrap().read);
    assert_eq!(store.snapshot().cards.len(), 0);
    assert_eq!(view(&store, "projects").unwrap().members.len(), 1);
}

#[test]
fn keeps_every_part_of_a_snapshot_that_did_not_change_and_tells_no_one_of_an_update_that_changed_nothing()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.hold(&items().key);
    store.watching([THREAD.to_owned()]);
    store.read(
        &[open(), items()],
        answer(
            5,
            vec![
                range(vec![card("task_01", 5)]),
                range(vec![item("item_1", 1, 5)]).version(1),
            ],
        ),
        0,
        None,
    );
    let before = store.snapshot();
    store.heard(vec![said(6, &item("item_2", 2, 6)).heard()], 0);
    let after = store.snapshot();
    assert!(!Arc::ptr_eq(&after, &before));
    assert!(Arc::ptr_eq(&after.cards, &before.cards));
    assert!(Arc::ptr_eq(
        &after.collections[&open_name()],
        &before.collections[&open_name()]
    ));
    assert!(Arc::ptr_eq(
        &after.items[THREAD]["item_1"],
        &before.items[THREAD]["item_1"]
    ));
    let told = told(&mut store);
    // Heard already: the same change again moves nothing.
    store.heard(vec![said(6, &item("item_2", 2, 6)).heard()], 0);
    store.read(
        &[open()],
        answer(6, vec![range(vec![card("task_01", 5)])]),
        0,
        None,
    );
    assert_eq!(told.load(Ordering::SeqCst), 0);
    assert!(Arc::ptr_eq(&store.snapshot(), &after));
}

#[test]
fn names_the_workspace_and_where_each_log_stood_from_its_first_read_and_keeps_them_from_the_feed_on()
 {
    let mut store = Store::new();
    assert_eq!(store.positions(), None);
    store.hold(&open().key);
    store.read(&[open()], answer(5, vec![range(vec![])]), 0, None);
    assert_eq!(
        store.positions().map(|positions| positions.workspace_id),
        Some(HOME.to_owned())
    );
    store.heard(
        vec![changed(6).objects(vec![card("task_01", 6)]).heard()],
        0,
    );
    store.read(&[open()], answer(4, vec![range(vec![])]), 0, None);
    assert_eq!(standing(&store, PROJECT).map(|one| one.sequence), Some(6));
}

#[test]
fn keeps_what_it_holds_between_runs_and_opens_on_it() {
    let mut store = holding_thread(vec![item("item_1", 1, 9)]);
    store.heard(
        vec![changed(11).objects(vec![card("task_01", 11)]).heard()],
        0,
    );
    let kept = MemoryKept::new();
    block_on(kept.write(store.keep())).unwrap();
    let mut again = Store::new();
    if let Some(state) = block_on(kept.read()).unwrap() {
        again.restore(state);
    }
    again.hold(&items().key);
    assert_eq!(titles_of(&again, &items_name()), ["item_1"]);
    assert_eq!(again.needs(&items().key), None);
    assert_eq!(again.positions(), store.positions());
    assert_eq!(
        again.snapshot().cards.get("task_01").map(|card| card.at()),
        Some(11)
    );
    // Put back, it has nothing more to keep.
    assert!(!again.unkept());
}

#[test]
fn keeps_what_changed_since_it_was_last_kept_whole_the_first_time_then_what_was_put_and_what_went_by_key_and_name()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.hold(&projects().key);
    store.read(
        &[open(), projects()],
        answer(
            5,
            vec![
                range(vec![card("task_01", 5), card("task_02", 5)]),
                range(vec![project(PROJECT, 5)]).log(None),
            ],
        ),
        0,
        None,
    );
    let first = store.keep();
    assert!(first.whole);
    assert_eq!((first.objects.len(), first.collections.len()), (3, 2));
    assert!(!store.unkept());
    // Held and not yet read, a collection has nothing to keep.
    store.hold(&items().key);
    assert!(!store.unkept());
    store.heard(
        vec![
            changed(6)
                .objects(vec![
                    gone("card", "task_01", 6),
                    titled("task_02", 6, "renamed"),
                ])
                .heard(),
        ],
        0,
    );
    // A change it couldn't follow leaves open out of date; projects, forgotten, goes.
    store.heard(vec![changed(7).aggregate_id("task_03").heard()], 0);
    store.release(&projects().key);
    store.forget(&projects().key);
    let next = store.keep();
    assert!(!next.whole);
    assert_eq!(
        next.objects
            .iter()
            .map(|one| one.object.id().to_owned())
            .collect::<Vec<_>>(),
        ["task_02"]
    );
    assert_eq!(
        next.objects_gone,
        ["card:task_01".to_owned(), format!("project:{PROJECT}")]
    );
    assert_eq!(
        next.collections
            .iter()
            .map(|one| one.key.of())
            .collect::<Vec<_>>(),
        ["open"]
    );
    assert_eq!(next.collections_gone, ["projects"]);
    assert_eq!(next.cursor, 7);
    // A write that failed: the next is whole again.
    store.keep_again_whole();
    assert!(store.keep().whole);
}

#[test]
fn keeps_a_collection_again_only_where_what_it_keeps_of_it_moved() {
    let mut store = Store::new();
    store.hold(&items().key);
    store.read(
        &[items()],
        answer(
            10,
            vec![
                range(vec![item("item_5", 5, 10)])
                    .version(1)
                    .starting(place![5]),
            ],
        ),
        0,
        None,
    );
    store.keep();
    // The same read again, landing twice: nothing to keep.
    store.read(
        &[items()],
        answer(
            10,
            vec![
                range(vec![item("item_5", 5, 10)])
                    .version(1)
                    .starting(place![5]),
            ],
        ),
        0,
        None,
    );
    assert!(!store.unkept());
    // Read from further back, it is kept again.
    store.read(
        &[items()],
        answer(
            10,
            vec![
                range(vec![item("item_4", 4, 10), item("item_5", 5, 10)])
                    .version(1)
                    .starting(place![4]),
            ],
        ),
        0,
        None,
    );
    let kept: Vec<_> = store
        .keep()
        .collections
        .into_iter()
        .map(|one| one.from.map(|from| (*from).clone()))
        .collect();
    assert_eq!(kept, [Some(place![4])]);
}

#[test]
fn opens_on_what_was_kept_before_anything_was_read_and_reads_it_all() {
    let mut store = Store::new();
    store.hold(&open().key);
    let kept = store.keep();
    assert_eq!((kept.positions.clone(), kept.collections.len()), (None, 0));
    let mut again = Store::new();
    again.restore(kept.into_state());
    again.hold(&open().key);
    assert_eq!(
        (again.positions(), again.needs(&open().key)),
        (None, newest(&open().key))
    );
}

#[test]
fn keeps_in_memory_what_each_write_changed_and_gives_back_all_of_it() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_01", 5), card("task_02", 5)])]),
        0,
        None,
    );
    let kept = MemoryKept::new();
    block_on(kept.write(store.keep())).unwrap();
    store.heard(
        vec![changed(6).objects(vec![gone("card", "task_01", 6)]).heard()],
        0,
    );
    block_on(kept.write(store.keep())).unwrap();
    kept.fail_next();
    assert!(block_on(kept.write(store.keep())).is_err());
    let state = block_on(kept.read()).unwrap().unwrap();
    assert_eq!(state.cursor, 6);
    assert_eq!(
        state
            .objects
            .iter()
            .map(|one| one.object.id().to_owned())
            .collect::<Vec<_>>(),
        ["task_02"]
    );
    assert_eq!(kept.writes(), 2);
    block_on(kept.clear()).unwrap();
    assert!(block_on(kept.read()).unwrap().is_none());
}

#[test]
fn takes_where_it_stands_from_the_first_read_to_land_so_one_asked_before_it_that_lands_after_is_behind()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.hold(&projects().key);
    let older = store.mark();
    let newer = store.mark();
    // The projects, read at 9, land first; the open cards, read at 5, after: a change between touched them.
    store.read(
        &[projects()],
        answer(9, vec![range(vec![project(PROJECT, 9)]).log(None)]),
        0,
        Some(newer),
    );
    assert_eq!(store.cursor(), 9);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "before")])]),
        0,
        Some(older),
    );
    assert!(view(&store, &open_name()).unwrap().stale);
    assert_eq!(store.needs(&open().key), newest(&open().key));
}

#[test]
fn shows_a_thread_or_a_project_the_workspace_has_none_of_as_missing_not_as_empty_and_asks_again_once_its_held_anew()
 {
    use althar_store::wire::CollectionRead;
    let mut store = holding_thread(vec![item("item_1", 1, 9)]);
    store.read(
        &[items()],
        answer(11, vec![CollectionRead::NotFound]),
        0,
        None,
    );
    let missing = view(&store, &items_name()).unwrap();
    assert_eq!(
        (missing.read, missing.missing, missing.members.len()),
        (false, true, 0)
    );
    assert!(store.snapshot().items.get(THREAD).is_none());
    assert_eq!(store.needs(&items().key), None);
    // A change that touches it: it may be there now.
    store.heard(vec![said(12, &item("item_2", 1, 12)).unsent().heard()], 0);
    assert_eq!(store.needs(&items().key), newest(&items().key));
    store.read(
        &[items()],
        answer(12, vec![CollectionRead::NotFound]),
        0,
        None,
    );
    store.release(&items().key);
    store.hold(&items().key);
    assert!(!view(&store, &items_name()).unwrap().missing);
    assert_eq!(
        store.needs(&items().key).map(|need| need.want),
        Some(Want::Newest)
    );
    // An older page of one gone: its newest is read.
    store.read(
        &[items()],
        answer(
            13,
            vec![
                range(vec![item("item_3", 3, 13)])
                    .starting(place![3])
                    .version(1),
            ],
        ),
        0,
        None,
    );
    store.read(
        &[before(items().key, place![3])],
        answer(14, vec![CollectionRead::NotFound]),
        0,
        None,
    );
    assert!(!view(&store, &items_name()).unwrap().read);
}

#[test]
fn shows_a_read_that_failed_or_was_answered_in_a_way_it_does_not_know_as_failed_until_one_lands() {
    use althar_store::wire::CollectionRead;
    let mut store = Store::new();
    store.hold(&open().key);
    store.hold(&projects().key);
    let sent = store.mark();
    store.failed(&[open()], sent);
    let failed = view(&store, &open_name()).unwrap();
    assert_eq!((failed.failed, failed.read), (true, false));
    store.read(
        &[open(), projects()],
        answer(
            5,
            vec![range(vec![card("task_01", 5)]), CollectionRead::Unknown],
        ),
        0,
        None,
    );
    assert_eq!(
        (
            view(&store, &open_name()).unwrap().failed,
            view(&store, "projects").unwrap().failed
        ),
        (false, true)
    );
    store.stuck(&open().key);
    assert!(view(&store, &open_name()).unwrap().failed);
    // Fewer answered than asked: what wasn't is failed.
    store.read(
        &[open(), items()],
        answer(6, vec![range(vec![card("task_01", 5)])]),
        0,
        None,
    );
    assert!(!view(&store, &open_name()).unwrap().failed);
    assert!(view(&store, &items_name()).is_none());
}

#[test]
fn forgets_what_was_said_gone_once_no_read_under_way_can_land_older() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_01", 5)])]),
        0,
        None,
    );
    let sent = store.mark();
    store.heard(
        vec![changed(6).objects(vec![gone("card", "task_01", 6)]).heard()],
        0,
    );
    // A read asked at 5 may still land with it: it is kept as gone.
    assert_eq!(store.kept_gone(), 1);
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_01", 5)])]),
        0,
        Some(sent),
    );
    assert!(view(&store, &open_name()).unwrap().members.is_empty());
    assert_eq!(store.kept_gone(), 0);
}

#[test]
fn starts_over_where_the_order_may_have_gone_back_every_collection_read_again_takes_the_place_of_what_it_held()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.hold(&items().key);
    store.read(
        &[open(), items()],
        answer(
            50,
            vec![
                range(vec![card("task_01", 50)]),
                range(vec![item("item_1", 1, 50)]).version(1),
            ],
        ),
        0,
        None,
    );
    store.heard(vec![restarted(PROJECT, "elsewhere", None)], 0);
    assert_eq!(store.cursor(), 0);
    assert_eq!(store.needs(&items().key), newest(&items().key));
    // The other database's order is behind: what it reads still takes the place of what was held.
    store.read(
        &[open(), items()],
        answer(
            3,
            vec![
                range(vec![card("task_02", 3)]),
                range(vec![item("item_9", 1, 3)]).version(1),
            ],
        ),
        0,
        None,
    );
    assert_eq!(titles_of(&store, &open_name()), ["task_02"]);
    assert_eq!(titles_of(&store, &items_name()), ["item_9"]);
    // Refused whole: it stands nowhere until a read says where.
    store.start_over();
    assert_eq!(store.positions(), None);
    assert!(view(&store, &open_name()).unwrap().stale);
    store.read(
        &[open()],
        answer(4, vec![range(vec![card("task_02", 4)])]),
        0,
        None,
    );
    assert_eq!(
        (
            store.positions().map(|positions| positions.workspace_id),
            store.cursor()
        ),
        (Some(HOME.to_owned()), 4)
    );
}

#[test]
fn forgets_a_board_kept_unheld_with_the_cards_only_it_held_and_a_thread_with_all_its_items() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.hold(&settled().key);
    store.hold(&items().key);
    store.read(
        &[open(), settled(), items()],
        answer(
            5,
            vec![
                range(vec![
                    althar_store::testing::object(own_card(PROJECT, 5, vec![])),
                    card("task_01", 5),
                ]),
                range(vec![settled_card("task_02", 5, "2026-01-02T00:00:00.000Z")]),
                range(vec![
                    item("item_1", 1, 5),
                    item_with(
                        "item_2",
                        2,
                        5,
                        ItemMore {
                            withdrawn: true,
                            ..ItemMore::default()
                        },
                    ),
                ])
                .version(1),
            ],
        ),
        0,
        None,
    );
    // One of no collection, as the feed brings a call on a task no board shows.
    let mut stray = own_card(PROJECT, 6, vec![]);
    stray["id"] = Value::String("task_09".into());
    store.heard(
        vec![
            changed(6)
                .objects(vec![althar_store::testing::object(stray)])
                .heard(),
        ],
        0,
    );
    for key in [open().key, items().key] {
        store.release(&key);
        store.forget(&key);
    }
    let mut cards: Vec<String> = store.snapshot().cards.keys().cloned().collect();
    cards.sort();
    assert_eq!(cards, ["task_02", "task_09"]);
    assert_eq!(store.snapshot().items.len(), 0);
    assert_eq!(
        store
            .snapshot()
            .collections
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        [settled_name()]
    );
    // Held, it is never forgotten.
    store.forget(&settled().key);
    assert_eq!(store.snapshot().collections.len(), 1);
}

// Presses.

#[test]
fn presses_show_at_once_and_let_go_in_the_update_that_brings_what_they_caused() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        0,
        None,
    );
    let command_id = command_of(1);
    store.press(
        press(command_id.clone(), vec![renaming("task_01", "new")]),
        0,
    );
    assert_eq!(titles_of(&store, &open_name()), ["new"]);
    store.answered(&command_id, 1);
    assert_eq!(presses(&store), std::slice::from_ref(&command_id));
    let seen = seen(&mut store, "task_01");
    store.heard(
        vec![
            changed(6)
                .command(&command_id)
                .objects(vec![titled("task_01", 6, "new")])
                .heard(),
        ],
        2,
    );
    // Let go with what the workspace said: nothing between shows neither, nor both.
    assert_eq!(*seen.lock().unwrap(), [Some("new".to_owned())]);
    assert!(presses(&store).is_empty());
}

#[test]
fn presses_show_over_what_the_workspace_says_meanwhile_worked_out_from_it() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        0,
        None,
    );
    store.press(press(command_of(1), vec![renaming("task_01", "new")]), 0);
    // Its agent settles it meanwhile: shown settled, and renamed.
    let settled = card_with(
        "task_01",
        6,
        CardMore {
            title: Some("old"),
            settled_at: Some("2026-01-02T00:00:00.000Z"),
            ..CardMore::default()
        },
    );
    store.heard(vec![changed(6).objects(vec![settled]).heard()], 1);
    let shown = store.snapshot().cards.get("task_01").cloned().unwrap();
    assert_eq!(
        (title_of(&shown), shown.settled()),
        ("new".to_owned(), true)
    );
}

#[test]
fn presses_let_go_by_what_a_change_naming_them_made_never_by_a_read_or_a_change_that_only_holds_for_later()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        0,
        None,
    );
    store.press(press(command_of(1), vec![renaming("task_01", "new")]), 0);
    store.heard(
        vec![
            changed(7)
                .sequence(6)
                .aggregate_type("task")
                .command(&command_of(1))
                .objects(vec![])
                .heard(),
        ],
        1,
    );
    // Sent with a later change, made before the one that named the press: it holds for later, but doesn't show it.
    store.heard(
        vec![
            changed(8)
                .sequence(7)
                .objects(vec![titled("task_01", 6, "old")])
                .heard(),
        ],
        2,
    );
    assert_eq!(presses(&store), [command_of(1)]);
    store.heard(
        vec![
            changed(9)
                .sequence(8)
                .objects(vec![titled("task_01", 9, "new")])
                .heard(),
        ],
        3,
    );
    assert!(presses(&store).is_empty());
    // Sent with a change naming it, made before that change, as a card the workspace worked out then said moved.
    store.press(press(command_of(2), vec![renaming("task_01", "newer")]), 4);
    store.heard(
        vec![
            changed(11)
                .sequence(9)
                .aggregate_type("task")
                .command(&command_of(2))
                .objects(vec![])
                .heard(),
        ],
        5,
    );
    store.heard(
        vec![
            changed(12)
                .sequence(10)
                .command(&command_of(2))
                .objects(vec![titled("task_01", 10, "newer")])
                .heard(),
        ],
        6,
    );
    assert!(presses(&store).is_empty());
}

#[test]
fn presses_are_held_once_by_their_command_and_what_is_said_of_one_not_held_changes_nothing() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![card("task_01", 5)])]),
        0,
        None,
    );
    store.press(press(command_of(1), vec![renaming("task_01", "first")]), 0);
    store.press(press(command_of(1), vec![renaming("task_01", "again")]), 0);
    assert_eq!(titles_of(&store, &open_name()), ["first"]);
    let snapshot = store.snapshot();
    store.answered(&command_of(2), 1);
    store.lost(&command_of(2), 1);
    store.release(&settled().key);
    assert_eq!(store.snapshot().presses, snapshot.presses);
    // Answered once, it stands where it was answered, whatever is said of it after.
    store.answered(&command_of(1), 1);
    store.lost(&command_of(1), 2);
    store.tick(1 + WAITS.answered - 1);
    assert_eq!(presses(&store), [command_of(1)]);
}

#[test]
fn presses_are_taken_back_at_once_where_the_workspace_refuses_them() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        0,
        None,
    );
    store.press(press(command_of(1), vec![renaming("task_01", "new")]), 0);
    store.refused(&command_of(1));
    assert_eq!(titles_of(&store, &open_name()), ["old"]);
    assert!(presses(&store).is_empty());
}

#[test]
fn presses_that_wait_out_their_time_have_what_they_show_in_read_again_and_go_in_the_update_that_brings_it()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        0,
        None,
    );
    store.press(press(command_of(1), vec![renaming("task_01", "new")]), 0);
    store.answered(&command_of(1), 100);
    assert_eq!(store.next_wait(), Some(100 + WAITS.answered));
    store.tick(99 + WAITS.answered);
    assert!(!view(&store, &open_name()).unwrap().stale);
    // Answered and never named, as an intent Althar carries out later: what it shows in is read again.
    store.tick(100 + WAITS.answered);
    assert_eq!(presses(&store), [command_of(1)]);
    assert!(view(&store, &open_name()).unwrap().stale);
    assert_eq!(store.needs(&open().key), newest(&open().key));
    // A read asked before then doesn't let it go, nor stand for the read it waits for.
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        5_200,
        Some(0),
    );
    assert_eq!(presses(&store), [command_of(1)]);
    assert_eq!(store.needs(&open().key), newest(&open().key));
    let seen = seen(&mut store, "task_01");
    store.read(
        &[open()],
        answer(8, vec![range(vec![titled("task_01", 8, "new")])]),
        5_300,
        None,
    );
    assert_eq!(*seen.lock().unwrap(), [Some("new".to_owned())]);
    assert!(presses(&store).is_empty());
}

#[test]
fn presses_named_whose_objects_are_never_said_again_and_that_show_in_nothing_held_go_once_their_time_is_out()
 {
    let mut store = Store::new();
    // Its card came on the feed, in no collection held.
    store.heard(
        vec![changed(5).objects(vec![card("task_01", 5)]).heard()],
        0,
    );
    store.press(press(command_of(1), vec![renaming("task_01", "new")]), 0);
    store.heard(
        vec![
            changed(7)
                .sequence(6)
                .aggregate_type("task")
                .command(&command_of(1))
                .objects(vec![])
                .heard(),
        ],
        1,
    );
    store.tick(WAITS.named);
    assert_eq!(presses(&store), [command_of(1)]);
    store.tick(WAITS.named + 1);
    assert!(presses(&store).is_empty());
}

#[test]
fn presses_that_wait_until_the_workspace_says_their_object_is_where_they_go_held_past_what_named_them_and_bounded_the_same()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        0,
        None,
    );
    let settling = renaming("task_01", "new")
        .until(|synced: &KeptObject| synced.kind() == ObjectKind::Card && synced.settled());
    store.press(press(command_of(1), vec![settling.clone()]), 0);
    // Named, its card said as new as that, but not yet where it goes, as a card worked out before its lead stopped.
    store.heard(
        vec![
            changed(6)
                .command(&command_of(1))
                .objects(vec![titled("task_01", 6, "new")])
                .heard(),
        ],
        1,
    );
    assert_eq!(presses(&store), [command_of(1)]);
    let settled = card_with(
        "task_01",
        7,
        CardMore {
            title: Some("new"),
            settled_at: Some("2026-01-02T00:00:00.000Z"),
            ..CardMore::default()
        },
    );
    store.heard(vec![changed(7).objects(vec![settled]).heard()], 2);
    assert!(presses(&store).is_empty());
    // Never said there, it goes as a press whose object is never said again does: read again once its wait is out.
    store.press(press(command_of(2), vec![settling.until(|_| false)]), 3);
    store.heard(
        vec![
            changed(8)
                .command(&command_of(2))
                .objects(vec![titled("task_01", 8, "new")])
                .heard(),
        ],
        4,
    );
    store.tick(4 + WAITS.named);
    assert_eq!(presses(&store), [command_of(2)]);
    store.read(
        &[open()],
        answer(9, vec![range(vec![titled("task_01", 9, "new")])]),
        4 + WAITS.named + 1,
        None,
    );
    assert!(presses(&store).is_empty());
}

#[test]
fn presses_lost_on_the_way_stay_until_named_or_their_time_is_out_a_send_that_hangs_is_bounded_the_same()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.read(
        &[open()],
        answer(5, vec![range(vec![titled("task_01", 5, "old")])]),
        0,
        None,
    );
    store.press(press(command_of(1), vec![renaming("task_01", "new")]), 0);
    store.lost(&command_of(1), 10);
    assert_eq!(presses(&store), [command_of(1)]);
    store.heard(
        vec![
            changed(6)
                .command(&command_of(1))
                .objects(vec![titled("task_01", 6, "new")])
                .heard(),
        ],
        20,
    );
    assert!(presses(&store).is_empty());
    store.press(
        press(command_of(2), vec![renaming("task_01", "newer")]),
        100,
    );
    assert_eq!(store.next_wait(), Some(100 + WAITS.sent));
    store.tick(100 + WAITS.sent);
    assert!(view(&store, &open_name()).unwrap().stale);
    // Read again, and the workspace never had it: the title from before it shows, in the update that lets it go.
    store.read(
        &[open()],
        answer(7, vec![range(vec![titled("task_01", 6, "new")])]),
        100 + WAITS.sent + 1,
        None,
    );
    assert!(presses(&store).is_empty());
    assert_eq!(card_title(&store, "task_01"), Some("new".to_owned()));
}

#[test]
fn presses_that_wait_to_see_what_they_show_in_read_again_go_once_that_waits_out_too_or_the_collection_is_let_go()
 {
    let mut store = Store::new();
    store.hold(&open().key);
    store.hold(&settled().key);
    store.read(
        &[open(), settled()],
        answer(5, vec![range(vec![card("task_01", 5)]), range(vec![])]),
        0,
        None,
    );
    store.press(press(command_of(1), vec![renaming("task_01", "new")]), 0);
    store.answered(&command_of(1), 0);
    store.tick(WAITS.answered);
    store.release(&open().key);
    // Held by none: the press asks for it itself.
    assert_eq!(
        store.checks(),
        [Need {
            key: open().key,
            want: Want::Newest
        }]
    );
    store.tick(WAITS.answered + WAITS.checking);
    assert!(presses(&store).is_empty());
    store.press(
        press(command_of(2), vec![renaming("task_01", "newer")]),
        20_000,
    );
    store.answered(&command_of(2), 20_000);
    store.tick(20_000 + WAITS.answered);
    assert_eq!(presses(&store), [command_of(2)]);
    store.forget(&open().key);
    store.tick(20_001 + WAITS.answered);
    assert!(presses(&store).is_empty());
}

#[test]
fn presses_that_make_an_object_wait_for_the_collection_it_shows_in_to_be_current_through_what_they_caused()
 {
    let mut store = Store::new();
    store.hold(&items().key);
    store.read(
        &[items()],
        answer(10, vec![range(vec![item("item_1", 1, 9)]).version(1)]),
        0,
        None,
    );
    let mine = item("item_mine", 2, 10);
    store.press(press(command_of(1), vec![sending(&mine, false)]), 0);
    assert_eq!(titles_of(&store, &items_name()), ["item_1", "item_mine"]);
    // Not followed: named, but the item the workspace made isn't here yet, so the message stays on its way.
    store.heard(
        vec![
            said(11, &item("item_2", 2, 11))
                .command(&command_of(1))
                .unsent()
                .heard(),
        ],
        1,
    );
    assert_eq!(titles_of(&store, &items_name()), ["item_1", "item_mine"]);
    store.read(
        &[since(items().key, 10, Some(1))],
        answer(11, vec![changes(vec![item("item_2", 2, 11)], 1)]),
        2,
        None,
    );
    assert_eq!(titles_of(&store, &items_name()), ["item_1", "item_2"]);
}

#[test]
fn presses_that_make_an_object_go_as_the_workspaces_own_arrives_sent_with_a_change_naming_them_or_said_to_be_it()
 {
    let mut store = holding_thread(vec![item("item_1", 1, 9)]);
    let worded = |id: &str, sequence: i64, at: i64, text: &str| {
        item_with(
            id,
            sequence,
            at,
            ItemMore {
                text: Some(text),
                ..ItemMore::default()
            },
        )
    };
    let mine = worded("item_mine", 2, 10, "hello");
    store.press(press(command_of(1), vec![sending(&mine, false)]), 0);
    // Named by the change that made the message, the item sent with it.
    store.heard(
        vec![
            said(11, &worded("item_2", 2, 11, "hello"))
                .command(&command_of(1))
                .heard(),
        ],
        1,
    );
    assert_eq!(titles_of(&store, &items_name()), ["item_1", "item_2"]);
    assert!(presses(&store).is_empty());
    // Said to be it by its words: named by a change that made no item, it waits for one that says the same.
    store.press(
        press(
            command_of(2),
            vec![sending(&worded("item_mine", 3, 11, "again"), true)],
        ),
        2,
    );
    store.heard(
        vec![
            changed(12)
                .aggregate_type("task")
                .command(&command_of(2))
                .objects(vec![])
                .heard(),
        ],
        3,
    );
    store.heard(vec![said(13, &worded("item_3", 3, 13, "other")).heard()], 4);
    assert_eq!(presses(&store), [command_of(2)]);
    store.heard(vec![said(14, &worded("item_4", 4, 14, "again")).heard()], 5);
    assert!(presses(&store).is_empty());
}
