//! The renderer's `shared/files`: which files the window shows as what they are, and opening one in the app its kind has
//! ([`own_app`]). Beside a conversation, the kit's `FilePanel` shows one with these modules' answers.

pub mod address;
pub mod own_app;
pub mod shown;
#[cfg(feature = "views")]
pub mod viewing;
