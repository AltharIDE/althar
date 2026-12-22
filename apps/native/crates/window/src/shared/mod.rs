//! The renderer's `shared/`: what several screens stand on, by area, each a folder as the renderer's
//! (`apps/desktop/src/renderer/shared/<area>`). A view model here is GPUI-free (`crate::model`); what draws it is in
//! `crate::views`.
//!
//! Each area is behind its porter's switch until it compiles, passes clippy and its tests (PORTING.md).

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
pub mod window;
pub mod words;
