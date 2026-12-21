//! Web content for the native app (docs/plans/native.md, "What GPUI lacks", Webviews): pages beside a conversation,
//! canvases, offscreen screenshots and PDF export, drawn by CEF in a helper process the window starts on demand
//! (`althar-web-helper`) and stops a little after the last page closes.
//!
//! This crate is what neither GPUI nor CEF needs to say: the protocol between the window and the helper, a page's
//! frames over shared memory, CEF's download the first time a page opens, the helper's lifetime, and the rules
//! Electron's main process kept for pages and canvases (`apps/desktop/src/main/browser`, `canvases`), each module
//! naming the file it ports.

pub mod addresses;
pub mod agent;
pub mod bridge;
pub mod canvases;
pub mod cookies;
pub mod devices;
pub mod drive;
pub mod driving;
pub mod element_words;
pub mod frames;
pub mod guards;
pub mod install;
pub mod lifetime;
pub mod picked;
pub mod process;
pub mod protocol;
pub mod rules;
pub mod web;
