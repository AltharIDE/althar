//! The renderer's `shared/tasks` (its `.ts` files; the components `LocalPlace` and `StandInPlace` are the views'):
//! where a task stands, what it waits for, its steps, its ship route and what it came to.

mod artifacts;
mod aside_title;
mod blockers;
pub mod by_thread;
mod checks;
mod generated;
#[cfg(feature = "views")]
pub mod kit_status;
pub mod local;
mod outcome;
pub mod run_address;
#[cfg(feature = "views")]
pub mod running;
mod shipping;
pub mod standing;
mod steps;
mod stuck;
mod task_status;
pub mod waiting;

pub use artifacts::canvas_of;
pub use aside_title::{TITLE, aside_title};
pub use blockers::{
    BlockerStands, Waiting, abandoned_blocker, blocker_words, open_blockers, stands_of,
};
pub use checks::{ChangeCheck, CheckState, check_of};
pub use generated::is_generated;
pub use outcome::{Story, split_story};
pub use shipping::{Shipping, commits_to_ship, ships_to_open};
pub use steps::{
    after_steps, is_automated_step, is_folded, step_index, step_names, step_now, stopped_words,
};
pub use stuck::stuck_words;
pub use task_status::{Standing, TaskStatus, task_status_of};
