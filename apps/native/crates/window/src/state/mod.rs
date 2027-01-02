//! What the window keeps on disk of its own (docs/plans/native/renderer.md, "Window state kept on disk by the
//! renderer"): its tabs, drafts, folds and widths, by the keys the renderer kept them under in `localStorage`
//! ([`Saved`]), kept natively in the window folder ([`disk`]) and moved from the Electron profile's storage on the first
//! launch ([`electron`]) so nobody loses a draft.

pub mod disk;
pub mod electron;
pub mod saved;

pub use disk::{Opened, Says, Written, open};
pub use saved::{Saved, Writer};
