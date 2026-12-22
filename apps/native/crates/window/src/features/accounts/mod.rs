//! An agent's accounts (the renderer's `features/accounts`, ADR-012): signing one in, a new one or one again (`sign_in`),
//! drawn in the line it is for (`view`), and removing one with a moment to take it back (`removal`). The list of an
//! agent's accounts itself is Settings' (`features::settings::agents_view`).

pub mod removal;
pub mod sign_in;
#[cfg(feature = "views")]
pub mod view;
