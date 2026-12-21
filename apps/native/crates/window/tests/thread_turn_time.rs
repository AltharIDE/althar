//! `tests/renderer/shared/thread/turnTime.test.tsx`, ported where it checks what the helpers give.
//!
//! The case that gives a turn block its `spent` (`gives a turn over the time its items' turns kept, and none to one at
//! work`) is `blocks_of`'s, and is at the end of this file. `names the part that took most on the line, and opens to every part`
//! renders the kit's `WorkedFor`: only a view can check it.

mod thread_fixtures;

use std::collections::HashMap;

use althar_contract::{ThreadItem, TurnTime};
use althar_window::shared::thread::blocks::{Block, ThreadSource, blocks_of};
use althar_window::shared::thread::turn_time::{
    Spent, Went, duration, line_of, most_of, spent_of, spent_words, turns_by_id, went_words,
};
use indexmap::IndexMap;
use serde_json::{Value, json};
use thread_fixtures::*;

fn turn(id: &str, times: Value) -> TurnTime {
    let mut base =
        json!({ "id": id, "place": 0, "session": 0, "starting": null, "work": 0, "tools": 0 });
    for (key, value) in times.as_object().unwrap() {
        base[key] = value.clone();
    }
    serde_json::from_value(base).unwrap()
}

fn kept(turns: Vec<TurnTime>) -> HashMap<String, TurnTime> {
    turns_by_id(Some(&turns))
}

#[test]
fn where_a_turns_time_went_adds_up_the_turns_a_block_holds_each_once_and_names_nothing_it_doesnt_know()
 {
    let kept = kept(vec![
        turn(
            "t1",
            json!({ "place": 190_000, "session": 8_000, "starting": "start", "work": 42_000, "tools": 12_000 }),
        ),
        turn("t2", json!({ "work": 5_000 })),
    ]);
    assert_eq!(
        spent_of(["t1", "t1", "t2", "unknown"], &kept),
        Some(Spent {
            total: 245_000.0,
            place: 190_000.0,
            session: 8_000.0,
            handover: false,
            work: 47_000.0,
            tools: 12_000.0,
            went: vec![]
        })
    );
    assert_eq!(spent_of(["unknown"], &kept), None);
}

#[test]
fn where_a_turns_time_went_says_where_a_turns_commits_went_in_a_task_of_several_changes_after_the_part_that_took_most()
 {
    let kept = kept(vec![
        turn(
            "t1",
            json!({ "place": 190_000, "work": 40_000, "changes": [{ "name": "Lane heights", "commits": 2 }] }),
        ),
        turn(
            "t2",
            json!({ "work": 5_000, "changes": [{ "name": "Card sizes", "commits": 1 }, { "name": "Lane heights", "commits": 1 }] }),
        ),
    ]);
    let one = spent_of(["t1"], &kept).expect("time kept");
    let both = spent_of(["t1", "t2"], &kept).expect("time kept");
    assert_eq!(
        went_words(&one).as_deref(),
        Some("2 commits to Lane heights")
    );
    assert_eq!(
        line_of(&one).as_deref(),
        Some("3m 10s waiting for a place · 2 commits to Lane heights")
    );
    assert_eq!(
        went_words(&both).as_deref(),
        Some("3 commits to Lane heights, 1 to Card sizes")
    );
    assert_eq!(
        both.went,
        [
            Went {
                name: "Lane heights".into(),
                commits: 3.0
            },
            Went {
                name: "Card sizes".into(),
                commits: 1.0
            }
        ]
    );
    // One change, or none committed to: the line as it was.
    let plain = spent_of(
        ["t3"],
        &self::kept(vec![turn("t3", json!({ "work": 5_000 }))]),
    )
    .expect("time kept");
    assert_eq!(line_of(&plain), None);
}

#[test]
fn where_a_turns_time_went_says_each_part_of_a_second_or_more_and_names_the_one_that_took_most_where_it_wasnt_the_agents_own_work()
 {
    let waited = spent_of(
        ["t1"],
        &kept(vec![turn("t1", json!({ "place": 190_000, "session": 8_000, "starting": "start", "work": 42_000, "tools": 12_000 }))]),
    )
    .expect("time kept");
    assert_eq!(
        spent_words(&waited),
        [
            "3m 10s waiting for a place",
            "8s starting",
            "30s thinking and writing",
            "12s running tools"
        ]
    );
    assert_eq!(
        most_of(&waited).as_deref(),
        Some("3m 10s waiting for a place")
    );
    // Its own work taking most is the line as it was; so is a part too small to name.
    let working = spent_of(
        ["t2"],
        &kept(vec![turn(
            "t2",
            json!({ "place": 4_000, "work": 90_000, "tools": 20_000 }),
        )]),
    )
    .expect("time kept");
    assert_eq!(most_of(&working), None);
    // A fresh session taking over says so.
    let handed = spent_of(
        ["t3"],
        &kept(vec![turn(
            "t3",
            json!({ "session": 40_000, "starting": "handover", "work": 20_000 }),
        )]),
    )
    .expect("time kept");
    assert_eq!(most_of(&handed).as_deref(), Some("40s handing over"));
    assert_eq!(duration(3_725_000.0), "1h 2m");
}

fn in_turn(item: &ThreadItem, id: &str) -> ThreadItem {
    with(item, json!({ "turn": id }))
}

#[test]
fn where_a_turns_time_went_gives_a_turn_over_the_time_its_items_turns_kept_and_none_to_one_at_work()
{
    let thread = [
        you("Add a retry"),
        in_turn(&thinks("Where is the call?"), "t1"),
        in_turn(&says("Done: it retries."), "t1"),
    ];
    let turns = kept(vec![turn(
        "t1",
        json!({ "place": 190_000, "work": 40_000 }),
    )]);
    let spent_of = |running: bool| {
        let source = ThreadSource {
            items: &thread,
            turn_running: running,
            turns: Some(&turns),
            ..ThreadSource::default()
        };
        let shown = blocks_of(&source, &IndexMap::new(), &|_| "just now".to_owned(), NOW);
        let Block::Turn(block) = &shown[1] else {
            panic!("a turn")
        };
        block.spent.clone()
    };
    let over = spent_of(false).expect("its time");
    assert_eq!((over.total, over.place), (230_000.0, 190_000.0));
    assert_eq!(spent_of(true), None);
}
