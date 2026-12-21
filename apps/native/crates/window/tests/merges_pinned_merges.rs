//! What is on its way into a branch, pinned on the composer's edge: one thing open there at a time, why one came back
//! on the notice line while its pill is folded, and a pill that saw its merges in showing them so for a moment before it
//! goes (`shared/merges/pinnedMerges.test.tsx`). What the kit's pill and card write of those rows (their aria labels,
//! words and links) is the kit's to test once ported.

mod support;
mod thread_fixtures;

use althar_contract::{MergeLineState, ThreadItem};
use althar_window::shared::merges::pinned_merges::{Pill, PinnedMerges};
use serde_json::{Value, json};
use thread_fixtures::*;

use support::opened;

const PULL: &str = "https://github.com/kestrel/api/pull/";

fn row(number: u32, title: &str, state: &str, reason: Option<&str>) -> Value {
    let mut row = json!({ "number": number, "title": title, "url": format!("{PULL}{number}"), "state": state });
    if let Some(reason) = reason {
        row["reason"] = json!(reason);
    }
    row
}

fn card(state: &str, reason: Option<&str>) -> ThreadItem {
    merge_line(json!({ "rows": [
        row(1224, "Plan card offers Runs on", "merged", None),
        match reason {
            None => row(1226, "Keep for later shelves a task", state, None),
            Some(_) => row(1226, "Keep for later shelves a task", "sent_back", reason),
        },
    ] }))
}

fn pill(edge: &PinnedMerges) -> Option<Pill> {
    edge.pills().into_iter().next()
}

fn standing(pill: &Pill) -> Vec<(String, MergeLineState)> {
    pill.rows
        .iter()
        .map(|row| (row.label.clone(), row.state))
        .collect()
}

fn on_the_edge() -> (support::Opened, PinnedMerges) {
    let opened = opened();
    let edge = PinnedMerges::new(&opened.scope);
    (opened, edge)
}

#[test]
fn opens_one_thing_there_at_a_time_the_run_chips_list_folds_the_card_and_the_pill_closes_the_list()
{
    let (_opened, edge) = on_the_edge();
    edge.show(&[says("Queuing them."), card("checks", None)]);
    let pill_id = format!("merging:{}", pill(&edge).unwrap().id);
    // Click the pill: it opens.
    edge.opens(&pill_id, true);
    assert!(pill(&edge).unwrap().open);
    // Click the run chip: it opens its list, which folds the card.
    let runs_open = edge.edge().as_deref() != Some("runs");
    edge.opens("runs", runs_open);
    assert!(!pill(&edge).unwrap().open);
    assert_eq!(edge.edge().as_deref(), Some("runs"));
    // Click the pill again: it opens, the list closes.
    let pill_open = !pill(&edge).unwrap().open;
    edge.opens(&pill_id, pill_open);
    assert!(pill(&edge).unwrap().open);
    assert_ne!(edge.edge().as_deref(), Some("runs"));
}

#[test]
fn says_why_one_came_back_on_the_notice_line_while_folded_and_under_its_row_once_opened() {
    let (_opened, edge) = on_the_edge();
    edge.show(&[card("checks", Some("its checks failed"))]);
    let back = edge.back().expect("why one came back, on the notice line");
    let came_back = back
        .iter()
        .find(|row| row.state == MergeLineState::SentBack)
        .unwrap();
    assert_eq!(came_back.label, "#1226");
    assert_eq!(came_back.reason.as_deref(), Some("its checks failed"));
    let pill_id = format!("merging:{}", pill(&edge).unwrap().id);
    edge.opens(&pill_id, true);
    assert!(edge.back().is_none(), "the card says it under its row now");
    assert_eq!(
        pill(&edge).unwrap().rows[1].reason.as_deref(),
        Some("its checks failed")
    );
}

#[test]
fn shows_all_in_for_a_moment_once_it_saw_them_move_then_goes() {
    let (opened, edge) = on_the_edge();
    // The runtime keeps a card current in place: the same item, all in now.
    let moving = card("checks", None);
    edge.show(std::slice::from_ref(&moving));
    edge.show(&[with(&card("merged", None), json!({ "id": id_of(&moving) }))]);
    assert_eq!(
        standing(&pill(&edge).unwrap()),
        [
            ("#1224".to_owned(), MergeLineState::Merged),
            ("#1226".to_owned(), MergeLineState::Merged)
        ]
    );
    opened.runtime.adjust(1800);
    assert!(pill(&edge).is_some());
    assert!(pill(&edge).unwrap().leaving, "held no longer: it goes");
    opened.runtime.adjust(200);
    assert!(pill(&edge).is_none());
}

#[test]
fn starts_a_fresh_card_on_the_same_branch_as_a_pill_of_its_own_folded_and_not_going_with_the_last_one()
 {
    let (opened, edge) = on_the_edge();
    let first = card("checks", None);
    edge.show(std::slice::from_ref(&first));
    // Opened while it moved, then all in: held, open.
    let first_pill = format!("merging:{}", pill(&edge).unwrap().id);
    edge.opens(&first_pill, true);
    let done = with(&card("merged", None), json!({ "id": id_of(&first) }));
    edge.show(std::slice::from_ref(&done));
    assert!(pill(&edge).unwrap().open);
    // A fresh card on the same branch, while the last one holds.
    opened.runtime.adjust(900);
    let fresh = merge_line(json!({ "rows": [row(1230, "Next", "checks", None)] }));
    edge.show(&[done, fresh]);
    let shown = pill(&edge).unwrap();
    assert!(!shown.open);
    assert_eq!(
        standing(&shown),
        [("#1230".to_owned(), MergeLineState::Checks)]
    );
    opened.runtime.adjust(3000);
    let shown = pill(&edge).unwrap();
    assert!(!shown.leaving);
    assert!(!shown.open);
    assert_eq!(edge.pills().len(), 1);
}

#[test]
fn shows_nothing_for_a_thread_opened_once_its_merges_were_in() {
    let (_opened, edge) = on_the_edge();
    edge.show(&[says("All in."), card("merged", None)]);
    assert!(pill(&edge).is_none());
}

#[test]
fn names_each_by_its_number_folded_and_opens_to_a_row_for_each_linked_with_where_it_stands() {
    let (_opened, edge) = on_the_edge();
    edge.show(&[merge_line(json!({}))]);
    let shown = pill(&edge).unwrap();
    let numbers: Vec<_> = shown.rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(numbers, ["#778", "#783", "#773", "#779"]);
    assert_eq!(
        shown.rows.iter().map(|row| row.state).collect::<Vec<_>>(),
        [
            MergeLineState::Merged,
            MergeLineState::Queued,
            MergeLineState::Checks,
            MergeLineState::Waiting
        ]
    );
    assert_eq!(
        shown.rows[1].url.as_deref(),
        Some("https://github.com/kestrel/api/pull/783")
    );
    // Folded, it is one line: the rows wait behind it, and nothing is open.
    assert!(!shown.open);
}

fn errand(title: &str, merges: Value) -> ThreadItem {
    let merges: Vec<Value> = merges
        .as_array()
        .unwrap()
        .iter()
        .map(|merge| {
            let mut merge = merge.clone();
            merge["task"] = json!("task_workers");
            merge["once"] = json!("");
            merge
        })
        .collect();
    notice(
        json!({ "title": title, "source": "runtime", "errand": { "id": "e1", "quiet": true, "merges": merges } }),
        None,
    )
}

#[test]
fn stands_by_its_tasks_name_then_by_its_number_in_place_and_says_why_it_came_back() {
    let url = format!("{PULL}1231");
    let one = |state: &str, reason: Option<&str>| {
        let mut line = row(1231, "A worker says when it’s ready", state, reason);
        line["url"] = json!(url);
        with(
            &merge_line(json!({ "rows": [line] })),
            json!({ "id": "card" }),
        )
    };
    let kept = errand(
        "Kept your errand: merge the workers readiness pull request",
        json!([{ "label": "Workers readiness", "url": null }]),
    );
    let bound = errand(
        "Its task’s pull request is #1231",
        json!([{ "label": "#1231", "url": url }]),
    );

    // Kept, with no pull request yet: by its task's name.
    let (_opened, edge) = on_the_edge();
    edge.show(std::slice::from_ref(&kept));
    assert_eq!(pill(&edge).unwrap().rows[0].label, "Workers readiness");

    // Its pull request opens and goes on the card: one row, by its number, not the task's name beside it.
    let (_opened, edge) = on_the_edge();
    edge.show(&[kept.clone(), bound.clone(), one("checks", None)]);
    let shown = pill(&edge).unwrap();
    assert_eq!(
        shown
            .rows
            .iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        ["#1231"]
    );

    // The queue sends it back: why stands on the notice line, and under its row once opened.
    let (_opened, edge) = on_the_edge();
    let reason = "The queue’s end-to-end checks failed.";
    edge.show(&[kept, bound, one("sent_back", Some(reason))]);
    let back = edge.back().unwrap();
    assert_eq!(back[0].label, "#1231");
    assert_eq!(back[0].state, MergeLineState::SentBack);
    assert_eq!(back[0].reason.as_deref(), Some(reason));
    let pill_id = format!("merging:{}", pill(&edge).unwrap().id);
    edge.opens(&pill_id, true);
    assert_eq!(pill(&edge).unwrap().rows[0].reason.as_deref(), Some(reason));
}

fn id_of(item: &ThreadItem) -> String {
    serde_json::to_value(item).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}
