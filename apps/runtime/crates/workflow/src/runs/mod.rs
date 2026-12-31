//! A task's runs (packages/runtime/src/workflow/runs): so far a plan's run as it is made, changed and taken back before
//! anything of it begins, what follows the person's words, and the checkouts its tasks work in.

pub mod admission;
mod after_stop;
pub mod answering;
mod answering_checkout;
mod beginning;
mod capacity;
pub mod carrying;
pub mod checkouts;
mod concluding;
mod connection;
mod ends;
mod follow;
mod holding;
mod kept_answers;
mod leading;
mod letting_go;
pub(crate) mod making;
mod moving_on;
mod outside;
mod person;
mod placing;
mod quiet;
pub mod record;
mod resuming;
mod retiring;
mod reviewing;
pub mod rounds;
mod service;
mod starting;
pub(crate) mod steps;
mod stranded;
mod stuck;
pub mod stuck_info;
pub mod tools;
mod turnstile;
pub mod untouched;
mod waiting;
mod watching;
pub(crate) mod worktrees;

pub use beginning::TurnsBegin;
pub(crate) use retiring::retire_run;
pub use service::{Parts, Runs};
pub use stranded::mend_stranded_ships;
