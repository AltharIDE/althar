//! An agent's accounts (the renderer's `features/accounts`, ADR-012): signing one in, a new one or one again (`sign_in`),
//! drawn in the line it is for (`view`).
//!
//! Not ported yet: the list of an agent's accounts itself (`AgentAccounts`, `useAccountRemoval`), which is Settings'.

pub mod sign_in;
#[cfg(feature = "views")]
pub mod view;
