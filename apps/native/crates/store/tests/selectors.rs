//! What a screen reads of the store (packages/client-store/tests/screens/selectors.test.ts), one for one. A view as React
//! reads it (`viewOf`, `useSyncExternalStore`'s pair) is the window's glue; its case is held here to the store's own
//! `subscribe` and a selector, which are what it is made of.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use althar_store::screens::{HeldPart, board, cards_by_id, home, presses_held, thread};
use althar_store::store::{Press, Shown, Store};
use althar_store::testing::{BoardTask, board_task, object, own_card, question, task_card};
use althar_store::wire::{CollectionKey, CollectionRead};
use serde_json::Value;
use support::*;

/// A project's own card, with a call of its coordinator's that waits on the person.
fn own(project_id: &str, at: i64) -> althar_store::wire::FeedObject {
    let call = question(
        &format!("call_{project_id}"),
        &format!("coordinator_{project_id}"),
        None,
        None,
    );
    object(own_card(project_id, at, vec![call]))
}

const READ: HeldPart = HeldPart {
    read: true,
    whole: true,
    stale: false,
    failed: false,
    missing: false,
};
const OUTLINE: HeldPart = HeldPart {
    read: false,
    whole: false,
    stale: false,
    failed: false,
    missing: false,
};

/// A store with a project's board read: its own card, two open, two settled, and the projects listed.
fn with_board() -> Store {
    let mut store = Store::new();
    for key in [open().key, settled().key, projects().key] {
        store.hold(&key);
    }
    store.read(
        &[open(), settled(), projects()],
        answer(
            10,
            vec![
                range(vec![
                    own(PROJECT, 9),
                    card("task_02", 9),
                    card("task_01", 9),
                ]),
                range(vec![
                    settled_card("task_03", 9, "2026-01-02T00:00:00.000Z"),
                    settled_card("task_04", 9, "2026-01-03T00:00:00.000Z"),
                ]),
                range(vec![project_with(
                    PROJECT,
                    9,
                    ProjectMore {
                        settled_total: 2,
                        ..ProjectMore::default()
                    },
                )])
                .log(None),
            ],
        ),
        0,
        None,
    );
    store
}

fn ids<'a>(cards: impl IntoIterator<Item = &'a Shown>) -> Vec<String> {
    cards.into_iter().map(|card| card.id().to_owned()).collect()
}

#[test]
fn reads_a_board_its_own_calls_its_open_cards_oldest_first_its_settled_newest_first_and_how_many_it_settled()
 {
    let store = with_board();
    let read = board(PROJECT).read(&store.snapshot());
    assert_eq!(read.own.as_ref().map(|own| own.id()), Some(PROJECT));
    assert_eq!(ids(&read.open), ["task_01", "task_02"]);
    assert_eq!(ids(&read.settled), ["task_04", "task_03"]);
    assert_eq!(read.settled_total, Some(2));
    assert_eq!(read.open_held, READ);
}

#[test]
fn reads_a_board_not_yet_read_as_its_outline_never_as_empty() {
    let mut store = Store::new();
    store.hold(&open().key);
    let read = board(PROJECT).read(&store.snapshot());
    assert!(read.own.is_none() && read.open.is_empty() && read.settled.is_empty());
    assert_eq!(read.settled_total, None);
    assert_eq!((read.open_held, read.settled_held), (OUTLINE, OUTLINE));
}

#[test]
fn reads_a_thread_and_home_held_by_no_screen_as_their_outline() {
    let store = Store::new();
    let read = thread(THREAD).read(&store.snapshot());
    assert!(read.items.is_empty() && read.by_id.is_empty());
    assert_eq!((read.held, read.version), (OUTLINE, None));
    let read = home().read(&store.snapshot());
    assert!(read.cards.is_empty() && read.calls.is_empty());
    assert_eq!(read.held, OUTLINE);
}

#[test]
fn reads_a_board_whose_read_failed_as_failed_and_one_the_home_has_none_of_as_missing() {
    let mut store = Store::new();
    store.hold(&open().key);
    store.hold(&settled().key);
    let sent = store.mark();
    store.failed(&[open()], sent);
    store.read(
        &[settled()],
        answer(10, vec![CollectionRead::NotFound]),
        0,
        None,
    );
    let read = board(PROJECT).read(&store.snapshot());
    assert_eq!(
        (read.open_held, read.settled_held),
        (
            HeldPart {
                failed: true,
                ..OUTLINE
            },
            HeldPart {
                missing: true,
                ..OUTLINE
            }
        )
    );
    // Read in the end, it shows what it read.
    store.read(
        &[open()],
        answer(11, vec![range(vec![card("task_01", 11)])]),
        0,
        None,
    );
    assert_eq!(board(PROJECT).read(&store.snapshot()).open_held, READ);
}

#[test]
fn gives_the_same_board_while_what_it_is_made_from_is_the_same_and_another_once_it_moves() {
    let mut store = with_board();
    store.hold(&items().key);
    store.watching([THREAD.to_owned()]);
    store.read(
        &[items()],
        answer(11, vec![range(vec![item("item_1", 1, 11)]).version(1)]),
        0,
        None,
    );
    let select = board(PROJECT);
    let first = select.read(&store.snapshot());
    // A thread moving moves no part of the board.
    store.heard(
        vec![said(12, &item("item_2", 2, 12)).sequence(11).heard()],
        0,
    );
    assert!(Arc::ptr_eq(&select.read(&store.snapshot()), &first));
    store.heard(
        vec![
            changed(13)
                .sequence(12)
                .objects(vec![titled("task_01", 13, "renamed")])
                .heard(),
        ],
        0,
    );
    let moved = select.read(&store.snapshot());
    assert!(!Arc::ptr_eq(&moved, &first));
    assert_eq!(titles(&moved.open), ["renamed", "task_02"]);
    // The card that didn't move is the one it was.
    assert!(Arc::ptr_eq(&moved.open[1], &first.open[1]));
}

#[test]
fn reads_home_the_cards_it_shows_across_the_projects_oldest_first_and_the_calls_that_wait_each_with_its_card()
 {
    let mut store = with_board();
    let other = ask(CollectionKey::open(OTHER));
    store.hold(&other.key);
    // A task's call, on a card Home shows; and one on a card it doesn't show, which isn't Home's.
    let asking = object(task_card(
        OTHER,
        11,
        board_task(BoardTask {
            id: "task_05",
            thread_id: "thread_task_05",
            title: "asks",
            created_at: "2026-01-01T00:00:05.000Z",
            settled_at: None,
        }),
        vec![question(
            "call_task_05",
            "thread_task_05",
            Some("task_05"),
            None,
        )],
    ));
    let mut away = card_json(
        "task_06",
        11,
        CardMore {
            project_id: Some(OTHER),
            ..CardMore::default()
        },
    );
    away["onHome"] = Value::Bool(false);
    away["calls"] = Value::Array(vec![question("call_task_06", "thread_task_06", None, None)]);
    store.read(
        &[other],
        answer(
            12,
            vec![
                range(vec![
                    own(OTHER, 11),
                    card_with(
                        "task_00",
                        11,
                        CardMore {
                            project_id: Some(OTHER),
                            ..CardMore::default()
                        },
                    ),
                    asking,
                    object(away),
                ])
                .log(Some(OTHER)),
            ],
        ),
        0,
        None,
    );
    let read = home().read(&store.snapshot());
    // Settled cards aren't on Home, nor one the workspace says isn't.
    assert_eq!(
        ids(&read.cards),
        ["task_00", "task_01", "task_02", "task_05"]
    );
    // The projects' own cards' calls, which aren't on Home themselves, and each task's on it.
    let calls: Vec<(String, String)> = read
        .calls
        .iter()
        .map(|one| {
            (
                one.card.id().to_owned(),
                one.call()["id"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        calls,
        [
            (PROJECT.to_owned(), format!("call_{PROJECT}")),
            (OTHER.to_owned(), format!("call_{OTHER}")),
            ("task_05".to_owned(), "call_task_05".to_owned()),
        ]
    );
    assert_eq!(read.held, READ);
}

#[test]
fn reads_home_as_not_read_until_the_projects_are_and_the_open_cards_of_each_one_listed() {
    let mut store = Store::new();
    store.hold(&projects().key);
    assert_eq!(home().read(&store.snapshot()).held, OUTLINE);
    store.read(
        &[projects()],
        answer(
            10,
            vec![range(vec![project(PROJECT, 9), project(OTHER, 9)]).log(None)],
        ),
        0,
        None,
    );
    assert_eq!(
        home().read(&store.snapshot()).held,
        HeldPart {
            read: false,
            whole: false,
            ..READ
        }
    );
    store.hold(&open().key);
    store.hold(&CollectionKey::open(OTHER));
    store.read(
        &[open()],
        answer(11, vec![range(vec![card("task_01", 11)])]),
        0,
        None,
    );
    store.read(
        &[ask(CollectionKey::open(OTHER))],
        answer(11, vec![CollectionRead::NotFound]),
        0,
        None,
    );
    assert_eq!(
        home().read(&store.snapshot()).held,
        HeldPart {
            read: false,
            whole: false,
            missing: true,
            ..READ
        }
    );
}

#[test]
fn reads_a_thread_its_items_in_order_how_much_of_it_is_held_and_the_version_it_was_read_at() {
    let mut store = Store::new();
    store.hold(&items().key);
    store.read(
        &[items()],
        answer(
            10,
            vec![
                range(vec![item("item_2", 2, 9), item("item_1", 1, 9)])
                    .version(3)
                    .starting(place![1]),
            ],
        ),
        0,
        None,
    );
    let select = thread(THREAD);
    let read = select.read(&store.snapshot());
    assert_eq!(ids(&read.items), ["item_1", "item_2"]);
    assert_eq!(
        (read.held, read.version),
        (
            HeldPart {
                whole: false,
                ..READ
            },
            Some(3)
        )
    );
    assert!(Arc::ptr_eq(&select.read(&store.snapshot()), &read));
}

#[test]
fn reads_every_item_of_a_thread_it_has_by_id_one_past_the_part_held_too_as_a_change_brings_it() {
    let mut store = Store::new();
    store.hold(&items().key);
    store.read(
        &[items()],
        answer(
            10,
            vec![range(vec![item("item_5", 5, 9)]).starting(place![5])],
        ),
        0,
        None,
    );
    let select = thread(THREAD);
    // Older than the part held, as a view its own pages read shows it: not among the items, but kept as it changes.
    store.heard(
        vec![changed(11).objects(vec![item("item_1", 1, 11)]).heard()],
        0,
    );
    let read = select.read(&store.snapshot());
    assert_eq!(ids(&read.items), ["item_5"]);
    let mut by_id: Vec<String> = read.by_id.keys().cloned().collect();
    by_id.sort();
    assert_eq!(by_id, ["item_1", "item_5"]);
}

#[test]
fn reads_cards_by_id_from_whichever_collection_holds_them_and_the_same_list_while_they_are_the_same()
 {
    let mut store = with_board();
    let select = cards_by_id(vec!["task_03".into(), "task_09".into(), "task_01".into()]);
    let read = select.read(&store.snapshot());
    let found: Vec<Option<String>> = read
        .iter()
        .map(|card| card.as_ref().map(|card| card.id().to_owned()))
        .collect();
    assert_eq!(
        found,
        [Some("task_03".to_owned()), None, Some("task_01".to_owned())]
    );
    store.heard(
        vec![
            changed(11)
                .objects(vec![titled("task_02", 11, "moved")])
                .heard(),
        ],
        0,
    );
    assert!(Arc::ptr_eq(&select.read(&store.snapshot()), &read));
    store.heard(
        vec![
            changed(12)
                .objects(vec![titled("task_01", 12, "moved")])
                .heard(),
        ],
        0,
    );
    assert!(!Arc::ptr_eq(&select.read(&store.snapshot()), &read));
}

#[test]
fn reads_the_presses_held_as_they_are_held_and_let_go() {
    let mut store = with_board();
    let select = presses_held();
    assert!(select.read(&store.snapshot()).is_empty());
    store.press(
        Press {
            command_id: command_of(1),
            edits: vec![renaming("task_01", "pressed")],
        },
        0,
    );
    assert_eq!(
        select
            .read(&store.snapshot())
            .iter()
            .cloned()
            .collect::<Vec<_>>(),
        [command_of(1)]
    );
    assert_eq!(
        board(PROJECT)
            .read(&store.snapshot())
            .open
            .first()
            .map(|card| title_of(card)),
        Some("pressed".to_owned())
    );
    store.refused(&command_of(1));
    assert!(select.read(&store.snapshot()).is_empty());
}

#[test]
fn subscribes_as_a_screen_reads_a_store_told_when_it_moves_and_reading_the_same_value_while_it_is()
{
    let mut store = with_board();
    let select = board(PROJECT);
    let told = Arc::new(AtomicUsize::new(0));
    let telling = told.clone();
    let listener = store.subscribe(move |_| {
        telling.fetch_add(1, Ordering::SeqCst);
    });
    let first = select.read(&store.snapshot());
    assert!(Arc::ptr_eq(&select.read(&store.snapshot()), &first));
    store.heard(
        vec![
            changed(11)
                .objects(vec![titled("task_02", 11, "moved")])
                .heard(),
        ],
        0,
    );
    assert_eq!(told.load(Ordering::SeqCst), 1);
    assert!(!Arc::ptr_eq(&select.read(&store.snapshot()), &first));
    store.unsubscribe(listener);
    store.heard(
        vec![
            changed(12)
                .objects(vec![titled("task_02", 12, "again")])
                .heard(),
        ],
        0,
    );
    assert_eq!(told.load(Ordering::SeqCst), 1);
}

#[test]
fn gives_each_screen_one_view_for_its_key_kept_while_the_store_is() {
    let store = with_board();
    let screens = store.screens();
    assert!(std::ptr::eq(store.screens(), screens));
    assert!(Arc::ptr_eq(
        &screens.board(PROJECT),
        &screens.board(PROJECT)
    ));
    assert!(!Arc::ptr_eq(&screens.board(PROJECT), &screens.board(OTHER)));
    assert!(Arc::ptr_eq(&screens.home(), &screens.home()));
    assert!(Arc::ptr_eq(
        &screens.thread(THREAD),
        &screens.thread(THREAD)
    ));
    let pair = ["task_01".to_owned(), "task_02".to_owned()];
    assert!(Arc::ptr_eq(
        &screens.cards_by_id(&pair),
        &screens.cards_by_id(&pair)
    ));
    assert!(Arc::ptr_eq(
        &screens.presses_held(),
        &screens.presses_held()
    ));
    // Read on each render, it reads the same value while the store doesn't move.
    let view = screens.board(PROJECT);
    let first = view.read(&store.snapshot());
    assert!(Arc::ptr_eq(
        &screens.board(PROJECT).read(&store.snapshot()),
        &first
    ));
    assert!(!Arc::ptr_eq(&Store::new().screens().board(PROJECT), &view));
}

#[test]
fn makes_again_a_view_asked_for_longest_ago_past_as_many_as_it_keeps() {
    let store = with_board();
    let screens = store.screens();
    let first = screens.thread("thread_0");
    for index in 1..=256 {
        screens.thread(&format!("thread_{index}"));
    }
    assert!(!Arc::ptr_eq(&screens.thread("thread_0"), &first));
    // One asked for since stays.
    let kept = screens.thread("thread_256");
    screens.thread("thread_257");
    assert!(Arc::ptr_eq(&screens.thread("thread_256"), &kept));
}
