//! The renderer's `shared/files`: which files the window shows as what they are, and opening one in the app its kind has
//! (PORTING.md). `FileBeside.tsx` is a view: its panel is the kit's `FilePanel`, with these two modules' answers.

pub mod address;
pub mod own_app;
pub mod shown;
#[cfg(feature = "views")]
pub mod viewing;
