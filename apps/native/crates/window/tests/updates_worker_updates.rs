//! Each worker's update, from what its workspace says and the newest worker release (`shared/computers/workerUpdates.ts`,
//! tests/renderer/features/updates/barUpdates.test.ts), and what is pressed of them, held until a read says so. The rows
//! the bar draws of them are beside the view (`features/updates/view.rs`).

mod support;

use althar_client::reads::keys;
use althar_contract::{ErrorCode, ErrorCodeNotFound, WorkerUpdateWaitWhy, WorkspaceWorker, calls};
use althar_window::features::updates::hidden::{Kind, hidden_at, hide};
use althar_window::shared::computers::worker_updates::{
    Intent, Said, Step, UpdateView, UpdatingWorker, Wait, WorkerUpdates, updating,
    updating_workers_of, worker_update_of,
};
use althar_window::state::Saved;
use althar_words::words;
use serde_json::{Value, json};
use support::{Opened, opened};

/// The fixture's worker, `null` taking a field out.
fn raw(more: Value) -> Value {
    let mut worker = json!({
        "workerId": "wrk_hermes", "name": "hermes-box", "connected": true, "busy": false, "providers": ["codex"],
        "projects": [], "task": null, "release": "0.2.2", "updatesOnRequest": true, "takesNamedRelease": true,
    });
    for (key, value) in more.as_object().unwrap() {
        if value.is_null() {
            worker.as_object_mut().unwrap().remove(key);
        } else {
            worker[key] = value.clone();
        }
    }
    worker
}

fn worker(more: Value) -> WorkspaceWorker {
    serde_json::from_value(raw(more)).unwrap()
}

fn task() -> Value {
    json!({ "taskId": "task_1", "threadId": "thr_1", "title": "Repair token refresh", "project": "Kestrel" })
}

fn of(more: Value, newest: Option<&str>) -> Option<UpdateView> {
    worker_update_of(&worker(more), newest, None, None)
}

fn offer(from: Option<&str>) -> Option<UpdateView> {
    Some(UpdateView::Offer {
        to: "0.3.0".into(),
        from: from.map(str::to_owned),
    })
}

fn after(to: &str, anyway: bool, busy: bool) -> Option<UpdateView> {
    Some(UpdateView::AfterTask {
        to: to.into(),
        waits_for: Vec::new(),
        anyway,
        busy,
    })
}

#[test]
fn is_offered_where_its_release_is_older_than_the_newest_and_only_where_its_workspace_can_ask_it() {
    let new = Some("0.3.0");
    assert_eq!(of(json!({}), new), offer(Some("0.2.2")));
    let by_itself = Some(UpdateView::ByItself { to: "0.3.0".into() });
    assert_eq!(of(json!({ "updatesOnRequest": null }), new), by_itself);
    assert_eq!(of(json!({ "release": "0.3.0" }), new), None);
    assert_eq!(of(json!({ "release": "0.10.0" }), Some("0.9.9")), None);
    // Not knowing either release, nothing is said.
    assert_eq!(of(json!({}), None), None);
    assert_eq!(of(json!({ "release": null }), new), None);
    // Where it doesn't say, its workspace does: one it serves a version behind is behind.
    let behind = json!({ "release": null, "behind": "worker" });
    assert_eq!(of(behind.clone(), new), offer(None));
    assert_eq!(of(behind, None), None);
    // One it turns away for its release, offline: its reach says to update it, and nothing says it again.
    let away = json!({ "connected": false, "release": null, "behind": "worker" });
    assert_eq!(of(away, Some("0.4.0")), None);
}

#[test]
fn waits_never_says_it_is_being_got_while_something_runs_there_and_says_what_it_waits_for() {
    let new = Some("0.3.4");
    let waiting = json!({ "update": { "state": "waiting", "for": [
        { "taskId": "tsk_1", "title": "Worker row load", "why": "commands" },
    ] } });
    assert_eq!(
        of(waiting, new),
        Some(UpdateView::AfterTask {
            to: "0.3.4".into(),
            waits_for: vec![Wait {
                title: "Worker row load".into(),
                why: WorkerUpdateWaitWhy::Commands,
            }],
            anyway: true,
            busy: false,
        })
    );
    // Waiting for none of its workspace's tasks: something of its own still runs on it.
    let waits = json!({ "state": "waiting" });
    assert_eq!(
        of(json!({ "update": waits }), new),
        after("0.3.4", true, true)
    );
    let at_work = json!({ "busy": true, "task": task(), "update": waits });
    assert_eq!(of(at_work, new), after("0.3.4", true, false));
    // An older updater waits for its runs whatever it's told, so Update anyway can't move it.
    let older = json!({ "update": waits, "takesNamedRelease": null });
    assert_eq!(of(older, new), after("0.3.4", false, true));
    assert_eq!(
        of(json!({ "connected": false, "update": waits }), new),
        Some(UpdateView::WhenOnline { to: "0.3.4".into() })
    );
}

#[test]
fn follows_what_its_workspace_says_of_an_update_asked_for() {
    let new = Some("0.3.0");
    let failed = |message: &str| {
        Some(UpdateView::Failed {
            to: "0.3.0".into(),
            message: message.into(),
        })
    };
    let asked = json!({ "state": "asked" });
    assert_eq!(
        of(json!({ "update": asked }), new),
        after("0.3.0", true, false)
    );
    assert_eq!(
        of(json!({ "connected": false, "update": asked }), new),
        Some(UpdateView::WhenOnline { to: "0.3.0".into() })
    );
    // Its updater restarts it: gone from its workspace meanwhile.
    for (connected, step) in [(true, Step::Starting), (false, Step::Restarting)] {
        assert_eq!(
            of(
                json!({ "connected": connected, "update": { "state": "started" } }),
                new
            ),
            Some(UpdateView::Running {
                to: "0.3.0".into(),
                step,
                note: None,
            })
        );
    }
    let done = json!({ "release": "0.3.0", "update": { "state": "done", "version": "0.3.0" } });
    assert_eq!(
        of(done, new),
        Some(UpdateView::Done {
            version: "0.3.0".into()
        })
    );
    let no_room = json!({ "update": { "state": "failed", "message": "No room" } });
    assert_eq!(of(no_room, new), failed("No room"));
    // Its updater found nothing newer while the window knows of one: said, as it can't be helped from here.
    let current = json!({ "state": "current" });
    let none_newer = words().app.connections.worker_updates.none_newer;
    assert_eq!(of(json!({ "update": current }), new), failed(none_newer));
    assert_eq!(
        of(json!({ "release": "0.3.0", "update": current }), new),
        None
    );
    // Refused by its workspace: why, until it's asked again.
    let refused = worker_update_of(&worker(json!({})), new, Some("It can’t be asked"), None);
    assert_eq!(refused, failed("It can’t be asked"));
}

#[test]
fn iswatched_closely_only_while_one_is_asked_for_or_under_way() {
    let of = |workers: Value| {
        serde_json::from_value(json!({ "enabled": true, "workers": workers })).unwrap()
    };
    assert!(!updating(Some(&of(json!([raw(json!({}))])))));
    let started = raw(json!({ "update": { "state": "started" } }));
    assert!(updating(Some(&of(json!([started])))));
    assert!(!updating(None));
    let at_work = of(json!([raw(json!({ "busy": true, "task": task() }))]));
    assert_eq!(
        updating_workers_of(Some(&at_work), Some("0.3.0"), &Said::default()),
        [UpdatingWorker {
            id: "wrk_hermes".into(),
            name: "hermes-box".into(),
            tasks: vec!["Repair token refresh".into()],
            update: offer(Some("0.2.2")),
        }]
    );
}

fn workers(worker: Value) -> Value {
    json!({ "enabled": true, "release": "0.3.0", "workers": [worker] })
}

/// What the window shows of the one worker, over what was last read.
fn shown(on: &Opened, updates: &WorkerUpdates, read: &Value) -> Option<UpdateView> {
    let _ = on;
    let read = serde_json::from_value(read.clone()).unwrap();
    updating_workers_of(Some(&read), Some("0.3.0"), &updates.said())
        .remove(0)
        .update
}

#[test]
fn an_update_pressed_shows_asked_at_once_and_holds_until_a_read_after_it() {
    let on = opened();
    let updates = WorkerUpdates::of(&on.workspace);
    let before = workers(raw(json!({})));
    on.calls.hold("UpdateWorker");
    updates.update(&["wrk_hermes".to_owned()], false);
    // Shown before it is sent, over a read from before it.
    assert_eq!(shown(&on, &updates, &before), after("0.3.0", true, false));
    on.runtime.run();
    assert_eq!(
        on.calls.made_of("UpdateWorker")[0]["workerId"],
        json!("wrk_hermes")
    );
    assert!(on.calls.made_of("GetWorkers").is_empty());
    on.calls.accept("UpdateWorker");
    on.calls
        .answer_with::<calls::GetWorkers>(workers(raw(json!({ "update": { "state": "asked" } }))));
    assert!(on.calls.let_go("UpdateWorker"));
    on.runtime.run();
    // Read again after the workspace took it, and only then let go.
    assert_eq!(on.calls.made_of("GetWorkers").len(), 1);
    assert_eq!(updates.said(), Said::default());
}

#[test]
fn a_read_from_before_an_update_was_taken_that_answers_after_it_changes_nothing() {
    let on = opened();
    let updates = WorkerUpdates::of(&on.workspace);
    // A read under way, from before the press.
    on.calls
        .answer_with::<calls::GetWorkers>(workers(raw(json!({}))));
    on.calls.hold("GetWorkers");
    let read = keys::workers();
    let watch = on.workspace.reads().watch(&read, true, || {});
    on.runtime.run();
    assert_eq!(on.calls.made_of("GetWorkers").len(), 1);
    on.calls.accept("UpdateWorker");
    updates.update(&["wrk_hermes".to_owned()], false);
    on.runtime.run();
    // The one after it answers first, then the older.
    let asked = workers(raw(json!({ "update": { "state": "asked" } })));
    on.calls.answer_with::<calls::GetWorkers>(asked.clone());
    assert!(on.calls.let_go_last("GetWorkers"));
    on.runtime.run();
    assert_eq!(updates.said(), Said::default());
    on.calls
        .answer_with::<calls::GetWorkers>(workers(raw(json!({}))));
    assert!(on.calls.let_go("GetWorkers"));
    on.runtime.run();
    let kept = watch.data().unwrap();
    assert_eq!(
        serde_json::to_value(&*kept).unwrap()["workers"],
        asked["workers"]
    );
}

#[test]
fn an_update_its_workspace_refuses_says_why_and_a_cancel_too_late_says_so_on_it() {
    let on = opened();
    let updates = WorkerUpdates::of(&on.workspace);
    let started = workers(raw(json!({ "update": { "state": "started" } })));
    on.calls.answer_with::<calls::GetWorkers>(started.clone());
    let refusal = || ErrorCode::NotFound(ErrorCodeNotFound::default());
    on.calls.refuse("UpdateWorker", refusal());
    on.calls.refuse("CancelWorkerUpdate", refusal());
    updates.update(&["wrk_hermes".to_owned()], false);
    on.runtime.run();
    let offered = workers(raw(json!({})));
    assert!(matches!(
        shown(&on, &updates, &offered),
        Some(UpdateView::Failed { message, .. }) if !message.is_empty()
    ));
    // Asked anyway, the refusal goes, and it is under way at once.
    updates.update(&["wrk_hermes".to_owned()], true);
    assert!(matches!(
        shown(&on, &updates, &offered),
        Some(UpdateView::Running { .. })
    ));
    on.calls.accept("UpdateWorker");
    on.runtime.run();
    updates.cancel("wrk_hermes");
    let asked = workers(raw(json!({ "update": { "state": "asked" } })));
    // Taken back at once.
    assert_eq!(shown(&on, &updates, &asked), offer(Some("0.2.2")));
    on.runtime.run();
    let refused = words().app.connections.worker_updates.cancel_refused;
    assert!(matches!(
        shown(&on, &updates, &started),
        Some(UpdateView::Running { note: Some(note), .. }) if note == refused
    ));
}

#[test]
fn an_update_put_aside_is_kept_until_a_newer_release_and_reads_the_workspace_s_by_its_old_name() {
    let saved = Saved::in_memory();
    saved.set("althar.updates.hidden", r#"{"home":"0.2.0"}"#);
    assert_eq!(hidden_at(&saved, Kind::Workspace).as_deref(), Some("0.2.0"));
    assert_eq!(hidden_at(&saved, Kind::App), None);
    hide(&saved, Kind::App, "0.10.1");
    hide(&saved, Kind::Workspace, "0.3.0");
    assert_eq!(hidden_at(&saved, Kind::App).as_deref(), Some("0.10.1"));
    assert_eq!(hidden_at(&saved, Kind::Workspace).as_deref(), Some("0.3.0"));
}

#[test]
fn what_became_of_an_earlier_press_says_nothing_of_the_one_after_it() {
    let on = opened();
    let updates = WorkerUpdates::of(&on.workspace);
    let behind = workers(raw(json!({})));
    on.calls.answer_with::<calls::GetWorkers>(behind.clone());
    let refusal = || ErrorCode::NotFound(ErrorCodeNotFound::default());
    on.calls.refuse("UpdateWorker", refusal());
    on.calls.hold("UpdateWorker");
    let id = "wrk_hermes".to_owned();
    updates.update(std::slice::from_ref(&id), false);
    on.runtime.run();
    updates.cancel(&id);
    assert!(on.calls.let_go("UpdateWorker"));
    on.runtime.run();
    assert!(updates.said().refused.is_empty(), "it was taken back");
    // The other way round: a Cancel refused late takes nothing from the update asked for again.
    on.calls.accept("UpdateWorker");
    on.calls.refuse("CancelWorkerUpdate", refusal());
    on.calls.hold("CancelWorkerUpdate");
    on.calls.hold("GetWorkers");
    updates.cancel(&id);
    on.runtime.run();
    updates.update(std::slice::from_ref(&id), false);
    assert!(on.calls.let_go("CancelWorkerUpdate"));
    on.runtime.run();
    let said = updates.said();
    assert!(said.cancel_refused.is_empty());
    assert_eq!(said.intents.get(&id), Some(&Intent::Update));
}
