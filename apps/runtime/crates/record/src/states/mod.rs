//! Each state with a lifecycle, written by its own module here and nowhere else (packages/runtime/src/store/records:
//! `move`, `make` and the modules on them; docs/plans/refactor.md, 2.3): a row is made where its lifecycle starts, and
//! each move is checked against its lifecycle in `althar-domain`. One the lifecycle forbids fails under the tests, and in
//! a release is said in the log, with whose move it was, and made all the same. A write of one of these columns anywhere
//! else doesn't compile ([`crate::set`], [`crate::sql`]), and `moving` is this module's alone.

pub mod attention;
pub mod issue_changes;
pub mod issue_drafts;
pub mod links;
mod moving;
pub mod node_attempts;
pub mod plans;
pub mod review_drafts;
pub mod runs;
pub mod tasks;

pub use moving::{Move, MoveFrom};
