#![cfg(feature = "wip-project")]
//! Where a held plan runs (ADR-103): what its card offers while it counts down or is held, and what keeps it from starting
//! where it is set to run.

use althar_contract::{PlanStep, ProjectWorker, WorkerPlanRequirements, WorksIn};
use althar_window::features::project::runs_on::{
    ANY, HOME, Placement, PlacementInput, placement_of, runs_on_text,
};
use serde_json::{Value, json};

fn spread(mut base: Value, over: Value) -> Value {
    for (key, value) in over.as_object().cloned().unwrap_or_default() {
        base[key] = value;
    }
    base
}

fn id(tail: &str) -> String {
    format!("wrk_{}", tail.repeat(32 / tail.len()))
}

fn step(over: Value) -> PlanStep {
    let base =
        json!({ "key": "implement", "agentId": "claude-code", "model": null, "skipped": false });
    serde_json::from_value(spread(base, over)).unwrap_or_else(|error| panic!("a step: {error}"))
}

fn capacity() -> Value {
    json!({ "platform": "linux", "architecture": "x64", "cpuCores": 8, "freeMemoryMib": 12_288, "freeDiskMib": 81_920 })
}

fn capacity_with(over: Value) -> Value {
    spread(capacity(), over)
}

/// What a worker's own check found where it can take a task: its sandbox starts, it has git, and Claude Code started there.
fn passed() -> Value {
    json!({
        "sandbox": { "starts": true },
        "tools": [{ "name": "git", "version": "2.43.0" }],
        "models": [],
        "agents": [{ "providerId": "claude-code", "starts": true }],
    })
}

fn worker(over: Value) -> ProjectWorker {
    let base = json!({
        "workerId": id("a"), "providers": ["claude-code"], "busy": false, "capacity": capacity(),
        "readiness": passed(),
    });
    serde_json::from_value(spread(base, over)).unwrap_or_else(|error| panic!("a worker: {error}"))
}

fn free() -> ProjectWorker {
    worker(json!({}))
}

fn requirements(
    repository_count: i64,
    workspace_only: bool,
    read_only: bool,
) -> WorkerPlanRequirements {
    WorkerPlanRequirements {
        repository_count,
        workspace_only,
        read_only,
        ..Default::default()
    }
}

fn agent_name(agent: &str) -> String {
    if agent == "claude-code" {
        "Claude Code".to_owned()
    } else {
        agent.to_owned()
    }
}

fn base() -> PlacementInput<'static> {
    PlacementInput {
        workers: Some(vec![free()]),
        confirmed: true,
        failed: false,
        selected: HOME.to_owned(),
        steps: vec![step(json!({}))],
        requirements: Some(requirements(1, false, false)),
        works_in: Some(WorksIn::Worktree),
        workspace: Some("This Mac".to_owned()),
        agent_name: &agent_name,
        model_name: None,
    }
}

fn hints(placement: &Placement) -> Vec<(String, Option<String>, bool)> {
    placement
        .places
        .iter()
        .map(|place| (place.label.clone(), place.hint.clone(), place.disabled))
        .collect()
}

fn row(label: &str, hint: Option<&str>, disabled: bool) -> (String, Option<String>, bool) {
    (label.to_owned(), hint.map(str::to_owned), disabled)
}

#[test]
fn offers_the_workspace_any_free_worker_and_each_worker_with_how_it_stands() {
    let text = runs_on_text();
    let workers = vec![
        free(),
        worker(json!({ "workerId": id("b"), "busy": true, "capacity": null })),
        worker(
            json!({ "workerId": id("c"), "capacity": capacity_with(json!({ "freeDiskMib": 0 })) }),
        ),
        worker(json!({
            "workerId": id("d"), "providers": ["codex"],
            "capacity": capacity_with(json!({ "freeMemoryMib": 512 })),
        })),
        worker(json!({ "workerId": id("e"), "capacity": null })),
    ];
    let placement = placement_of(PlacementInput {
        workers: Some(workers),
        requirements: Some(requirements(2, false, false)),
        ..base()
    });
    assert!(placement.shown);
    assert_eq!(placement.problem, None);
    assert_eq!(
        placement.note,
        "The setup and lead run on the worker, the review on This Mac."
    );
    assert_eq!(
        hints(&placement),
        vec![
            row("This Mac", None, false),
            row("Any free worker", Some(text.none_free), true),
            row("Linux worker aaaaaa", Some("One repository"), true),
            row("Linux worker bbbbbb", Some("One repository"), true),
            row("Linux worker cccccc", Some("Full"), true),
            row("Linux worker dddddd", Some("No Claude Code"), true),
            row("Linux worker eeeeee", Some("One repository"), true),
        ]
    );
    assert_eq!(
        hints(&placement_of(base()))[2],
        row("Linux worker aaaaaa", Some("12 GB free"), false)
    );
    // At work on another task, it can still be picked by name: the task waits for it in Up next. Any free worker passes it
    // over.
    let at_work = placement_of(PlacementInput {
        workers: Some(vec![worker(json!({ "busy": true }))]),
        selected: free().worker_id,
        ..base()
    });
    assert_eq!(
        hints(&at_work)[1..],
        vec![
            row("Any free worker", Some(text.none_free), true),
            row(
                "Linux worker aaaaaa",
                Some("At work · this waits for it"),
                false
            ),
        ]
    );
    assert_eq!(at_work.problem, None);
    let small = worker(json!({ "capacity": capacity_with(json!({ "freeMemoryMib": 512 })) }));
    assert_eq!(
        hints(&placement_of(PlacementInput {
            workers: Some(vec![small]),
            ..base()
        }))[2]
            .1
            .as_deref(),
        Some("512 MB free")
    );
    // A worker that hasn't said how much it has: free, and no Any free worker, which picks by what each has.
    assert_eq!(
        hints(&placement_of(PlacementInput {
            workers: Some(vec![worker(json!({ "capacity": null }))]),
            ..base()
        })),
        vec![
            row("This Mac", None, false),
            row("Linux worker aaaaaa", Some("Free"), false)
        ]
    );
}

#[test]
fn shows_a_side_by_side_worker_by_its_load_free_with_room_waited_for_once_full_and_free_again_as_one_ends()
 {
    let text = runs_on_text();
    // As the workspace lists it after Busy reads its load: busy only at its number.
    let at = |running: i64| {
        worker(json!({
            "sideBySide": true, "busy": running >= 2, "load": { "running": running, "atOnce": 2 },
        }))
    };
    let as_worker = |running: i64| {
        hints(&placement_of(PlacementInput {
            workers: Some(vec![at(running)]),
            selected: if running >= 2 {
                free().worker_id
            } else {
                HOME.to_owned()
            },
            ..base()
        }))[1..]
            .to_vec()
    };
    assert_eq!(
        as_worker(1),
        vec![
            row("Any free worker", None, false),
            row(
                "Linux worker aaaaaa",
                Some("1 of 2 at work · 12 GB free"),
                false
            ),
        ]
    );
    assert_eq!(
        as_worker(2),
        vec![
            row("Any free worker", Some(text.none_free), true),
            row(
                "Linux worker aaaaaa",
                Some("2 of 2 at work · this waits for it"),
                false
            ),
        ]
    );
    assert_eq!(
        as_worker(1),
        vec![
            row("Any free worker", None, false),
            row(
                "Linux worker aaaaaa",
                Some("1 of 2 at work · 12 GB free"),
                false
            ),
        ]
    );
    // Nothing at work there: what it has free, as any free worker says.
    assert_eq!(
        as_worker(0)[1],
        row("Linux worker aaaaaa", Some("12 GB free"), false)
    );
}

#[test]
fn says_once_at_the_menus_foot_why_no_worker_can_take_a_plan_and_has_nothing_to_offer_where_none_ever_can()
 {
    let local = placement_of(PlacementInput {
        works_in: Some(WorksIn::Checkout),
        ..base()
    });
    assert!(local.shown);
    assert_eq!(local.note, "Choose Worktree to run it on a worker.");
    assert_eq!(
        hints(&local)[1..],
        vec![
            row("Any free worker", None, true),
            row("Linux worker aaaaaa", None, true)
        ]
    );
    assert_eq!(
        placement_of(PlacementInput {
            requirements: Some(requirements(0, false, false)),
            ..base()
        })
        .note,
        "A worker needs a repository to work in."
    );
    assert_eq!(
        placement_of(PlacementInput {
            steps: vec![step(json!({ "skipped": true }))],
            ..base()
        })
        .note,
        "Choose a lead to run it on a worker."
    );
    for never in [
        None,
        Some(requirements(1, true, false)),
        Some(requirements(1, false, true)),
    ] {
        assert!(
            !placement_of(PlacementInput {
                requirements: never,
                ..base()
            })
            .shown
        );
    }
    assert!(
        !placement_of(PlacementInput {
            workers: Some(vec![]),
            ..base()
        })
        .shown
    );
}

#[test]
fn says_what_keeps_it_from_starting_where_it_is_set_to_run_by_the_workers_name() {
    let text = runs_on_text();
    let id_a = free().worker_id;
    assert_eq!(
        placement_of(PlacementInput {
            selected: id_a.clone(),
            ..base()
        })
        .problem,
        None
    );
    assert_eq!(
        placement_of(PlacementInput {
            selected: ANY.to_owned(),
            ..base()
        })
        .problem,
        None
    );
    assert_eq!(
        placement_of(PlacementInput {
            selected: ANY.to_owned(),
            workers: Some(vec![worker(json!({ "busy": true }))]),
            ..base()
        })
        .problem
        .as_deref(),
        Some("No worker is free for this task now.")
    );
    // Picked by name, a worker at work on another task is no problem: the task waits for it in Up next.
    assert_eq!(
        placement_of(PlacementInput {
            selected: id_a.clone(),
            workers: Some(vec![worker(json!({ "busy": true }))]),
            ..base()
        })
        .problem,
        None
    );
    assert_eq!(
        placement_of(PlacementInput {
            selected: id_a.clone(),
            works_in: Some(WorksIn::Checkout),
            ..base()
        })
        .problem
        .as_deref(),
        Some("Choose Worktree to run it on a worker.")
    );
    assert_eq!(
        placement_of(PlacementInput {
            selected: id_a.clone(),
            requirements: Some(requirements(1, false, true)),
            ..base()
        })
        .problem
        .as_deref(),
        Some("Reviews of pull requests run on This Mac.")
    );
    // One chosen that has gone since: still there by its name, greyed, and named in the problem; the plan shows it even
    // with none left.
    let gone = placement_of(PlacementInput {
        selected: id("f"),
        workers: Some(vec![]),
        ..base()
    });
    assert!(gone.shown);
    assert_eq!(
        gone.problem.as_deref(),
        Some("Linux worker ffffff isn’t connected to this project now.")
    );
    assert_eq!(
        hints(&gone).last(),
        Some(&row("Linux worker ffffff", Some(text.gone), true))
    );
}

fn checked(change: Value) -> ProjectWorker {
    worker(spread(
        json!({ "signedIn": ["claude-code"], "readiness": passed() }),
        change,
    ))
}

#[test]
fn greys_out_a_worker_that_isnt_ready_with_why_and_says_why_it_cant_start_there() {
    let workers = vec![
        checked(json!({
            "readiness": spread(passed(), json!({
                "sandbox": { "starts": false, "problem": "NoUserNamespaces", "fix": "sudo sh -c x" },
            })),
        })),
        checked(json!({ "workerId": id("b"), "signedIn": [] })),
        checked(
            json!({ "workerId": id("c"), "capacity": capacity_with(json!({ "freeDiskMib": 1_200 })) }),
        ),
        checked(
            json!({ "workerId": id("d"), "readiness": spread(passed(), json!({ "tools": [] })) }),
        ),
    ];
    assert_eq!(
        hints(&placement_of(PlacementInput {
            workers: Some(workers.clone()),
            ..base()
        }))[2..],
        vec![
            row("Linux worker aaaaaa", Some("Sandbox can’t start"), true),
            row("Linux worker bbbbbb", Some("Claude Code signed out"), true),
            row("Linux worker cccccc", Some("Only 1.2 GB free"), true),
            row("Linux worker dddddd", Some("No git"), true),
        ]
    );
    assert_eq!(
        placement_of(PlacementInput {
            workers: Some(workers),
            selected: id("a"),
            ..base()
        })
        .problem
        .as_deref(),
        Some(
            "Linux worker aaaaaa can’t start its agents’ sandbox until its administrator allows it once: Settings › Computers has the command."
        )
    );
}

#[test]
fn greys_out_a_worker_whose_git_cant_fetch_the_projects_repository_and_says_how_to_sign_it_in_there()
 {
    let problem =
        "fatal: could not read Username for ‘https://github.com’: terminal prompts disabled";
    let workers = vec![
        checked(json!({
            "access": [
                { "projectId": "proj_1", "repository": "meridian/web", "fetches": true },
                {
                    "projectId": "proj_1", "repository": "meridian/api", "host": "GitHub", "fetches": false,
                    "problem": problem, "signIn": ["gh auth login", "gh auth setup-git"],
                },
            ],
        })),
        checked(json!({
            "workerId": id("b"),
            "access": [{ "projectId": "proj_1", "repository": "meridian/api", "fetches": true }],
        })),
    ];
    assert_eq!(
        hints(&placement_of(PlacementInput {
            workers: Some(workers.clone()),
            ..base()
        }))[2..],
        vec![
            row(
                "Linux worker aaaaaa",
                Some("Can’t fetch meridian/api"),
                true
            ),
            row("Linux worker bbbbbb", Some("12 GB free"), false),
        ]
    );
    assert_eq!(
        placement_of(PlacementInput { workers: Some(workers.clone()), selected: id("a"), ..base() })
            .problem
            .as_deref(),
        Some(
            format!(
                "Linux worker aaaaaa can’t fetch meridian/api from GitHub: {problem}. Sign its git in there: run gh auth login, then gh auth setup-git."
            )
            .as_str()
        )
    );
    // Any free worker takes the one that fetches.
    assert_eq!(
        placement_of(PlacementInput {
            workers: Some(workers),
            selected: "auto".to_owned(),
            ..base()
        })
        .problem,
        None
    );
}

#[test]
fn says_a_worker_that_hasnt_checked_itself_yet_and_an_agent_that_wont_start_or_wasnt_tried_there() {
    let workers = vec![
        checked(json!({ "readiness": null })),
        checked(json!({
            "workerId": id("b"),
            "readiness": spread(passed(), json!({
                "agents": [{ "providerId": "claude-code", "starts": false, "problem": "Not signed in." }],
            })),
        })),
        checked(
            json!({ "workerId": id("c"), "readiness": spread(passed(), json!({ "agents": [] })) }),
        ),
    ];
    assert_eq!(
        hints(&placement_of(PlacementInput {
            workers: Some(workers),
            ..base()
        }))[2..],
        vec![
            row("Linux worker aaaaaa", Some("Not checked yet"), true),
            row(
                "Linux worker bbbbbb",
                Some("Claude Code couldn’t start"),
                true
            ),
            row("Linux worker cccccc", Some("Claude Code isn’t ready"), true),
        ]
    );
}

#[test]
fn says_nothing_of_what_a_ready_worker_leaves_to_its_lead_or_installs_itself() {
    let installs =
        json!({ "name": "bun", "version": "1.3.5", "why": "bun.lock", "installs": true });
    let lead = json!({ "name": "cargo", "why": "Cargo.toml", "installs": false });
    let with = |needs: Value| {
        hints(&placement_of(PlacementInput {
            workers: Some(vec![checked(json!({ "needs": needs }))]),
            ..base()
        }))[2]
            .clone()
    };
    assert_eq!(
        with(json!([installs, lead])),
        row("Linux worker aaaaaa", Some("12 GB free"), false)
    );
    assert_eq!(with(json!([installs])).1.as_deref(), Some("12 GB free"));
    assert_eq!(with(json!([lead])).1.as_deref(), Some("12 GB free"));
}

#[test]
fn takes_a_worker_whose_agent_doesnt_offer_the_leads_model_and_says_to_pick_one_it_has() {
    let offering = checked(json!({
        "readiness": spread(passed(), json!({
            "models": [{ "providerId": "claude-code", "models": [{ "id": "sonnet", "name": "Claude Sonnet 5.5" }] }],
        })),
    }));
    let model_name = |_agent: &str, model: &str| {
        if model == "opus" {
            "Claude Opus 5.5".to_owned()
        } else {
            model.to_owned()
        }
    };
    let placement = placement_of(PlacementInput {
        workers: Some(vec![offering.clone()]),
        selected: offering.worker_id.clone(),
        steps: vec![step(json!({ "model": "opus" }))],
        model_name: Some(&model_name),
        ..base()
    });
    assert!(!hints(&placement)[2].2);
    assert_eq!(
        placement.problem.as_deref(),
        Some("Linux worker aaaaaa doesn’t offer Claude Opus 5.5. Pick a model it has.")
    );
    assert_eq!(
        placement_of(PlacementInput {
            workers: Some(vec![offering.clone()]),
            selected: offering.worker_id,
            steps: vec![step(json!({ "model": "sonnet" }))],
            ..base()
        })
        .problem,
        None
    );
}

#[test]
fn shows_with_the_card_while_never_read_saying_so_and_nothing_to_pick() {
    let text = runs_on_text();
    let unread = placement_of(PlacementInput {
        workers: None,
        ..base()
    });
    assert!(unread.shown);
    assert_eq!(unread.note, text.reading);
    assert_eq!(hints(&unread), vec![row("This Mac", None, false)]);
    assert_eq!(
        placement_of(PlacementInput {
            workers: None,
            failed: true,
            ..base()
        })
        .note,
        text.unread
    );
    // A worker chosen before, not known yet: named, waiting, and no line against it, as the workspace checks it as it
    // starts.
    let chosen = placement_of(PlacementInput {
        workers: None,
        selected: free().worker_id,
        ..base()
    });
    assert_eq!(chosen.problem, None);
    assert_eq!(
        hints(&chosen).last(),
        Some(&row("Linux worker aaaaaa", Some(text.checking), true))
    );
    // One no worker can ever take has nothing to choose, read or not.
    assert!(
        !placement_of(PlacementInput {
            workers: None,
            requirements: Some(requirements(1, true, false)),
            ..base()
        })
        .shown
    );
}

#[test]
fn lists_the_workers_last_read_none_to_pick_until_confirmed_and_says_so_where_the_read_fails() {
    let text = runs_on_text();
    assert_eq!(
        hints(&placement_of(PlacementInput {
            confirmed: false,
            ..base()
        }))[1..],
        vec![
            row("Any free worker", Some(text.checking), true),
            row("Linux worker aaaaaa", Some(text.checking), true),
        ]
    );
    assert_eq!(
        hints(&placement_of(PlacementInput {
            confirmed: false,
            failed: true,
            ..base()
        }))[2],
        row("Linux worker aaaaaa", Some(text.unconfirmed), true)
    );
}

#[test]
fn greys_a_worker_the_workspace_lists_as_not_connected() {
    assert_eq!(
        hints(&placement_of(PlacementInput {
            workers: Some(vec![worker(json!({ "offline": true }))]),
            ..base()
        }))[2],
        row("Linux worker aaaaaa", Some("Not connected"), true)
    );
}
