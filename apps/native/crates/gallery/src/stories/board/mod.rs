//! `packages/ui/src/board`' stories, whose components are `crates/kit-board`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

#[cfg(feature = "wip-cards")]
pub mod accept_card;
#[cfg(feature = "wip-cards")]
pub mod artifact_tile;
#[cfg(feature = "wip-board")]
pub mod board;
#[cfg(feature = "wip-board-card")]
pub mod board_card;
#[cfg(feature = "wip-cards")]
pub mod call_card;
#[cfg(feature = "wip-rows")]
pub mod folded_row;
#[cfg(feature = "wip-rows")]
pub mod kept_row;
#[cfg(feature = "wip-next")]
pub mod next_line;
#[cfg(feature = "wip-next")]
pub mod next_row;
#[cfg(feature = "wip-cards")]
pub mod scratch_shelf;
#[cfg(feature = "wip-rows")]
pub mod settle_ways;
#[cfg(feature = "wip-rows")]
pub mod settled_row;
#[cfg(feature = "wip-cards")]
pub mod work_card;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    #[cfg(feature = "wip-board-card")]
    board_card::register(registry);
    #[cfg(feature = "wip-board")]
    board::register(registry);
    #[cfg(feature = "wip-next")]
    next_line::register(registry);
    #[cfg(feature = "wip-next")]
    next_row::register(registry);
    #[cfg(feature = "wip-cards")]
    accept_card::register(registry);
    #[cfg(feature = "wip-cards")]
    call_card::register(registry);
    #[cfg(feature = "wip-cards")]
    work_card::register(registry);
    #[cfg(feature = "wip-cards")]
    artifact_tile::register(registry);
    #[cfg(feature = "wip-cards")]
    scratch_shelf::register(registry);
    #[cfg(feature = "wip-rows")]
    folded_row::register(registry);
    #[cfg(feature = "wip-rows")]
    kept_row::register(registry);
    #[cfg(feature = "wip-rows")]
    settled_row::register(registry);
    #[cfg(feature = "wip-rows")]
    settle_ways::register(registry);
    let _ = registry;
}
