//! The renderer's `data/`, its window side (docs/plans/native.md, "The data layer"): what a screen holds of its
//! workspace's store while it shows ([`held`]), and Althar's settings as a screen changes them ([`setting`]). The rest of
//! `data/` (the client, the reads and their feed, the live lane, presses) is althar-client's: `Calls`, `Reads`,
//! `Presses`, `Workspace::press`.

pub mod agent_renames;
pub mod boards;
pub mod checked_watch;
pub mod gone_at_once;
pub mod held;
pub mod in_turn;
pub mod merges;
pub mod models;
pub mod open;
pub mod setting;
pub mod when_green;
pub mod while_shown;
pub mod workspace_connection;

pub use held::Holds;
pub use setting::Setting;
