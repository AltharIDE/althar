//! The page beside a conversation (the renderer's `features/browser`, ADR-100), as the window reaches it: where a web
//! address opens ([`opener`]), and the app's web content that opens it ([`host`]). The page and its bar are
//! `althar-web-view`'s, which the app puts beside the conversation.

pub mod again;
#[cfg(feature = "views")]
pub mod host;
pub mod opener;
pub mod pages;
#[cfg(feature = "views")]
pub mod tab_view;
