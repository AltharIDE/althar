//! Keep for later, and why a task Done or Keep for later didn't move.

use althar_window::shared::calls::{takes_keep, unmoved_text, unmoved_why};

#[test]
fn keep_for_later_is_offered_on_a_finished_task_waiting_in_needs_you_held_for_ship_or_not_but_not_with_its_pull_request_open()
 {
    assert!(takes_keep("ready", None, false));
    assert!(takes_keep("ready", Some("running"), false));
    assert!(!takes_keep("ready", None, true));
    assert!(!takes_keep("ready", Some("done"), false));
    assert!(!takes_keep("ready", Some("abandoned"), false));
    assert!(!takes_keep("waiting", None, false));
}

#[test]
fn says_why_a_task_it_was_answered_for_didnt_move_by_how_it_reads_now() {
    let text = unmoved_text();
    assert_eq!(unmoved_why("ready", true), text.pull_open);
    assert_eq!(unmoved_why("waiting", true), text.pull_open);
    assert_eq!(unmoved_why("waiting", false), text.waits);
    assert_eq!(unmoved_why("running", false), text.other);
}
