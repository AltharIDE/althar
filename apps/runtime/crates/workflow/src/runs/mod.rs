//! A task's runs (packages/runtime/src/workflow/runs): so far what follows the person's words, and the
//! checkouts its tasks work in.

pub mod checkouts;
mod person;
mod retiring;
mod stranded;

pub use person::follow_person;
pub(crate) use retiring::retire_run;
pub use stranded::mend_stranded_ships;
