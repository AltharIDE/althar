//! Web content for the native app (docs/plans/native.md, "What GPUI lacks", Webviews): pages beside a conversation,
//! canvases, offscreen screenshots and PDF export, drawn by CEF in a helper process the window starts on demand
//! (`althar-web-helper`) and stops a little after the last page closes.
//!
//! This crate is what neither GPUI nor CEF needs to say: the protocol between the window and the helper, a page's
//! frames over shared memory, CEF's download the first time a page opens, the helper's lifetime, and the rules
//! Electron's main process kept for pages and canvases (`apps/desktop/src/main/browser`, `canvases`), each module
//! naming the file it ports.

pub mod frames;
pub mod install;
pub mod lifetime;
pub mod process;
pub mod protocol;
pub mod rules;
pub mod web;
