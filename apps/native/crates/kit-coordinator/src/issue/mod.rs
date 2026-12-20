//! `coordinator/Issue`: an issue unfurled where its link was pasted, its key inline where a task came from, and a
//! task's issue with what its merge does to it.

mod issue_ref;
pub use issue_ref::*;

#[cfg(feature = "wip-issue")]
mod glyphs;
#[cfg(feature = "wip-issue")]
#[allow(clippy::module_inception)]
mod issue;
#[cfg(feature = "wip-issue")]
mod pixels;
#[cfg(feature = "wip-issue")]
pub use {glyphs::*, issue::*, pixels::*};
