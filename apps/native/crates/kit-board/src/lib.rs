//! The kit's board area, `packages/ui/src/board`: the board of tasks and its cards. It stands on `althar-kit`
//! alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match. What the cards and rows share (`Board.module.css`'s card and row, and
//! `CardTitle`) is [`card`].

pub mod card;
#[cfg(test)]
mod harness;
#[cfg(feature = "wip-board-card")]
mod board_card;
#[cfg(feature = "wip-board")]
mod board;
#[cfg(feature = "wip-next")]
mod next_line;
#[cfg(feature = "wip-next")]
mod next_row;
#[cfg(feature = "wip-cards")]
mod accept_card;
#[cfg(feature = "wip-cards")]
mod call_card;
#[cfg(feature = "wip-cards")]
mod work_card;
#[cfg(feature = "wip-cards")]
mod artifact_tile;
#[cfg(feature = "wip-cards")]
mod scratch_shelf;
#[cfg(feature = "wip-rows")]
mod folded_row;
#[cfg(feature = "wip-rows")]
mod kept_row;
#[cfg(feature = "wip-rows")]
mod settled_row;
#[cfg(feature = "wip-rows")]
mod settle_ways;

pub use card::{Card, CardTitle, Open, Shape};
#[cfg(feature = "wip-board-card")]
pub use board_card::*;
#[cfg(feature = "wip-board")]
pub use board::*;
#[cfg(feature = "wip-next")]
pub use next_line::*;
#[cfg(feature = "wip-next")]
pub use next_row::*;
#[cfg(feature = "wip-cards")]
pub use accept_card::*;
#[cfg(feature = "wip-cards")]
pub use call_card::*;
#[cfg(feature = "wip-cards")]
pub use work_card::*;
#[cfg(feature = "wip-cards")]
pub use artifact_tile::*;
#[cfg(feature = "wip-cards")]
pub use scratch_shelf::*;
#[cfg(feature = "wip-rows")]
pub use folded_row::*;
#[cfg(feature = "wip-rows")]
pub use kept_row::*;
#[cfg(feature = "wip-rows")]
pub use settled_row::*;
#[cfg(feature = "wip-rows")]
pub use settle_ways::*;
