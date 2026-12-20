//! The kit's files area, `packages/ui/src/files`: the viewers of documents, notebooks, workbooks, slides and PDFs.
//! It stands on `althar-kit` alone and the reading parts (`althar-kit-reads`): areas never import each other
//! (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

// Behind the porter's switch while it is written (Cargo.toml's `wip-files`); it comes off once it compiles.
#[cfg(feature = "wip-files")]
mod wip {}
