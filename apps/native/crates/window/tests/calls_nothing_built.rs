//! A change its lead built nothing for, and a review whose lead finished with nothing drafted to post.

use althar_window::shared::calls::{ask_of, is_finished, is_settleable, takes_done};
use althar_window::shared::tasks::waiting::{
    ReadyTask, Reviewing, kind_words, ready_text, ready_word_of,
};

#[test]
fn is_nothing_built_not_ready_to_accept() {
    let empty = ReadyTask {
        kind: Some("change"),
        nothing_built: true,
        ..ReadyTask::default()
    };
    assert_eq!(ready_word_of(&empty), kind_words::nothing_built());
    assert_eq!(
        ready_word_of(&ReadyTask {
            kind: Some("change"),
            ..ReadyTask::default()
        }),
        kind_words::ready()
    );
}

#[test]
fn is_a_merge_conflict_where_its_lead_handed_it_back_as_its_card_says() {
    let handed = ReadyTask {
        kind: Some("change"),
        nothing_built: true,
        handed_back: Some("a conflict"),
        ..ReadyTask::default()
    };
    assert_eq!(ready_word_of(&handed), ready_text::merge_conflict());
}

#[test]
fn reads_the_same_in_the_header_and_the_board_card() {
    assert_eq!(
        ready_word_of(&ReadyTask {
            nothing_built: true,
            ..ReadyTask::default()
        }),
        kind_words::nothing_built()
    );
    assert_eq!(ready_word_of(&ReadyTask::default()), kind_words::ready());
}

#[test]
fn settles_as_done_and_a_change_with_work_on_it_does_not() {
    assert!(is_settleable("change", "ready", Some(true)));
    assert!(takes_done("change", None, Some(true)));
    assert!(!is_settleable("change", "ready", None));
    assert!(!takes_done("change", None, None));
}

#[test]
fn leads_to_what_its_lead_leaves_to_the_person_the_last_line_that_asks_else_its_last_line() {
    assert_eq!(
        ask_of(Some("Zen has no balance API.\n\nWhich way do you want?\n1. Scrape the dashboard\n2. Ask for an API")).as_deref(),
        Some("Which way do you want?")
    );
    assert_eq!(
        ask_of(Some(
            "Built nothing.\n- Waiting on a key\n- Needs a decision"
        ))
        .as_deref(),
        Some("Needs a decision")
    );
    assert_eq!(ask_of(Some("  \n")), None);
    assert_eq!(ask_of(None), None);
}

#[test]
fn a_review_whose_lead_finished_with_nothing_drafted_settles_as_done_and_one_with_a_draft_waits_for_it_to_be_posted()
 {
    let none = Reviewing {
        posted: false,
        waiting: Some(false),
        drafted: Some(false),
    };
    assert!(is_finished("review", "ready", Some(none)));
    assert!(takes_done("review", Some(none), None));
    // One whose draft the person discarded, or one whose draft waits.
    assert!(!takes_done(
        "review",
        Some(Reviewing {
            drafted: Some(true),
            ..none
        }),
        None
    ));
    assert!(!takes_done(
        "review",
        Some(Reviewing {
            drafted: Some(true),
            waiting: Some(true),
            ..none
        }),
        None
    ));
    assert!(!is_finished("review", "working", Some(none)));
}
