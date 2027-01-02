//! What a place shows while a slow read comes: the shape of what is coming, said for those who can't see it.

use althar_window::shared::window::pending::{Pending, pending_label};
use althar_words::words;

#[test]
fn shows_the_shape_of_what_is_coming_and_says_what_is_being_read() {
    let text = words().app.shared.pending;
    assert_eq!(pending_label(Pending::Thread), text.thread);
    assert_eq!(pending_label(Pending::Workspace), text.home);
}

#[test]
fn does_the_same_for_a_page_and_for_a_part_of_a_screen() {
    assert_eq!(
        pending_label(Pending::Page),
        words().app.shared.pending.page
    );
    assert_eq!(
        pending_label(Pending::Part("Reading the board")),
        "Reading the board"
    );
}
