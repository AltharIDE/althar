//! What an agent asks, as the rules read it and a person is shown it (packages/runtime/src/policy): a command line's
//! words as a shell splits it, and the line at a glance ([`shell`]); a tool's name in plain words ([`tools`]); a
//! question's headline ([`questions`]). What the rules decide of a request comes with the layer that asks them.

pub mod questions;
pub mod shell;
pub mod tools;
