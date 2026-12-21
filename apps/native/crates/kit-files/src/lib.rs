//! The kit's files area, `packages/ui/src/files`: the viewers of documents, notebooks, workbooks, slides and PDFs.
//! It stands on `althar-kit` alone, and will on the reading parts (`althar-kit-reads`) once they are ported: until
//! then a notebook's words and code are drawn by `notebook_parts`. Areas never import each other
//! (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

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
