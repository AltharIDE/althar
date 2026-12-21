//! The renderer's `shared/conversation`: the one conversation model every screen with a thread and a composer stands on
//! (AGENTS.md, "A screen with a conversation"): the thread and what the person does in it ([`model`]), who leads it
//! ([`lead`]).

pub mod lead;
pub mod model;

pub use lead::{Lead, Saying};
pub use model::{Conversation, ConversationOf, Head};
