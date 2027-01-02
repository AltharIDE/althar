//! A task's conflicts with the branch it goes into, and its lead resolving them (packages/runtime/src/workflow/conflicts;
//! docs/architecture/06, "Resolving a conflict"): what a round is, what it says and what it keeps. What moves one, as its lead's
//! turns end and its checks do, is with the changes it is on (`changes/resolving`).

pub mod base_only;
pub mod keeping;
pub mod resolution;
pub mod rounds;
pub mod words;
