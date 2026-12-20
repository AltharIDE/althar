//! `coordinator/TaskLaunch`: a task about to start, laid out in full, with what will happen and the one press that
//! starts it. Its frame ([`frame`]) is the automation card's too, as `AutomationCard.tsx` takes
//! `TaskLaunch.module.css`'s classes.

pub mod frame;

#[cfg(feature = "wip-task-launch")]
#[allow(clippy::module_inception)]
mod task_launch;
#[cfg(feature = "wip-task-launch")]
pub use task_launch::*;
