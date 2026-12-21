#![cfg(feature = "wip-project")]
//! A project's home, its conversation and board shown and hidden by their toggles: one always shows; from another view, a
//! toggle goes home with its pane showing.

use althar_window::features::project::rooms::{
    HomeRoom, Pane, Room, Shown, is_home, shown_of, toggled,
};

#[test]
fn are_the_homes_three_layouts_and_nothing_of_another_view() {
    assert!(
        [Room::Both, Room::Talk, Room::Board]
            .into_iter()
            .all(is_home)
    );
    assert!(
        ![Room::Automations, Room::Artifacts, Room::Settings]
            .into_iter()
            .any(is_home)
    );
    assert_eq!(
        shown_of(Room::Both),
        Shown {
            talk: true,
            board: true
        }
    );
    assert_eq!(
        shown_of(Room::Board),
        Shown {
            talk: false,
            board: true
        }
    );
    assert_eq!(
        shown_of(Room::Settings),
        Shown {
            talk: false,
            board: false
        }
    );
}

#[test]
fn hide_one_where_both_show_show_it_again_beside_the_other_and_keep_the_only_one_showing() {
    assert_eq!(
        toggled(Room::Both, HomeRoom::Both, Pane::Board),
        HomeRoom::Talk
    );
    assert_eq!(
        toggled(Room::Both, HomeRoom::Both, Pane::Talk),
        HomeRoom::Board
    );
    assert_eq!(
        toggled(Room::Talk, HomeRoom::Talk, Pane::Board),
        HomeRoom::Both
    );
    assert_eq!(
        toggled(Room::Board, HomeRoom::Board, Pane::Talk),
        HomeRoom::Both
    );
    assert_eq!(
        toggled(Room::Talk, HomeRoom::Talk, Pane::Talk),
        HomeRoom::Talk
    );
    assert_eq!(
        toggled(Room::Board, HomeRoom::Board, Pane::Board),
        HomeRoom::Board
    );
}

#[test]
fn go_back_home_from_another_view_as_it_was_where_the_pane_showed_there_beside_the_other_where_it_didnt()
 {
    assert_eq!(
        toggled(Room::Settings, HomeRoom::Board, Pane::Board),
        HomeRoom::Board
    );
    assert_eq!(
        toggled(Room::Settings, HomeRoom::Both, Pane::Talk),
        HomeRoom::Both
    );
    assert_eq!(
        toggled(Room::Automations, HomeRoom::Board, Pane::Talk),
        HomeRoom::Both
    );
}
