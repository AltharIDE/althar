//! Actions on commits held for Ship and findings after merge (the renderer's `changeActionsWords.test.ts`).
#![cfg(feature = "wip-board")]

mod board_fixtures;

use althar_contract::BoardTaskChangeMarkStands;
use althar_window::features::board::cards::{Several, several_said};
use althar_window::shared::tasks::standing::{
    NextThing, doing_words, done_here, label_words, next_words,
};
use board_fixtures::decoded;
use serde_json::json;

fn marks(stands: &[&str]) -> Vec<althar_contract::BoardTaskChangeMark> {
    let names = ["API", "Web", "Docs"];
    stands
        .iter()
        .enumerate()
        .map(|(at, stands)| decoded(json!({ "name": names[at], "stands": stands })))
        .collect()
}

#[test]
fn names_ship_including_the_retry_and_how_many_commits_it_sends_for_sight_and_a_screen_reader() {
    let ship = NextThing::Ship { commits: 3.0 };
    assert_eq!(next_words(&ship), "Ship");
    assert_eq!(doing_words(&ship), "Shipping");
    assert_eq!(label_words(&ship, "PR #12", false), "Ship 3 commits");
    assert_eq!(
        label_words(&ship, "PR #12", true),
        "Try shipping 3 commits again"
    );
    assert!(done_here(&ship));
}

#[test]
fn says_fix_it_acts_on_the_findings_after_that_merge_while_resolving_a_conflict_belongs_in_the_task()
 {
    let fix = NextThing::FixAfterMerge {
        words: "PR #12".to_owned(),
    };
    assert_eq!(next_words(&fix), "Fix it");
    assert_eq!(doing_words(&fix), "Fixing");
    assert_eq!(
        label_words(&fix, "PR #12", false),
        "The lead fixes them, and its fix goes up as a new pull request after PR #12"
    );
    assert!(done_here(&fix));
    assert!(!done_here(&NextThing::Resolve));
    assert!(!done_here(&NextThing::Fix {
        failing: vec!["test".to_owned()]
    }));
}

#[test]
fn says_nothing_for_no_changes_and_counts_several_drafts_as_drafts() {
    assert_eq!(several_said(&[]), None);
    assert_eq!(
        several_said(&marks(&["draft", "draft"])),
        Some(Several {
            words: "Both drafts".to_owned(),
            stands: BoardTaskChangeMarkStands::Draft,
        })
    );
    assert_eq!(
        several_said(&marks(&["draft", "draft", "ready"])),
        Some(Several {
            words: "2 of 3 drafts".to_owned(),
            stands: BoardTaskChangeMarkStands::Draft,
        })
    );
}
