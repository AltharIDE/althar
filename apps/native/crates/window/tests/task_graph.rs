//! A task's Graph face (`graph.test.tsx`): its rounds of work from the runtime, each step with what it came to from its
//! report and the calls waiting on it; a lane for each agent, the lead's first; a marker for each round, saying who
//! started it and where it goes in the conversation.

use althar_contract::ThreadSnapshot;
use althar_window::features::task::graph::{NodeState, TaskGraph, line_of, task_graph_of};
use althar_window::features::task::opening::REQUEST;
use althar_window::shared::models::catalog::ModelInfo;
use althar_window::shared::models::model_names::ModelNames;
use serde_json::{Value, json};

fn at(minute: i64) -> String {
    let start: jiff::Timestamp = "2026-10-20T10:00:00.000Z".parse().unwrap();
    let then = start + jiff::SignedDuration::from_mins(minute);
    then.strftime("%Y-%m-%dT%H:%M:%S.000Z").to_string()
}

fn lay(mut base: Value, over: Value) -> Value {
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn step(key: &str, iteration: i64, state: &str, over: Value) -> Value {
    let (agent, model) = match key {
        "review" => (json!("codex"), json!("gpt-5.2")),
        "publish" => (json!(null), json!(null)),
        _ => (json!("claude-code"), json!("opus")),
    };
    let started = if state == "next" {
        json!(null)
    } else {
        json!(at(1))
    };
    let ended = if state == "done" {
        json!(at(25))
    } else {
        json!(null)
    };
    lay(
        json!({
            "id": format!("{key}{iteration}"), "key": key, "iteration": iteration, "state": state, "hold": null,
            "agentId": agent, "model": model, "startedAt": started, "endedAt": ended, "added": false,
        }),
        over,
    )
}

fn plain(key: &str, iteration: i64, state: &str) -> Value {
    step(key, iteration, state, json!({}))
}

fn round(steps: Vec<Value>, over: Value) -> Value {
    lay(
        json!({
            "id": "run1", "followUp": false, "createdAt": at(0), "endedAt": null, "said": null, "changedAt": null,
            "steps": steps,
        }),
        over,
    )
}

fn the_loop() -> Vec<Value> {
    vec![
        plain("implement", 0, "done"),
        plain("review", 0, "done"),
        plain("settle", 0, "done"),
        plain("review", 1, "running"),
        plain("publish", 0, "next"),
    ]
}

fn finding() -> Value {
    json!({ "severity": "major", "file": "src/checkout.ts", "line": 12, "claim": "The retry never backs off." })
}

fn change(over: Value) -> Value {
    lay(
        json!({
            "additions": 1, "changedFiles": 1, "checks": null, "deletions": 0, "draft": false, "head": "h1",
            "listening": true, "localHead": "h1", "noun": "pull request", "number": 142, "prefix": "#",
            "product": "github", "repository": "kestrel/api", "short": "PR", "slug": null, "state": "open",
            "title": "Add a retry", "unpushed": 0, "url": "https://github.com/kestrel/api/pull/142", "diverged": null,
        }),
        over,
    )
}

fn report(content: Value, minute: i64) -> Value {
    json!({
        "id": format!("report{minute}"), "kind": "step_result", "sequence": minute, "agentId": "claude-code",
        "createdAt": at(minute),
        "content": lay(
            json!({
                "step": "implement", "round": 0, "summary": "Done.", "built": null, "change": null, "verdict": null,
                "evidence": [], "findings": [],
            }),
            content,
        ),
    })
}

fn call(id: &str, kind: &str, stuck: Value) -> Value {
    json!({
        "id": id, "kind": kind, "title": "Asks", "reason": "", "command": null, "createdAt": at(30), "stuck": stuck,
    })
}

fn stuck(why: &str, step: &str, round: i64) -> Value {
    call(
        &format!("st-{why}"),
        "stuck",
        json!({ "step": step, "why": why, "detail": null, "agentId": "codex", "round": round, "open": 1 }),
    )
}

fn snapshot(rounds: Vec<Value>, task: Value, over: Value) -> ThreadSnapshot {
    let base = json!({
        "threadId": "th1", "cursor": 10, "project": { "id": "p1", "name": "kestrel" },
        "host": { "product": "github", "name": "GitHub", "webUrl": "https://github.com", "connected": true },
        "task": lay(
            json!({
                "id": "t1", "title": "Add a retry", "description": "", "request": null, "slug": "add-a-retry",
                "state": "active", "branch": "althar/add-a-retry", "worktree": "/w/kestrel", "baseRef": "main",
                "phase": "running", "waits": null, "queued": null, "steps": [],
                "lead": { "agentId": "claude-code", "model": "opus", "account": null },
                "step": null, "stepAt": null, "startedAt": null, "settledAt": null, "issue": null, "changes": [],
                "files": [], "commits": 0, "here": [], "merged": [], "actions": [], "planId": null, "runnables": [],
                "launches": [], "resolveConflicts": { "task": null, "project": false },
                "allowEverything": { "task": false, "project": false }, "graph": rounds,
            }),
            task,
        ),
        "session": null, "attention": [], "items": [], "earlier": false, "reports": [],
    });
    serde_json::from_value(lay(base, over)).unwrap_or_else(|failed| panic!("a snapshot: {failed}"))
}

fn drawn(snapshot: &ThreadSnapshot) -> Option<TaskGraph> {
    let names = ModelNames::new(None, None);
    let named =
        |agent: &str, model: Option<&str>| -> ModelInfo { names.model(Some(agent), model, None) };
    task_graph_of(snapshot, &[], &named, &at(59))
}

fn graph(rounds: Vec<Value>, over: Value) -> TaskGraph {
    drawn(&snapshot(rounds, json!({}), over)).expect("it has rounds of work")
}

fn lanes(graph: &TaskGraph) -> Vec<&str> {
    graph.lanes.iter().map(|lane| lane.id.as_str()).collect()
}

fn outcomes(graph: &TaskGraph) -> Vec<Option<&str>> {
    graph
        .steps
        .iter()
        .map(|one| one.outcome.as_deref())
        .collect()
}

#[test]
fn draws_its_leads_helpers_on_lanes_of_their_models_after_the_steps_agents_and_before_althars() {
    let helper = |id: &str, model: &str, state: &str| {
        json!({
            "id": id, "name": format!("Helper {id}"), "agentId": "claude-code", "model": model, "state": state,
            "startedAt": at(5), "endedAt": if state == "working" { json!(null) } else { json!(at(15)) },
        })
    };
    let helpers = [
        helper("h1", "haiku", "done"),
        helper("h2", "haiku", "working"),
        helper("h3", "sonnet", "failed"),
    ];
    let graph = graph(
        vec![round(the_loop(), json!({ "helpers": helpers }))],
        json!({}),
    );
    assert_eq!(
        lanes(&graph),
        [
            "claude-code|opus",
            "codex|gpt-5.2",
            "helper|claude-code|haiku",
            "helper|claude-code|sonnet",
            "althar"
        ]
    );
    let helpers: Vec<_> = graph
        .steps
        .iter()
        .filter(|one| one.id.starts_with("helper:"))
        .map(|one| (one.state, one.corner.as_deref(), one.outcome.as_deref()))
        .collect();
    assert_eq!(
        helpers,
        [
            (NodeState::Done, Some("10m"), None),
            (NodeState::Now, Some("54m"), None),
            (NodeState::Stopped, Some("10m"), Some("Couldn’t go on")),
        ]
    );
}

#[test]
fn is_nothing_where_the_runtime_keeps_no_rounds_of_work_for_the_task() {
    assert!(drawn(&snapshot(vec![], json!({}), json!({}))).is_none());
    assert!(drawn(&snapshot(vec![], json!({ "graph": null }), json!({}))).is_none());
}

#[test]
fn has_a_lane_for_each_agent_and_model_and_steps_to_come_in_their_agents_lane() {
    let steps = vec![
        plain("publish", 0, "done"),
        plain("review", 0, "done"),
        plain("implement", 0, "done"),
        step("review", 1, "next", json!({ "model": null })),
    ];
    let graph = graph(vec![round(steps, json!({}))], json!({}));
    assert_eq!(
        lanes(&graph),
        ["claude-code|opus", "codex|gpt-5.2", "althar"]
    );
    let leads: Vec<bool> = graph.lanes.iter().map(|lane| lane.lead).collect();
    assert_eq!(leads, [true, false, false]);
    assert!(graph.lanes[2].model.is_none(), "Althar’s own");
    assert_eq!(graph.steps[3].lane, "codex|gpt-5.2");
}

#[test]
fn names_each_step_says_where_it_stands_how_long_it_took_and_what_it_came_to() {
    let mut steps = the_loop();
    steps[4] = plain("publish", 0, "done");
    let reports = json!([
        report(
            json!({ "step": "review", "verdict": "changes_requested", "findings": [finding(), finding()] }),
            10
        ),
        report(json!({ "step": "settle" }), 20),
        report(
            json!({ "step": "publish", "change": change(json!({ "number": 229, "draft": true })) }),
            30
        ),
    ]);
    let graph = graph(vec![round(steps, json!({}))], json!({ "reports": reports }));
    let said: Vec<_> = graph
        .steps
        .iter()
        .map(|one| {
            (
                one.label.as_str(),
                one.state,
                one.corner.as_deref(),
                one.outcome.as_deref(),
                one.warn,
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            ("Implement", NodeState::Done, Some("24m"), None, false),
            (
                "Review 1",
                NodeState::Done,
                Some("24m"),
                Some("2 findings"),
                true
            ),
            (
                "Settle",
                NodeState::Done,
                Some("24m"),
                Some("2 settled"),
                false
            ),
            ("Review 2", NodeState::Now, Some("58m"), None, false),
            (
                "Pull request",
                NodeState::Done,
                Some("24m"),
                Some("Draft #229"),
                false
            ),
        ]
    );
}

#[test]
fn counts_what_a_settling_settled_from_the_review_of_its_own_round() {
    let reports = json!([
        report(
            json!({ "step": "review", "verdict": "changes_requested", "findings": [finding()] }),
            10
        ),
        report(json!({ "step": "settle" }), 20),
        report(json!({ "step": "review", "verdict": "pass" }), 50),
    ]);
    let rounds = vec![
        round(the_loop()[..3].to_vec(), json!({ "endedAt": at(30) })),
        round(
            vec![
                step("implement", 0, "done", json!({ "id": "f1" })),
                step("review", 0, "done", json!({ "id": "f2" })),
            ],
            json!({ "id": "run2", "followUp": true, "createdAt": at(40) }),
        ),
    ];
    let graph = graph(rounds, json!({ "reports": reports }));
    assert_eq!(
        outcomes(&graph),
        [
            None,
            Some("1 finding"),
            Some("1 settled"),
            None,
            Some("Passed")
        ]
    );
}

#[test]
fn says_a_review_passed_with_its_notes_and_a_pull_request_that_merged_since() {
    let reports = json!([
        report(
            json!({ "step": "review", "verdict": "pass", "findings": [finding()] }),
            10
        ),
        report(
            json!({ "step": "publish", "change": change(json!({})) }),
            30
        ),
    ]);
    let steps = vec![
        plain("implement", 0, "done"),
        plain("review", 0, "done"),
        plain("publish", 0, "done"),
    ];
    let snapshot = snapshot(
        vec![round(steps, json!({}))],
        json!({ "changes": [change(json!({ "state": "merged" }))] }),
        json!({ "reports": reports }),
    );
    let graph = drawn(&snapshot).unwrap();
    assert_eq!(
        outcomes(&graph),
        [None, Some("Passed · 1 note"), Some("#142 merged")]
    );
}

#[test]
fn puts_what_waits_on_the_person_on_its_step() {
    let of = |graph: &TaskGraph, id: &str| {
        let one = graph.steps.iter().find(|one| one.id == id).unwrap();
        (one.state, one.corner.clone(), one.outcome.clone())
    };
    let said = |corner: &str, outcome: &str| {
        (
            NodeState::Waiting,
            Some(corner.to_owned()),
            Some(outcome.to_owned()),
        )
    };
    let asking = graph(
        vec![round(the_loop(), json!({}))],
        json!({ "attention": [call("p1", "permission", json!(null))] }),
    );
    assert_eq!(
        of(&asking, "review1"),
        said("asks you", "A command to allow")
    );
    assert_eq!(asking.facts["review1"].calls[0].id, "p1");
    let mut steps = the_loop()[..3].to_vec();
    steps.push(plain("review", 1, "failed"));
    let stopped = graph(
        vec![round(steps, json!({}))],
        json!({ "attention": [stuck("no_report", "review", 0)] }),
    );
    assert_eq!(of(&stopped, "review1"), said("stuck", "Needs you"));
}

#[test]
fn puts_a_fourth_review_the_persons_say_would_add_before_what_is_still_to_come() {
    let mut steps = the_loop()[..3].to_vec();
    steps.extend([
        plain("review", 1, "done"),
        plain("settle", 1, "done"),
        plain("publish", 0, "next"),
    ]);
    let graph = graph(
        vec![round(steps, json!({}))],
        json!({ "attention": [stuck("round_limit", "review", 3)] }),
    );
    let labels: Vec<&str> = graph.steps.iter().map(|one| one.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Implement",
            "Review 1",
            "Settle",
            "Review 2",
            "Settle",
            "Review 4",
            "Pull request"
        ]
    );
    let proposed = &graph.steps[5];
    assert_eq!(proposed.state, NodeState::Proposed);
    assert_eq!(proposed.lane, "codex|gpt-5.2");
    assert_eq!(proposed.corner.as_deref(), Some("your say"));
    assert_eq!(proposed.outcome.as_deref(), Some("Needs you"));
}

#[test]
fn says_what_holds_a_step_and_what_a_change_to_the_steps_put_in() {
    let steps = vec![
        plain("implement", 0, "done"),
        step("review", 0, "held", json!({ "hold": "usage_limit" })),
        step("publish", 0, "next", json!({ "added": true })),
    ];
    let limited = graph(vec![round(steps, json!({ "changedAt": at(5) }))], json!({}));
    let stands = |graph: &TaskGraph| -> Vec<(NodeState, Option<String>)> {
        graph
            .steps
            .iter()
            .map(|one| (one.state, one.corner.clone()))
            .collect()
    };
    let corner = |state, said: &str| (state, Some(said.to_owned()));
    assert_eq!(
        stands(&limited),
        [
            corner(NodeState::Done, "24m"),
            corner(NodeState::Held, "at its limit"),
            corner(NodeState::Added, "added"),
        ]
    );
    assert_eq!(
        limited.rounds[0].changed.as_deref(),
        Some("Pull request added")
    );
    let steps = vec![
        step("review", 0, "held", json!({ "hold": "machine_busy" })),
        step("implement", 0, "cancelled", json!({ "endedAt": at(3) })),
    ];
    let busy = graph(vec![round(steps, json!({}))], json!({}));
    assert_eq!(
        stands(&busy),
        [
            corner(NodeState::Held, "waits for an agent"),
            corner(NodeState::Stopped, "2m")
        ]
    );
    // With no report, its popover says where it stands in a line.
    assert!(!line_of(&busy.facts["review0"], None).is_empty());
}

#[test]
fn marks_each_round_with_who_started_it_how_long_after_and_where_it_goes_in_the_conversation() {
    let said = |item: &str, relayed: bool| json!({ "itemId": item, "text": "Also log each retry", "relayed": relayed });
    let one = |id: &str| vec![step("implement", 0, "done", json!({ "id": id }))];
    let rounds = vec![
        round(one("f0"), json!({ "endedAt": at(10) })),
        round(
            one("f1"),
            json!({
                "id": "run2", "followUp": true, "createdAt": at(12), "endedAt": at(30), "said": said("item_said", false),
            }),
        ),
        round(
            one("f2"),
            json!({
                "id": "run3", "followUp": true, "createdAt": "2026-10-21T03:00:00.000Z", "said": said("item_relayed", true),
            }),
        ),
        round(
            one("f3"),
            json!({ "id": "run4", "followUp": true, "createdAt": at(13) }),
        ),
    ];
    let snapshot = snapshot(
        rounds,
        json!({ "request": "Add a retry" }),
        json!({ "reports": [report(json!({}), 200)] }),
    );
    let graph = drawn(&snapshot).unwrap();
    let marks: Vec<_> = graph
        .rounds
        .iter()
        .map(|one| (one.by, one.after.as_deref(), one.said.as_str()))
        .collect();
    assert_eq!(
        marks,
        [
            ("You asked", None, "Add a retry"),
            ("You followed up", None, "Also log each retry"),
            (
                "From the coordinator",
                Some("17h later"),
                "Also log each retry"
            ),
            ("Follow-up", None, ""),
        ]
    );
    let goes: Vec<(&str, &str)> = graph
        .said_at
        .iter()
        .map(|(round, item)| (round.as_str(), item.as_str()))
        .collect();
    // A follow-up the thread kept no words for goes where it first reported.
    assert_eq!(
        goes,
        [
            ("run1", REQUEST),
            ("run2", "item_said"),
            ("run3", "item_relayed"),
            ("run4", "report200")
        ]
    );
}
