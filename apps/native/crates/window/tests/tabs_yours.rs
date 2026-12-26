//! What waits in each project, as the window's bar counts it while a merge is under way (`features/tabs/yours.rs`; the
//! renderer's `useTabs.ts`, over `yoursByProject`). Where a task counts is the board's lanes', held by `board_lanes`.

mod support;

use std::collections::HashMap;

use althar_contract::{ErrorCode, ErrorCodeNotFound};
use althar_store::sync::GATHER;
use althar_store::testing::ChangeOptions;
use althar_store::wire::CollectionKey;
use althar_window::data::merges::{Merge, Merges};
use althar_window::features::tabs::yours::Yours;
use support::{Opened, opened};

/// Runs the store until it reads nothing and the fake has nothing more to send.
fn idle(opened: &Opened) {
    let mut quiet = 0;
    for _ in 0..2_000 {
        opened.runtime.run();
        let busy = opened.workspace.synced().busy();
        if busy.gathering {
            quiet = 0;
            opened.runtime.adjust(GATHER);
        } else if !busy.reading && opened.fake.drained() {
            quiet += 1;
            if quiet >= 8 {
                return;
            }
        } else {
            quiet = 0;
        }
        opened.runtime.adjust(1);
    }
    panic!("the store never settled");
}

#[test]
fn counts_a_project_by_its_cards_from_a_merges_press_until_it_settles() {
    let opened = opened();
    let kestrel = opened.fake.add_project("kestrel", ChangeOptions::default());
    let other = opened.fake.add_project("heron", ChangeOptions::default());
    let task = opened
        .fake
        .add_task(&kestrel, "Add a retry", ChangeOptions::default());
    opened
        .fake
        .add_task(&other, "Tidy up", ChangeOptions::default());
    opened.fake.deliver();
    let open = CollectionKey::open(kestrel.clone());
    // The board the merge is pressed on.
    for key in [CollectionKey::Projects, open.clone()] {
        opened.runtime.start(opened.workspace.synced().hold(key));
    }
    idle(&opened);
    let merges = Merges::of(&opened.workspace, &opened.scope);
    let mut yours = Yours::new(opened.workspace.clone(), merges.clone());
    // What the bar was last drawn from.
    let mut shown = HashMap::new();
    assert!(!yours.recount(&mut shown), "the runtime's count stands");
    assert!(shown.is_empty());

    opened
        .calls
        .refuse("Merge", ErrorCode::NotFound(ErrorCodeNotFound::default()));
    opened.calls.hold("Merge");
    let told = opened.told.get();
    merges.merge(
        opened.workspace.calls(),
        Merge {
            task_id: task,
            head: "abc".into(),
            ..Merge::default()
        },
    );
    assert!(opened.told.get() > told, "the bar is told of the press");
    assert!(yours.recount(&mut shown), "the bar is drawn again");
    let counts = &shown;
    assert_eq!(counts.get(&kestrel), Some(&0), "at once, unanswered");
    assert_eq!(counts.len(), 1, "no other project's count is touched");

    // Off the board, its cards are held still.
    opened.workspace.synced().release(&open);
    idle(&opened);
    assert!(!yours.recount(&mut shown));
    assert_eq!(shown.get(&kestrel), Some(&0));

    opened.calls.let_go("Merge");
    idle(&opened);
    // The projects are as they were before the press: it is the bar's own count that moved.
    assert!(yours.recount(&mut shown), "and is again, refused");
    assert!(shown.is_empty(), "it is the runtime's");
}
