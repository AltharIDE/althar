//! A thread's items (packages/runtime/src/store/threads): what each kind keeps ([`content`]), how they are written
//! ([`write`]), what an agent says and does as it streams made into them ([`recorder`]), and the thread said as text
//! ([`transcript`]), an issue's changes ([`change_words`]) and what an agent last did ([`last_done`]) in words.

pub mod change_words;
pub mod changes_sent;
mod content;
pub mod last_done;
pub mod recorder;
pub mod said_items;
mod shape;
mod shapes;
pub mod transcript;
pub mod transcript_end;
#[rustfmt::skip]
mod whole;
mod write;

pub use content::{Content, names_a_field};
pub use write::{
    Added, AltharCall, At, Links, ToolItem, add_item, add_linked, add_note, keep_althar_call,
    move_to_end, tool_item, update_item, update_quietly,
};
