//! A project's screen (the renderer's `features/project`): its conversation with the coordinator, its asides and the
//! cards its thread draws, beside its board.

pub mod asides;
pub mod asides_model;
pub mod card;
#[cfg(feature = "views")]
pub mod card_view;
pub mod clear_chat;
pub mod drafting_card;
#[cfg(feature = "views")]
pub mod first_connections_card;
pub mod first_connections_view;
#[cfg(feature = "views")]
pub mod flight;
pub mod front;
pub mod header_reads;
pub mod hidden_cards;
pub mod model;
pub mod plan_card;
pub mod room;
pub mod rooms;
#[cfg(feature = "views")]
pub mod runs;
pub mod runs_on;
#[cfg(feature = "views")]
pub mod screen;
pub mod search;
pub mod talk;
#[cfg(feature = "views")]
pub mod talk_view;
pub mod task_ask_of;
#[cfg(feature = "views")]
pub mod view;
pub mod worker_placement;
