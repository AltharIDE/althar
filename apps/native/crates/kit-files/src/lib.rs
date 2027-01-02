//! The kit's files area, `packages/ui/src/files`: the viewers of documents, notebooks, workbooks, slides and PDFs.
//! It stands on `althar-kit` alone: areas never import each other (`packages/ui/layers.js`), so a notebook's words and
//! code are drawn by `notebook_parts`.
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

mod a11y;
mod bar;
mod field;
mod file_panel;
mod file_viewer;
#[cfg(test)]
mod harness;
mod media;
mod notebook;
mod notebook_parts;
mod pages;
mod readers;
mod rows;
mod sheet;

pub use bar::*;
pub use file_panel::*;
pub use file_viewer::*;
pub use media::*;
pub use notebook::*;
pub use pages::*;
pub use readers::*;
pub use rows::*;
pub use sheet::*;
