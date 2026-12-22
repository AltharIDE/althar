//! A task's goal as the person's press leaves it, shown before the workspace says so (the contract's `nextGoal`).

use althar_contract::{ThreadGoal, ThreadGoalSetBy, ThreadGoalStatus};

use crate::shared::composer::composer_commands::GOAL_ROUNDS;

/// What a press does to the goal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoalChange {
    Set(String),
    Edit(String),
    Pause,
    Resume,
    Clear,
}

/// The goal after `change`, or as it was where that changes nothing.
pub fn next_goal(
    current: Option<&ThreadGoal>,
    change: &GoalChange,
    by: Option<ThreadGoalSetBy>,
) -> Option<ThreadGoal> {
    let next = match change {
        GoalChange::Clear => None,
        GoalChange::Set(objective) => Some(ThreadGoal {
            revision: current.map_or(0, |goal| goal.revision) + 1,
            objective: objective.trim().to_owned(),
            status: ThreadGoalStatus::Active,
            rounds: 0,
            round_limit: GOAL_ROUNDS as i64,
            progress: None,
            detail: None,
            waiting: false,
            set_by: None,
            extra: Default::default(),
        }),
        GoalChange::Edit(objective) => {
            let current = current?;
            if current.objective == objective.trim() {
                return Some(current.clone());
            }
            Some(ThreadGoal {
                revision: current.revision + 1,
                objective: objective.trim().to_owned(),
                status: if current.status == ThreadGoalStatus::Active {
                    ThreadGoalStatus::Active
                } else {
                    ThreadGoalStatus::Paused
                },
                rounds: 0,
                progress: None,
                detail: None,
                waiting: false,
                ..current.clone()
            })
        }
        GoalChange::Pause => {
            let current = current?;
            if current.status != ThreadGoalStatus::Active {
                return Some(current.clone());
            }
            Some(ThreadGoal {
                revision: current.revision + 1,
                status: ThreadGoalStatus::Paused,
                detail: None,
                waiting: false,
                ..current.clone()
            })
        }
        GoalChange::Resume => {
            let current = current?;
            if matches!(
                current.status,
                ThreadGoalStatus::Active | ThreadGoalStatus::Complete
            ) {
                return Some(current.clone());
            }
            Some(ThreadGoal {
                revision: current.revision + 1,
                status: ThreadGoalStatus::Active,
                rounds: if current.rounds >= current.round_limit {
                    0
                } else {
                    current.rounds
                },
                detail: None,
                waiting: false,
                ..current.clone()
            })
        }
    };
    let mut next = next?;
    let says = matches!(change, GoalChange::Set(_) | GoalChange::Edit(_))
        || by == Some(ThreadGoalSetBy::AnotherConnection);
    if says && let Some(by) = by {
        next.set_by = Some(by);
    }
    Some(next)
}
