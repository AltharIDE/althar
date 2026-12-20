//! What the window keeps on disk of its own (docs/plans/native/renderer.md, "Window state kept on disk by the
//! renderer"): its tabs, drafts, folds and widths, by the keys the renderer kept them under in `localStorage`
//! ([`Saved`]), kept natively and moved from the Electron profile's storage on the first launch so nobody loses a draft.

pub mod saved;

pub use saved::{Saved, Writer};
