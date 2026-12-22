//! One of the project's canvases beside a conversation (the renderer's `features/canvases`, ADR-104), on its workbench:
//! the kit's `CanvasPanel` with what is on it drawn by its kind. Which version shows, its words and its comments are
//! [`model`]'s; the panel is [`view`]'s, and a page or boards are drawn in the app's web content
//! ([`super::browser::host::PageHost::canvas`]).

#[cfg(feature = "views")]
pub mod actions;
pub mod model;
pub mod save;
#[cfg(feature = "views")]
pub mod view;
