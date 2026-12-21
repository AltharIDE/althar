//! Where a task stands is one reading (`task_status_of`): its card on the board and its header in its view say the same
//! of the same card, whatever holds it.
//!
//! Not ported: the cases that read the board's cards (`runningCardOf`, `readyCardOf`, `stoppedCardOf`) and the task
//! view's header (`statusOf`, `elapsedOf`, `tookOf`): they stand on the board and task features. The table of what each
//! card stands as is ported for the one reading both of them share.

use althar_contract::TaskPhase;
use althar_window::shared::tasks::{Standing, TaskStatus, task_status_of};

#[test]
fn is_the_same_on_its_card_and_in_its_header() {
    let cases: [(&str, Standing, TaskStatus); 9] = [
        (
            "under way, between agents, no session yet",
            Standing {
                phase: Some(TaskPhase::Running),
                ..Standing::default()
            },
            TaskStatus::Running,
        ),
        (
            "on a step",
            Standing {
                phase: Some(TaskPhase::Running),
                ..Standing::default()
            },
            TaskStatus::Running,
        ),
        (
            "waiting its turn for an agent",
            Standing {
                phase: Some(TaskPhase::Running),
                queued: true,
                ..Standing::default()
            },
            TaskStatus::Queued,
        ),
        (
            "held for a usage limit",
            Standing {
                phase: Some(TaskPhase::Running),
                waits: true,
                ..Standing::default()
            },
            TaskStatus::Paused,
        ),
        (
            "held for a usage limit while every agent is busy",
            Standing {
                phase: Some(TaskPhase::Running),
                waits: true,
                queued: true,
                ..Standing::default()
            },
            TaskStatus::Paused,
        ),
        (
            "its plan counting down",
            Standing {
                phase: Some(TaskPhase::Planned),
                ..Standing::default()
            },
            TaskStatus::Running,
        ),
        (
            "its plan held",
            Standing {
                phase: Some(TaskPhase::Held),
                ..Standing::default()
            },
            TaskStatus::Running,
        ),
        (
            "stopped",
            Standing {
                phase: Some(TaskPhase::Stopped),
                ..Standing::default()
            },
            TaskStatus::Stopped,
        ),
        (
            "ready",
            Standing {
                phase: Some(TaskPhase::Ready),
                ..Standing::default()
            },
            TaskStatus::Yours,
        ),
    ];
    for (what, task, status) in cases {
        assert_eq!(task_status_of(&task), status, "{what}");
    }
}

#[test]
fn is_the_persons_while_a_call_of_theirs_stands_whatever_else_holds_it() {
    assert_eq!(
        task_status_of(&Standing {
            phase: Some(TaskPhase::Waiting),
            queued: true,
            waits: true,
            ..Standing::default()
        }),
        TaskStatus::Yours
    );
    assert_eq!(
        task_status_of(&Standing {
            phase: Some(TaskPhase::Running),
            calls: 1,
            ..Standing::default()
        }),
        TaskStatus::Yours
    );
}

#[test]
fn is_under_way_while_its_pull_request_is_in_the_merge_queue_or_its_folder_comes_back_done_once_settled()
 {
    let base = Standing::default();
    assert_eq!(
        task_status_of(&Standing {
            phase: Some(TaskPhase::Ready),
            in_merge_queue: true,
            ..base.clone()
        }),
        TaskStatus::Running
    );
    assert_eq!(
        task_status_of(&Standing {
            phase: Some(TaskPhase::Settled),
            folder: Some("returning"),
            ..base.clone()
        }),
        TaskStatus::Running
    );
    assert_eq!(
        task_status_of(&Standing {
            phase: Some(TaskPhase::Settled),
            ..base.clone()
        }),
        TaskStatus::Done
    );
    assert_eq!(
        task_status_of(&Standing {
            phase: Some(TaskPhase::Kept),
            ..base
        }),
        TaskStatus::Paused
    );
}
