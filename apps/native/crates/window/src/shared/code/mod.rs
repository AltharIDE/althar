//! The renderer's `shared/code`: the code a thread's agent names, as the thread's screen offers it to the kit (PORTING.md).
//! `bench` is the workbench's width, `finds` what the names in a thread's messages name, `file_picture` a picture a
//! markdown file names (`picture_view` draws it), `named` where a name is among a thread's, `open_in` the editors on this computer and `code_host` the file beside the thread.

pub mod bench;
pub mod code_host;
pub mod file_picture;
pub mod finds;
#[cfg(feature = "views")]
pub mod kept_lines;
pub mod named;
pub mod open_in;
#[cfg(feature = "views")]
pub mod picture_view;
#[cfg(feature = "views")]
pub mod view;
