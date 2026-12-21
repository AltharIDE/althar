//! The kit's board area, `packages/ui/src/board`: the board of tasks and its cards. It stands on `althar-kit`
//! alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match. What the cards and rows share (`Board.module.css`'s card and row, and
//! `CardTitle`) is [`card`].

mod accept_card;
mod artifact_tile;
#[cfg(feature = "wip-board")]
mod board;
mod board_card;
mod call_card;
pub mod card;
mod chips;
mod folded_row;
#[cfg(test)]
mod harness;
mod kept_row;
#[cfg(feature = "wip-next")]
mod next_line;
mod next_row;
mod scratch_shelf;
mod settle_ways;
mod settled_row;
mod work_card;

pub use accept_card::*;
pub use artifact_tile::*;
#[cfg(feature = "wip-board")]
pub use board::*;
pub use board_card::*;
pub use call_card::*;
pub use card::{BOARD, Open, Shape, board_list, card, card_title};
pub use chips::*;
pub use folded_row::*;
pub use kept_row::*;
#[cfg(feature = "wip-next")]
pub use next_line::*;
pub use next_row::*;
pub use scratch_shelf::*;
pub use settle_ways::*;
pub use settled_row::*;
pub use work_card::*;
