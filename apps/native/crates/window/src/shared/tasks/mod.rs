//! The renderer's `shared/tasks` (its `.ts` files; the components `LocalPlace` and `StandInPlace` are the views'):
//! where a task stands, what it waits for, its steps, its ship route and what it came to.
//!
//! Not ported here: `running.ts` (the Running pill's rows, which stand on the thread's `RunContent`, the kit's
//! `RunningProcess` and the contract's worker helpers), `useDrafts.ts` and `taskTitle.ts` (hooks on the live feed and
//! the agent renames: they come with the thread), `local.ts` is how a wait for the checkout is said.

mod aside_title;
mod blockers;
mod checks;
mod generated;
pub mod local;
mod outcome;
mod ship_route;
mod shipping;
pub mod standing;
mod steps;
mod task_status;
pub mod waiting;

pub use aside_title::{TITLE, aside_title};
pub use blockers::{
    BlockerStands, Waiting, abandoned_blocker, blocker_words, open_blockers, stands_of,
};
pub use checks::{ChangeCheck, CheckState, check_of};
pub use generated::is_generated;
pub use outcome::{Story, split_story};
pub use ship_route::{KitRoute, ShipFar, ShipStop, far_of, kit_far, kit_route, kit_stop, route_of};
pub use shipping::{Shipping, commits_to_ship, ships_to_open};
pub use steps::{
    after_steps, is_automated_step, is_folded, step_index, step_names, step_now, stopped_words,
};
pub use task_status::{Standing, TaskStatus, task_status_of};
