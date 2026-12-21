//! A task that waits for other tasks says so the same way on its row in Up next and in its header: when it starts, by
//! what it waits for; and that it waits on the person once one of them was abandoned.
//!
//! Not ported: "says so in its header, as its row does" stands on `TaskView`'s `statusOf`.

use althar_contract::{BlockerStanding, TaskBlocker, TaskPhase};
use althar_window::shared::tasks::{
    Standing, TaskStatus, Waiting, blocker_words, open_blockers, task_status_of,
};
use serde_json::json;

fn blocker(title: &str, stands: &str) -> TaskBlocker {
    serde_json::from_value(json!({
        "taskId": format!("t_{title}"),
        "slug": title.to_lowercase(),
        "title": title,
        "threadId": format!("th_{title}"),
        "stands": stands,
    }))
    .unwrap()
}

fn waiting(phase: TaskPhase, waits_for: &[TaskBlocker]) -> Waiting<'_> {
    Waiting {
        phase: Some(phase),
        waits_for: Some(waits_for),
    }
}

fn standing(phase: TaskPhase, waits_for: &[TaskBlocker]) -> Standing<'_> {
    Standing {
        phase: Some(phase),
        waits_for: Some(waits_for),
        ..Standing::default()
    }
}

#[test]
fn starts_when_what_it_still_waits_for_merges_merged_ones_left_out() {
    let waits_for = [
        blocker("Host service", "merged"),
        blocker("Sealing", "working"),
        blocker("Pairing", "review"),
    ];
    let titles: Vec<&str> = open_blockers(waiting(TaskPhase::Planned, &waits_for))
        .iter()
        .map(|one| one.title.as_str())
        .collect();
    assert_eq!(titles, ["Sealing", "Pairing"]);
    assert_eq!(
        blocker_words(waiting(TaskPhase::Planned, &waits_for)).as_deref(),
        Some("Starts when Sealing and Pairing merge")
    );
    let one = [blocker("Pairing", "planned")];
    assert_eq!(
        blocker_words(waiting(TaskPhase::Planned, &one)).as_deref(),
        Some("Starts when Pairing merges")
    );
    assert_eq!(
        task_status_of(&standing(TaskPhase::Planned, &waits_for)),
        TaskStatus::Queued
    );
}

#[test]
fn held_it_waits_for_the_person_too() {
    let one = [blocker("Pairing", "working")];
    assert_eq!(
        blocker_words(waiting(TaskPhase::Held, &one)).as_deref(),
        Some("Held. Starts when Pairing merges, and you say")
    );
}

#[test]
fn waits_on_the_person_once_one_of_them_was_abandoned() {
    let waits_for = [
        blocker("Pairing", "working"),
        blocker("Sealing", "abandoned"),
    ];
    assert_eq!(
        blocker_words(waiting(TaskPhase::Planned, &waits_for)).as_deref(),
        Some("Sealing was abandoned")
    );
    assert_eq!(
        task_status_of(&standing(TaskPhase::Planned, &waits_for)),
        TaskStatus::Yours
    );
    assert_eq!(waits_for[1].stands, BlockerStanding::Abandoned);
}

#[test]
fn says_nothing_of_them_once_it_started_or_once_they_all_merged() {
    let working = [blocker("Pairing", "working")];
    assert_eq!(blocker_words(waiting(TaskPhase::Running, &working)), None);
    let merged = [blocker("Pairing", "merged")];
    assert_eq!(blocker_words(waiting(TaskPhase::Planned, &merged)), None);
    assert_eq!(
        task_status_of(&standing(TaskPhase::Planned, &merged)),
        TaskStatus::Running
    );
}
