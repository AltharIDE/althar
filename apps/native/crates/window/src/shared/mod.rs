//! The renderer's `shared/`: what several screens stand on, by area, each a folder as the renderer's
//! (`apps/desktop/src/renderer/shared/<area>`). A view model here is GPUI-free (`crate::model`); what draws it is in
//! `crate::views`.
//!
//! Each area is behind its porter's switch until it compiles, passes clippy and its tests (PORTING.md).

#[cfg(feature = "wip-account")]
pub mod account;
#[cfg(feature = "wip-calls")]
pub mod calls;
#[cfg(feature = "wip-cards")]
pub mod cards;
#[cfg(feature = "wip-code")]
pub mod code;
#[cfg(feature = "wip-composer")]
pub mod composer;
#[cfg(feature = "wip-conversation")]
pub mod conversation;
#[cfg(feature = "wip-files")]
pub mod files;
pub mod instructions;
#[cfg(feature = "wip-items")]
pub mod items;
#[cfg(feature = "wip-merges")]
pub mod merges;
#[cfg(feature = "wip-models")]
pub mod models;
#[cfg(feature = "wip-repositories")]
pub mod repositories;
#[cfg(feature = "wip-tasks")]
pub mod tasks;
#[cfg(feature = "wip-thread")]
pub mod thread;
#[cfg(feature = "wip-window")]
pub mod window;
#[cfg(feature = "wip-words")]
pub mod words;
