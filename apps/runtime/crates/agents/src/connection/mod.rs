//! The connection to an agent over the Agent Client Protocol (`provider-adapters/src/connection`).

mod activity;
mod background;
mod events;
mod normalize;
mod options;
mod questions;

pub use activity::{
    SubAgentCall, WebCall, page_of, pages_in, parent_of, sub_agent_of, web_call_of,
};
pub use background::{Taken, take_background};
pub use events::*;
pub use normalize::{answer_of, change_of, handed_of, normalize, normalize_usage, terminal_of};
pub use options::normalize_options;
pub use questions::*;
