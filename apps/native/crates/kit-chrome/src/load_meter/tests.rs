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

/// `LOAD_IDLE`, as the fixture has it, with `swap` where given.
fn idle(swap: Option<serde_json::Value>) -> althar_kit::primitives::LoadGlance {
    let mut load = serde_json::json!({
        "cpu": 0.07, "work": 0.02, "memory": 0.42, "workMemory": 0.03,
        "memoryUsed": "13.4 GB", "memoryTotal": "32 GB", "history": [],
    });
    if let Some(swap) = swap {
        load["swap"] = swap;
    }
    serde_json::from_value(load).unwrap()
}

/// `says swap under memory only where the computer has any, none in use said as nothing, never as 0%`.
#[test]
fn swap_is_said_under_memory_only_where_there_is_any() {
    use crate::harness;
    use gpui_kit::IntoElement as _;

    let mut app = harness::app();
    let cx = harness::open(&mut app, |_, _| {
        super::LoadPeek::new("peek", idle(None)).into_any_element()
    });
    assert!(!harness::texts(cx).iter().any(|text| text == "Swap"));

    let mut app = harness::app();
    let cx = harness::open(&mut app, |_, _| {
        let swap = serde_json::json!({ "share": 0., "used": "0 MB", "total": "8 GB" });
        super::LoadPeek::new("peek", idle(Some(swap))).into_any_element()
    });
    let texts = harness::texts(cx);
    assert!(texts.iter().any(|text| text == "Swap"));
    assert!(texts.iter().any(|text| text == "0 MB of 8 GB"));
    assert!(!texts.iter().any(|text| text == "0%"));
}

/// `keeps swap out of the bar`.
#[test]
fn swap_is_kept_out_of_the_bar() {
    use crate::harness;
    use gpui_kit::{IntoElement as _, Role};

    let mut app = harness::app();
    let cx = harness::open(&mut app, |_, _| {
        let swap = serde_json::json!({ "share": 0.5, "used": "4 GB", "total": "8 GB" });
        super::LoadMeter::new("meter", idle(Some(swap))).into_any_element()
    });
    harness::node(cx, Role::Button, "CPU 7%, MEM 42%");
    assert_eq!(harness::texts(cx), ["CPU", "MEM"]);
}

/// `useLoad.ts`' `meter`: on another workspace, the meter reads that computer, and says so.
#[test]
fn another_computers_peek_is_called_by_its_name() {
    use super::{LoadMeter, load::LoadGlance};
    use crate::harness::{app, open, texts};
    use gpui_kit::IntoElement as _;
    let glance: LoadGlance = serde_json::from_value(serde_json::json!({
        "cpu": 0.4, "memory": 0.5, "memoryUsed": "12 GB", "memoryTotal": "32 GB", "history": [],
    }))
    .expect("a glance");
    let mut app = app();
    let cx = open(&mut app, move |_, _| {
        LoadMeter::new("meter", glance.clone())
            .open(true)
            .machine("runner-1")
            .into_any_element()
    });
    let said = texts(cx);
    assert!(said.iter().any(|one| one == "runner-1"), "{said:?}");
    let this = althar_kit::foundations::device::device().This;
    assert!(!said.iter().any(|one| one == this), "{said:?}");
}
