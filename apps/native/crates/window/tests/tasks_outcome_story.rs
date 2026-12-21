//! What a task came to, as its Outputs page tells it: the part of its story that says what it is apart from the rest.
//!
//! Not ported: "a piece of evidence" (`pieceOf`, of `shared/thread/evidence`, the thread's) in this file's TS.

use althar_window::shared::tasks::{Story, split_story};

fn story(lede: &str, rest: &str) -> Story {
    Story {
        lede: lede.into(),
        rest: rest.into(),
    }
}

#[test]
fn takes_a_lists_first_item_as_what_it_is_and_keeps_the_rest_of_the_list_with_what_follows() {
    assert_eq!(
        split_story("- Checkout retries once\n- The limit is 3\n\nTested by hand."),
        story(
            "Checkout retries once",
            "- The limit is 3\n\nTested by hand."
        )
    );
    assert_eq!(split_story("* One thing"), story("One thing", ""));
}

#[test]
fn says_nothing_of_what_it_is_where_its_story_is_all_headings() {
    assert_eq!(
        split_story("## Why\n\n### How"),
        story("", "## Why\n\n### How")
    );
}

#[test]
fn a_first_paragraph_that_runs_long_gives_its_first_sentences_and_a_heading_over_it_is_skipped() {
    let long = format!("{} The end.", "Word word word. ".repeat(30).trim());
    let split = split_story(&format!("# Title\n\n{long}\n\nSecond."));
    assert!(split.lede.len() < 320 && split.lede.starts_with("Word word word."));
    assert!(split.rest.ends_with("# Title\n\nSecond."), "{}", split.rest);
    assert_eq!(
        split_story("One.\n\nTwo.\n\nThree."),
        story("One.", "Two.\n\nThree.")
    );
}
