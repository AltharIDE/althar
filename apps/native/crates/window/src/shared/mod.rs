//! What several screens stand on, a folder for each area. A view model here is GPUI-free (`crate::model`); what draws it
//! is beside it, in a `view.rs` or `*_view.rs` behind the `views` feature.

pub mod account;
pub mod calls;
pub mod cards;
pub mod code;
pub mod composer;
#[cfg(feature = "views")]
pub mod computer;
pub mod computers;
pub mod conversation;
#[cfg(feature = "views")]
pub mod dictation;
pub mod files;
pub mod instructions;
pub mod items;
pub mod merges;
pub mod models;
pub mod relay;
pub mod repositories;
pub mod tasks;
pub mod thread;
pub mod ticks;
pub mod unsent;
pub mod window;
pub mod words;
