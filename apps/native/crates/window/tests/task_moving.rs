//! Where a task runs, among the workspace and its workers, as its menu offers it (the renderer's `TaskView.tsx`, `runsOn`
//! and `moveOrAsk`).

use althar_contract::{AgentModels, ProjectWorker, ThreadSnapshotTask};
use althar_window::features::project::runs_on::runs_on_text;
use althar_window::features::task::model::WORKSPACE;
use althar_window::features::task::moving::{Listed, Spots, first_there, offered, spots_of};
use althar_window::shared::models::Choice;
use serde_json::{Value, json};

fn task(over: Value) -> ThreadSnapshotTask {
    let mut task = json!({
        "id": "t1", "title": "Add a retry", "description": "", "request": null, "kind": "change",
        "slug": "add-a-retry", "state": "active", "branch": "althar/add-a-retry",
        "worktree": "/w/kestrel", "baseRef": "main", "phase": "running", "waits": null,
        "queued": null, "steps": [], "lead": null, "step": null, "stepAt": null,
        "startedAt": null, "settledAt": null, "issue": null, "changes": [], "files": [],
        "commits": 0, "here": [], "merged": [], "actions": [], "planId": null, "runnables": [],
        "launches": [], "resolveConflicts": { "task": null, "project": false },
        "allowEverything": { "task": false, "project": false },
    });
    for (key, value) in over.as_object().unwrap() {
        task[key] = value.clone();
    }
    serde_json::from_value(task).expect("a task")
}

fn worker(id: &str, over: Value) -> ProjectWorker {
    let mut worker = json!({
        "workerId": id, "providers": ["claude-code"], "busy": false,
        "capacity": { "platform": "linux", "architecture": "x64", "cpuCores": 8, "freeMemoryMib": 12_288, "freeDiskMib": 81_920 },
        "readiness": {
            "sandbox": { "starts": true },
            "tools": [{ "name": "git", "version": "2.43.0" }],
            "models": [{ "providerId": "claude-code", "models": [{ "id": "small", "name": "Small" }] }],
            "agents": [{ "providerId": "claude-code", "starts": true }],
        },
    });
    for (key, value) in over.as_object().unwrap() {
        worker[key] = value.clone();
    }
    serde_json::from_value(worker).expect("a worker")
}

fn lead(model: Option<&str>) -> Choice {
    Choice {
        agent_id: "claude-code".into(),
        model: model.map(str::to_owned),
        effort: None,
    }
}

fn spots(task: &ThreadSnapshotTask, workers: &[ProjectWorker], confirmed: bool) -> Option<Spots> {
    let listed = Listed {
        workers,
        confirmed,
        failed: false,
    };
    let agent = |id: &str| id.to_owned();
    spots_of(task, Some(&lead(None)), &listed, "This computer", &agent)
}

#[test]
fn offers_the_workspace_and_each_worker_to_a_task_under_way_in_its_worktree() {
    let workers = [
        worker("one", json!({})),
        worker("two", json!({ "busy": true })),
    ];
    let offered = spots(&task(json!({})), &workers, true).expect("places");
    assert_eq!(offered.value, WORKSPACE);
    let places: Vec<_> = offered
        .places
        .iter()
        .map(|place| (place.value.as_str(), place.disabled))
        .collect();
    // One at work on another task takes none now.
    assert_eq!(places, [(WORKSPACE, false), ("one", false), ("two", true)]);
    assert_eq!(offered.places[0].label, "This computer");
}

#[test]
fn where_it_runs_is_no_reason_it_cannot_be_there_and_where_it_goes_shows_at_once() {
    let workers = [worker("one", json!({ "busy": true }))];
    let there = spots(&task(json!({ "workerId": "one" })), &workers, true).expect("places");
    assert_eq!(there.value, "one");
    assert!(!there.places[1].disabled);
    let going = json!({ "workerId": "one", "placing": { "to": WORKSPACE, "why": "" } });
    assert_eq!(
        spots(&task(going), &workers, true).expect("places").value,
        WORKSPACE
    );
}

#[test]
fn a_list_not_confirmed_yet_offers_no_worker() {
    let workers = [worker("one", json!({}))];
    let offered = spots(&task(json!({})), &workers, false).expect("places");
    assert!(offered.places[1].disabled);
    assert_eq!(
        offered.places[1].hint.as_deref(),
        Some(runs_on_text().checking)
    );
}

#[test]
fn a_task_that_cannot_move_offers_none() {
    let workers = [worker("one", json!({}))];
    for over in [
        json!({ "phase": "settled" }),
        json!({ "worktree": null }),
        json!({ "local": true }),
        json!({ "planId": "plan_1" }),
    ] {
        assert_eq!(spots(&task(over.clone()), &workers, true), None, "{over}");
    }
    assert_eq!(spots(&task(json!({})), &[], true), None);
}

#[test]
fn asks_which_model_leads_where_its_own_is_not_offered() {
    let workers = [worker("one", json!({}))];
    let known: Vec<AgentModels> = serde_json::from_value(json!([{
        "agentId": "claude-code", "blocked": [], "defaults": [], "effort": null, "images": null,
        "model": "large", "probing": false,
        "models": [{ "id": "large", "name": "Large", "description": null, "effort": null, "efforts": [] }],
    }]))
    .expect("models");
    let on = |place, model| offered(place, &lead(model), Some(&known), &workers);
    assert!(on(WORKSPACE, Some("large")));
    assert!(!on(WORKSPACE, Some("small")));
    assert!(on("one", Some("small")));
    assert!(!on("one", Some("large")));
    // Its agent's own default runs anywhere.
    assert!(on("one", None));
    assert_eq!(
        first_there("one", "claude-code", &workers).model.as_deref(),
        Some("small")
    );
    assert_eq!(first_there(WORKSPACE, "claude-code", &workers).model, None);
}
