#![cfg(feature = "wip-project")]
//! Clearing the coordinator's chat from the project's conversation (`tests/renderer/features/project/clearChat.test.tsx`):
//! only the rules of `useClearChat` that those cases show through the screen are here, each as the part of its case that
//! asks what the hook answers: what /clear asks, and whether the line where the view was cleared is drawn. The cases that
//! render the project, press a button or read the thread are the view model's and the view's.

use althar_window::features::project::clear_chat::{
    CLEAR_COMMAND, ClearKind, Command, cleared_line_shown, command,
};

#[test]
fn asks_the_same_question_on_clearing_the_view_and_is_not_said_to_the_coordinator() {
    assert_eq!(CLEAR_COMMAND, "/clear");
    // Typed in the composer, it asks on clearing the view, and is not sent.
    let asked = command("/clear", true);
    assert_eq!(asked, Command::Asks(Some(ClearKind::View)));
    assert!(asked.is_command());
    assert_eq!(
        command("  /clear\n", true),
        Command::Asks(Some(ClearKind::View))
    );
    assert_eq!(command("/clear it", true), Command::Not);
    assert!(!command("Where were we?", true).is_command());
}

#[test]
fn does_nothing_where_there_is_no_conversation_and_still_is_not_said() {
    let asked = command("/clear", false);
    assert_eq!(asked, Command::Asks(None));
    assert!(asked.is_command());
}

#[test]
fn offers_the_earlier_conversation_and_undo() {
    // The view was cleared, with nothing more of the thread before it: the line is drawn.
    assert!(cleared_line_shown(true, false, false));
}

#[test]
fn is_not_drawn_while_the_view_is_whole_or_while_more_of_the_thread_comes_before_it() {
    assert!(!cleared_line_shown(false, false, false));
    assert!(!cleared_line_shown(true, true, false));
}

#[test]
fn keeps_its_way_back_with_the_earlier_conversation_open_though_there_is_more_of_it_to_read() {
    assert!(cleared_line_shown(true, true, true));
}

#[test]
fn does_not_take_an_empty_cleared_thread_for_a_new_projects() {
    // A cleared view with no items is still a cleared view: its line is drawn.
    assert!(cleared_line_shown(true, false, false));
}
