//! `packages/ui/tests/chrome/LoadMeter/LoadMeter.test.tsx`, and the plays of LoadMeter's and LoadPeek's stories.

use super::{
    Lit,
    load::{LoadWorker, WorkerAgents, WorkerState},
    load_peek::standing_of,
    steps_of,
};

fn worker(state: WorkerState, agents: Option<(u32, u32)>, update_next: bool) -> LoadWorker {
    LoadWorker {
        id: "w".into(),
        name: "box".into(),
        state,
        agents: agents.map(|(running, at_once)| WorkerAgents { running, at_once }),
        cpu: None,
        memory: None,
        away: None,
        why: None,
        update_next: update_next.then_some(true),
    }
}

/// `says an update waits there, in place of Free and beside where else it stands`.
#[test]
fn an_update_waiting_is_said_in_place_of_free_and_beside_the_rest() {
    assert_eq!(
        standing_of(&worker(WorkerState::Free, Some((0, 3)), true)),
        "Update next"
    );
    assert_eq!(
        standing_of(&worker(WorkerState::Working, Some((2, 3)), true)),
        "2 of 3 · Update next"
    );
    assert_eq!(
        standing_of(&worker(WorkerState::Free, Some((0, 3)), false)),
        "Free"
    );
    // An older release says no number: at work all the same.
    assert_eq!(
        standing_of(&worker(WorkerState::Working, None, true)),
        "At work · Update next"
    );
    assert_eq!(
        standing_of(&worker(WorkerState::Full, Some((0, 3)), true)),
        "Full · Update next"
    );
    assert_eq!(
        standing_of(&worker(WorkerState::Unready, None, true)),
        "Not ready · Update next"
    );
    let mut away = worker(WorkerState::Offline, None, false);
    away.away = Some("12m ago".into());
    assert_eq!(standing_of(&away), "Offline 12m ago");
}

#[test]
fn althars_part_lights_first_then_the_rest() {
    assert_eq!(
        steps_of(3, 2),
        [
            Some(Lit::Ours),
            Some(Lit::Ours),
            Some(Lit::Rest),
            None,
            None
        ]
    );
    // Althar's part can't light more than the whole.
    assert_eq!(steps_of(1, 4), [Some(Lit::Ours), None, None, None, None]);
}
