//! Other tools' work on this computer (docs/decisions/folders-and-runs.md, "Bringing in other tools' work"; DEV-211, DEV-37):
//! where each keeps it ([`places`]), what their own records say ([`stores`]), the setups they keep in a repository
//! ([`setups`]) and the conversations Claude Code and Codex had there ([`conversations`]), put together as what was left for a
//! project's repositories ([`look`]). Nothing here changes anything of another tool's.

pub mod conversations;
pub mod look;
pub mod open;
pub mod places;
mod reading;
pub mod setups;
pub mod stores;
