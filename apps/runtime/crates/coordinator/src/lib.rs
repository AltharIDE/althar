//! The runtime's coordinator layer, as far as it is ported.
//!
//! A tool that starts or answers a task awaits all that does so, down to git, and a future holds what it awaits by value: one
//! handed on is boxed (`Box::pin`), so a call takes little of the stack of the thread that polls it.
#![warn(clippy::large_futures)]

pub mod canvases;
pub mod drafting;
pub mod helpers;
pub mod moving;
pub mod overlaps;
pub mod picks;
pub mod saying;
pub mod settings;
pub mod situations;
pub mod tools;
