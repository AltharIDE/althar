//! The renderer's `shared/conversation`: the one conversation model every screen with a thread and a composer stands on
//! (AGENTS.md, "A screen with a conversation"): the thread and what the person does in it ([`model`]), who leads it
//! ([`lead`]), what its composer says ([`composer`], [`picks`]), and
//! what is done with words selected in it ([`quote_selected`]).

pub mod awaited;
pub mod composer;
pub mod earlier;
pub mod lead;
pub mod live_thread;
pub mod model;
#[cfg(feature = "views")]
pub mod moving;
mod on_its_way;
pub mod picks;
#[cfg(feature = "views")]
pub mod quote_selected;

pub use lead::{Lead, Saying};
pub use live_thread::{Composing, Hears, LiveThread, SameItems, session_of};
pub use model::{Conversation, ConversationOf, Head, start_of};
