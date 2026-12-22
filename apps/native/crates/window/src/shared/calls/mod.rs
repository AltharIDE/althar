//! The renderer's `shared/calls` (its `.ts` files): what waits on the person by kind, a permission call as the kit asks
//! it and its answer as the runtime takes it, an agent's question between the runtime's terms and the kit's, and a
//! call's command in a line.
//!
//! Where the TS reads the kit's `commandGlance` (`call_command`, `permissions`), the caller gives it as a function: the
//! kit is not a dependency of the window's view models yet (they build without GPUI).

mod call_command;
mod mcp_servers;
mod model;
mod permissions;
mod questions;

pub use call_command::{Glance, command_of, title_of};
pub use mcp_servers::server_brand;
pub use model::{
    answered_elsewhere, ask_of, call_kind_of, command_line, is_finished, is_settleable, takes_done,
    takes_keep, unmoved_text, unmoved_why, where_of,
};
pub use permissions::{
    Asks, Decision, IrreversibleCard, IrreversibleThrough, PermissionAnswer, PermissionRequest,
    PermissionScope, Reply, Scopes, permission_of, reply_of, rule_kind_words, rule_words_of,
    tool_phrase, waited_for, waited_words,
};
pub use questions::{
    QuestionAnswer, QuestionOption, QuestionPart, QuestionPick, answers_of, brief_of, more_of,
    parts_of, picked_of, question_text,
};
