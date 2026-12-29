//! The connection to an agent over the Agent Client Protocol (`provider-adapters/src/connection`). No ACP type appears in
//! what it does for its callers beyond the names ACP gives a tool's kind and state, so a native adapter for one agent
//! (ADR-002) can stand in without callers changing.

use std::sync::Arc;

use futures_util::future::BoxFuture;

mod activity;
mod asking;
mod background;
mod check_server;
mod client;
mod connect;
mod events;
mod normalize;
mod options;
mod permissions;
mod prompt;
mod qualification;
mod questions;
pub(crate) mod rpc;
mod session;
mod start;
mod steering;
mod turn;
pub(crate) mod wire;

pub use activity::{
    SubAgentCall, WebCall, page_of, pages_in, parent_of, sub_agent_of, web_call_of,
};
pub use background::{Taken, take_background};
pub use connect::{
    AgentInfo, Closed, ConnectOptions, Connection, Connector, McpTransports, ProcessInfo, Spawned,
    Transport,
};
pub use events::*;
pub use normalize::{answer_of, change_of, handed_of, normalize, normalize_usage, terminal_of};
pub use options::normalize_options;
pub use permissions::*;
pub use prompt::{PromptFile, PromptImage, PromptPart, Takes, carried_refusal, prompt_blocks};
pub use qualification::{CheckFailed, OnProcess, qualify};
pub use questions::*;
pub use session::{Session, Turn};
pub use start::{McpServer, NewSessionOptions, Refusals};
pub use wire::{Input, LONGEST_MESSAGE, Output};

/// Decides a permission request.
pub type Decides =
    Arc<dyn Fn(PermissionRequest) -> BoxFuture<'static, PermissionDecision> + Send + Sync>;

/// Answers a question the agent asks the person.
pub type Asks = Arc<dyn Fn(Question) -> BoxFuture<'static, QuestionAnswer> + Send + Sync>;

/// Brings an agent's work on its worker back.
pub type Checkpoint = Arc<
    dyn Fn() -> BoxFuture<'static, Result<(), crate::failures::AgentRequestFailed>> + Send + Sync,
>;
