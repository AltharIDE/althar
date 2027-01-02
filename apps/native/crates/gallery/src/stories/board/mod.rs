//! `packages/ui/src/board`' stories, whose components are `crates/kit-board`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

pub mod accept_card;
pub mod artifact_tile;
#[allow(
    clippy::module_inception,
    reason = "each component's stories are a module named after it, Board's too"
)]
pub mod board;
pub mod board_card;
pub mod call_card;
pub mod chips;
pub mod folded_row;
pub mod kept_row;
pub mod moving;
pub mod next_line;
pub mod next_row;
pub mod scratch_shelf;
pub mod settle_ways;
pub mod settled_row;
pub mod work_card;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    board_card::register(registry);
    chips::register(registry);
    board::register(registry);
    moving::register(registry);
    next_line::register(registry);
    next_row::register(registry);
    accept_card::register(registry);
    call_card::register(registry);
    work_card::register(registry);
    artifact_tile::register(registry);
    scratch_shelf::register(registry);
    folded_row::register(registry);
    kept_row::register(registry);
    settled_row::register(registry);
    settle_ways::register(registry);
    let _ = registry;
}
