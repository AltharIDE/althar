//! The bar's load meter (`features/tabs/useLoad.ts`, tests/renderer/features/tabs/tabs.test.tsx and
//! shared/computers/workerFetches.test.ts): what the runtime's reading draws, how its workers stand, what a row opens,
//! and that nothing is read while it is off. The peek itself is the kit's.

mod support;

use std::rc::Rc;

use althar_contract::{Load, MemoryPressure, WorkspaceWorker};
use althar_window::features::tabs::load::{LoadModel, glance_of, memory_of, opened_by};
use althar_window::model::moved;
use althar_window::navigation::Place;
use althar_window::shared::computers::chat_place::chat_place;
use althar_window::shared::computers::workers::{WorkerState, load_worker_of, worker_state_of};
use althar_window::shared::models::agents::brand_of;
use althar_window::shared::words::{device, name_of};
use jiff::Timestamp;
use serde_json::{Value, json};
use support::opened;

const GIB: f64 = 1024. * 1024. * 1024.;
const MIB: f64 = 1024. * 1024.;

fn raw() -> Value {
    json!({
        "cpu": 0.42, "memoryUsed": 12.5 * GIB, "memoryTotal": 32. * GIB, "pressure": "normal",
        "shares": [
            {
                "kind": "task", "projectId": "p1", "project": "kestrel", "taskId": "t1", "threadId": "th1",
                "title": "Add a retry", "agent": { "id": "claude-code", "name": "Claude Code" },
                "cpu": 0.3, "memory": 1.5 * GIB, "processes": 12,
            },
            {
                "kind": "coordinator", "projectId": "p1", "project": "kestrel", "taskId": null, "threadId": null,
                "title": null, "agent": { "id": "codex", "name": "Codex" }, "cpu": 0.02, "memory": 300. * MIB,
                "processes": 1,
            },
            {
                "kind": "run", "projectId": "p1", "project": "kestrel", "taskId": null, "threadId": null,
                "title": null, "agent": null, "cpu": 0.01, "memory": 220. * MIB, "processes": 3,
            },
        ],
        "althar": { "cpu": 0.015, "memory": 700. * MIB, "processes": 9 },
        "history": [{ "cpu": 0.2, "work": 0.1 }, { "cpu": 0.42, "work": 0.345 }],
    })
}

fn load(over: Value) -> Load {
    let mut load = raw();
    let fields = load.as_object_mut().unwrap();
    fields.extend(over.as_object().unwrap().clone());
    serde_json::from_value(load).unwrap()
}

fn ids(over: Value) -> Vec<String> {
    let rows = glance_of(&load(over)).rows.unwrap();
    rows.into_iter().map(|row| row.id).collect()
}

#[test]
fn says_memory_as_the_computer_does() {
    let said = [32. * GIB, 19.54 * GIB, 300. * MIB, 10., 0.].map(memory_of);
    assert_eq!(said, ["32 GB", "19.5 GB", "300 MB", "1 MB", "0 MB"]);
}

#[test]
fn draws_the_runtimes_reading_althar_itself_among_its_works_by_its_cpu() {
    let glance = glance_of(&load(json!({})));
    assert_eq!((glance.cpu, glance.memory), (0.42, 12.5 / 32.));
    assert_eq!(
        (glance.memory_used.as_str(), glance.memory_total.as_str()),
        ("12.5 GB", "32 GB")
    );
    assert_eq!(glance.pressure, Some(MemoryPressure::Normal));
    assert!((glance.work.unwrap() - 0.345).abs() < 1e-9);
    let held = (1.5 * 1024. + 520. + 700.) / (32. * 1024.);
    assert!((glance.work_memory.unwrap() - held).abs() < 1e-9);
    assert_eq!(glance.history, [(0.2, 0.1), (0.42, 0.345)]);
    let rows: Vec<_> = (glance.rows.unwrap().into_iter())
        .map(|row| {
            (
                row.id,
                row.title,
                row.project,
                row.agent,
                row.mark,
                row.memory,
                row.opens,
            )
        })
        .collect();
    let row = |id: &str, title: &str, agent: Option<(&str, &str)>, memory: &str| {
        let own = id == "althar";
        (
            id.to_owned(),
            title.to_owned(),
            (!own).then(|| "kestrel".to_owned()),
            agent.map(|(name, _)| name.to_owned()),
            agent.and_then(|(_, id)| brand_of(id)),
            memory.to_owned(),
            !own,
        )
    };
    let claude = Some(("Claude Code", "claude-code"));
    let expected = [
        row("task t1", "Add a retry", claude, "1.5 GB"),
        row(
            "coordinator p1",
            "Coordinator",
            Some(("Codex", "codex")),
            "300 MB",
        ),
        row("althar", "Althar", None, "700 MB"),
        row("run p1", "Default branch", None, "220 MB"),
    ];
    assert_eq!(rows, expected);
}

#[test]
fn leaves_out_what_cant_be_read_rather_than_say_none() {
    assert_eq!(
        ids(json!({ "althar": null })),
        ["task t1", "coordinator p1", "run p1"]
    );
    assert_eq!(ids(json!({ "shares": [] })), ["althar"]);
    // Where Althar's processes can't be read, its part is unknown, not none; and a computer that says no memory has none in use.
    let nothing = json!({ "shares": null, "althar": null, "pressure": null, "memoryTotal": 0 });
    let unknown = glance_of(&load(nothing));
    assert_eq!((unknown.work, unknown.work_memory), (None, None));
    assert_eq!(
        (unknown.rows, unknown.pressure, unknown.memory),
        (None, None, 0.)
    );
}

#[test]
fn says_swap_only_where_the_computer_has_some() {
    let swap = |over: Value| glance_of(&load(over)).swap;
    assert_eq!(swap(json!({})), None);
    assert_eq!(swap(json!({ "swap": { "used": 0, "total": 0 } })), None);
    let some = swap(json!({ "swap": { "used": 2. * GIB, "total": 8. * GIB } })).unwrap();
    assert_eq!(
        (some.share, some.used.as_str(), some.total.as_str()),
        (0.25, "2 GB", "8 GB")
    );
    let idle = swap(json!({ "swap": { "used": 0, "total": 512. * MIB } })).unwrap();
    assert_eq!(
        (idle.share, idle.used.as_str(), idle.total.as_str()),
        (0., "0 MB", "512 MB")
    );
}

#[test]
fn a_row_opens_its_work() {
    let load = load(json!({}));
    assert_eq!(opened_by(&load, "task t1"), Some(Place::thread("th1")));
    assert_eq!(
        opened_by(&load, "coordinator p1"),
        Some(Place::project("p1"))
    );
    assert_eq!(opened_by(&load, "run p1"), Some(Place::project("p1")));
    assert_eq!(opened_by(&load, "althar"), None);
}

fn worker(over: Value) -> WorkspaceWorker {
    let mut worker = json!({
        "workerId": "wrk_77777777777777777777777777777777", "name": "hermes-box", "anyProject": true, "connected": true,
        "busy": false, "providers": ["claude-code"], "projects": [{ "id": "proj_m", "name": "Kestrel" }], "task": null,
        "readiness": { "sandbox": { "starts": true }, "tools": [{ "name": "git", "version": "2.47.0" }], "models": [] },
    });
    let fields = worker.as_object_mut().unwrap();
    fields.extend(over.as_object().unwrap().clone());
    serde_json::from_value(worker).unwrap()
}

fn stands(over: Value) -> (WorkerState, Option<String>) {
    let now: Timestamp = "2026-10-15T12:00:00Z".parse().unwrap();
    let said = load_worker_of(&worker(over), str::to_uppercase, now);
    (said.state, said.why)
}

#[test]
fn a_worker_that_cant_fetch_a_repository_is_not_ready_with_which() {
    let cant = json!({ "access": [
        { "projectId": "proj_m", "repository": "meridian/web", "fetches": true },
        { "projectId": "proj_m", "repository": "meridian/api", "host": "GitHub", "fetches": false, "problem": "fatal" },
    ] });
    assert_eq!(worker_state_of(&worker(cant.clone())), WorkerState::Unready);
    let why = Some("Can’t fetch meridian/api".to_owned());
    assert_eq!(stands(cant), (WorkerState::Unready, why));
    // As it was where it fetches each, or hasn't said, as an older worker doesn't.
    let fetches = json!({ "access": [
        { "projectId": "proj_m", "repository": "meridian/api", "fetches": true },
    ] });
    assert_eq!(stands(fetches), (WorkerState::Free, None));
    assert_eq!(stands(json!({})), (WorkerState::Free, None));
}

#[test]
fn a_worker_stands_as_its_check_its_tasks_and_its_update_say() {
    let checked = |agents: Value| json!({ "readiness": { "sandbox": { "starts": true }, "tools": [], "models": [], "agents": agents } });
    let failed = json!([{ "providerId": "claude-code", "starts": false }]);
    let why = Some("CLAUDE-CODE couldn’t start".to_owned());
    assert_eq!(stands(checked(failed)), (WorkerState::Unready, why));
    let one_starts = json!([
        { "providerId": "claude-code", "starts": false }, { "providerId": "codex", "starts": true },
    ]);
    assert_eq!(stands(checked(one_starts)).0, WorkerState::Free);
    let stopped = json!({ "readiness": {
        "sandbox": { "starts": false, "problem": "NoSocat" }, "tools": [], "models": [],
    } });
    let why = Some("Its agents’ sandbox can’t start".to_owned());
    assert_eq!(stands(stopped), (WorkerState::Unready, why));
    let capacity = |free: i64| {
        json!({
            "platform": "linux", "architecture": "arm64", "cpuCores": 8, "freeMemoryMib": free, "freeDiskMib": 9_000,
            "cpuPercent": 50, "totalMemoryMib": 1_000,
        })
    };
    assert_eq!(
        stands(json!({ "capacity": capacity(0) })).0,
        WorkerState::Full
    );
    assert_eq!(stands(json!({ "busy": true })).0, WorkerState::Working);
    assert_eq!(
        stands(json!({ "busy": true, "activity": "idle" })).0,
        WorkerState::Free
    );
    assert_eq!(
        stands(json!({ "activity": "updating" })).0,
        WorkerState::Updating
    );

    let now: Timestamp = "2026-10-15T12:00:00Z".parse().unwrap();
    let said = |over: Value| load_worker_of(&worker(over), str::to_owned, now);
    let free = said(json!({ "capacity": capacity(250) }));
    assert_eq!((free.cpu, free.memory), (Some(0.5), Some(0.75)));
    let gone = said(json!({
        "connected": false,
        "seen": { "connectedAt": "2026-10-15T08:00:00Z", "leftAt": "2026-10-15T10:00:00Z" },
    }));
    assert_eq!(gone.state, WorkerState::Offline);
    assert!(gone.away.is_some());
    let waits = said(json!({ "update": { "state": "waiting", "for": [] } }));
    assert_eq!((waits.state, waits.update_next), (WorkerState::Free, true));
}

#[test]
fn reads_only_while_it_is_on_and_every_three_seconds_then() {
    let on = opened();
    on.calls.answer("GetLoad", |_| Ok(raw()));
    on.calls.answer("GetWorkers", |_| {
        Ok(json!({ "enabled": false, "workers": [] }))
    });
    let model = Rc::new(LoadModel::new(on.workspace.clone(), &on.scope));
    on.runtime.run();
    assert_eq!(on.calls.made_of("GetLoad").len(), 0);
    assert!(model.glance().is_none());
    model.set_shown(true);
    on.runtime.run();
    assert_eq!(on.calls.made_of("GetLoad").len(), 1);
    assert_eq!(model.glance().unwrap().cpu, 0.42);
    assert_eq!(model.opens("task t1"), Some(Place::thread("th1")));
    on.runtime.adjust(3_000);
    assert_eq!(on.calls.made_of("GetLoad").len(), 2);
    model.open.update(|open| *open = true);
    model.set_shown(false);
    assert!(model.glance().is_none() && !*model.open.get());
    on.runtime.adjust(9_000);
    assert_eq!(on.calls.made_of("GetLoad").len(), 2);
}

#[test]
fn closed_it_draws_again_only_as_what_it_shows_moves() {
    let on = opened();
    let reading = Rc::new(std::cell::Cell::new(0.42));
    let says = reading.clone();
    on.calls.answer("GetLoad", move |_| {
        let mut load = raw();
        load["cpu"] = json!(says.get());
        Ok(load)
    });
    on.calls.answer("GetWorkers", |_| {
        Ok(json!({ "enabled": false, "workers": [] }))
    });
    on.calls.answer("GetPlaces", |_| {
        Ok(json!({ "busy": 1, "configured": 4, "atOnce": 4, "why": null, "waiting": 0 }))
    });
    let model = Rc::new(LoadModel::new(on.workspace.clone(), &on.scope));
    model.set_shown(true);
    on.runtime.run();
    let (told, others) = (on.told.get(), moved());
    reading.set(0.43);
    on.runtime.adjust(3_000);
    assert_eq!(on.told.get(), told);
    reading.set(0.8);
    on.runtime.adjust(3_000);
    assert_eq!(on.told.get(), told + 1);
    assert_eq!(model.glance().unwrap().cpu, 0.8);
    // The bar's end draws it, and no other part of the window is drawn for it.
    assert_eq!(moved(), others);
    // Open, its peek says each reading as it is.
    model.open.update(|open| *open = true);
    let told = on.told.get();
    reading.set(0.81);
    on.runtime.adjust(3_000);
    assert_eq!(on.told.get(), told + 1);
}

#[test]
fn a_workspace_elsewhere_is_called_what_it_is_saved_as() {
    let far = support::opened_as("far", Default::default());
    let title = |workspace: &althar_client::Workspace| name_of(workspace).title;
    assert_eq!(title(&far.workspace), "This workspace");
    far.workspace.name(Some("runner-1".into()));
    assert_eq!(title(&far.workspace), "runner-1");
    // This computer's own is called so whatever it is told.
    let here = opened();
    here.workspace.name(Some("runner-1".into()));
    assert_eq!(title(&here.workspace), device().This);
    // The person's chats go by the same name.
    let machine = serde_json::from_value(json!({
        "chats": { "computer": "runner", "projectId": "p0" }, "cores": 8, "disk": null, "git": null,
        "memory": 32. * GIB, "system": "linux",
    }))
    .unwrap();
    let place = chat_place(&far.workspace, Some(&machine)).unwrap();
    assert_eq!(place.computer, "runner-1");
}
