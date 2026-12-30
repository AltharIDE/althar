//! A task's runs (packages/runtime/src/workflow/runs): so far a plan's run as it is made, changed and taken back before
//! anything of it begins, what follows the person's words, and the checkouts its tasks work in.

pub mod admission;
pub mod checkouts;
mod person;
pub mod record;
mod retiring;
mod stranded;
pub mod untouched;

pub use person::follow_person;
pub(crate) use retiring::retire_run;
pub use stranded::mend_stranded_ships;
