//! What a screen reads of a snapshot: a board, Home, a thread, cards by id, each the same while its parts are.

mod selectors;

pub use selectors::{
    Board, HeldPart, HomeCall, HomeScreen, Part, Screens, Selector, Thread, board, cards_by_id,
    home, locale_compare, presses_held, thread,
};
