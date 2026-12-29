//! A task's conflicts with the branch it goes into, and its lead resolving them (packages/runtime/src/workflow/conflicts;
//! docs/architecture/06, "Resolving a conflict"). So far a round under way ends where nobody follows its pull request any
//! more.

pub mod base_only;
pub mod rounds;
