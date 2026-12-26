//! A small change's card (the renderer's `SmallChangeOf.tsx`): the route read from it, from its pull request as the task's
//! head has it now, and from what the person pressed.

mod board_fixtures;
mod support;

use althar_contract::{ErrorCode, ErrorCodeNotFound, PlanStep, SmallChangeItemContent};
use althar_window::data::merges::MergeStanding;
use althar_window::features::task::small_change::{
    Explain, Findings, Shown, SmallChanges, When, shown,
};
use board_fixtures::{change_json, decoded, over};
use serde_json::{Value, json};
use support::opened;

fn step(key: &str, what: &str, done: bool) -> Value {
    json!({ "key": key, "what": what, "done": done, "at": if done { json!("2026-10-01T10:00:00.000Z") } else { json!(null) } })
}

fn passed() -> Value {
    json!({ "outcome": "passed", "passed": 2, "failed": 0, "running": 0, "total": 2, "failing": [], "list": [] })
}

fn card(with: Value) -> SmallChangeItemContent {
    decoded(over(
        json!({
            "taskId": "t1", "threadId": "th1", "title": "Fix the menu", "slug": "fix-the-menu", "skips": [],
            "lead": { "agentId": "claude-code", "model": "sonnet" },
            "reviewer": { "agentId": "codex", "model": null },
            "afterMerge": { "holds": "major", "project": "major", "task": null },
            "change": change_json(json!({ "checks": passed(), "draft": false, "unpushed": 0 })),
            "steps": [
                step("started", "Started", true), step("changed", "Changed 1 line in RunMenu.tsx", true),
                step("checks", "Checks", true), step("merged", "Merged", false),
            ],
        }),
        with,
    ))
}

fn read(card: &SmallChangeItemContent) -> Shown {
    shown(card, &Default::default(), None, &[], |_| None)
}

#[test]
fn merges_once_its_checks_pass_with_its_review_after() {
    let shown = read(&card(json!({})));
    assert_eq!((shown.when, shown.merge), (When::After, "ready"));
    assert_eq!(shown.explain, Explain::After { all: false });
    assert_eq!(
        shown.changed.map(|(_, what)| what).as_deref(),
        Some("1 line in RunMenu.tsx"),
        "without the step's own verb"
    );
    let accept = shown.merges.expect("it can merge");
    assert!((accept.head.as_str(), accept.bypass_queue) == ("abc123", false));
    // Its checks failing, it waits.
    let failing = card(json!({ "change": change_json(json!({})) }));
    let shown = read(&failing);
    assert_eq!((shown.merge, shown.checks.state), ("waiting", "failed"));
    assert!(shown.merges.is_none());
}

#[test]
fn reads_its_pull_request_from_the_tasks_head_not_only_from_the_card() {
    let card = card(json!({}));
    let mut now = card.change.clone().expect("a change");
    now.head = Some("newer".into());
    let shown = shown(&card, &Default::default(), None, &[now], |_| None);
    assert_eq!(shown.merges.map(|one| one.head).as_deref(), Some("newer"));
}

#[test]
fn never_offers_merge_again_while_its_host_holds_it_but_past_its_queue_where_it_may() {
    let queued = card(json!({
        "change": change_json(json!({ "checks": passed(), "unpushed": 0, "canBypassQueue": true })),
    }));
    let at = |standing| shown(&queued, &Default::default(), None, &[], move |_| standing);
    let merging = at(Some(MergeStanding::Merging));
    assert_eq!(merging.merge, "merging");
    assert!(merging.merges.is_none() && merging.bypasses.is_none());
    let waiting = at(Some(MergeStanding::Queued));
    assert!(waiting.merges.is_none());
    assert!(waiting.bypasses.is_some_and(|one| one.bypass_queue));
    let merged = at(Some(MergeStanding::Merged));
    assert!(!merged.chooses, "its review has its timing");
}

#[test]
fn a_full_task_merges_once_its_review_comes_back_clear() {
    let full = |state: &str| {
        card(json!({
            "fullTask": { "slug": "r", "taskId": "t9", "threadId": "th9", "title": "Review it" },
            "reviewBefore": { "state": state, "findings": 2, "at": null },
        }))
    };
    let waits = read(&full("found"));
    assert_eq!(
        (waits.when, waits.review, waits.findings),
        (When::Before, "found", 2.0)
    );
    assert_eq!(waits.merge, "waiting");
    assert_eq!(waits.found, Some(Findings::Thread("th9".into())));
    assert_eq!(waits.explain, Explain::FullTask);
    assert!(!waits.chooses);
    assert_eq!(read(&full("clear")).merge, "ready");
}

#[test]
fn one_reviewed_before_ship_says_where_its_review_stands_in_the_runtimes_words() {
    let before = |step: Value| {
        let mut steps = card(json!({})).steps;
        steps.push(decoded(step));
        read(&card(json!({ "reviewAfterMerge": false, "steps": steps })))
    };
    let running = before(step("review", "Reviewing before Ship", false));
    assert_eq!((running.review, running.merge), ("running", "waiting"));
    assert_eq!(
        running.before_ship,
        Some(Some("Reviewing before Ship".into()))
    );
    let skipped = before(step("review", "Review skipped", false));
    assert_eq!(skipped.merge, "ready");
    let none = read(&card(
        json!({ "reviewAfterMerge": false, "reviewer": null }),
    ));
    assert_eq!((none.when, none.explain), (When::None, Explain::NoReviewer));
}

#[test]
fn its_review_moves_from_the_press_and_back_with_why_where_it_didnt() {
    let opened = opened();
    let changes = SmallChanges::new(opened.workspace.clone(), &opened.scope);
    let card = card(json!({}));
    let now = |changes: &SmallChanges| shown(&card, &changes.pressed("t1"), None, &[], |_| None);
    let gone = ErrorCode::NotFound(ErrorCodeNotFound::default());
    opened.calls.refuse("MakeItAFullTask", gone);
    changes.choose(&card, &now(&changes), When::Before);
    assert_eq!(now(&changes).when, When::Before);
    assert_eq!(now(&changes).merge, "waiting", "its review holds it");
    opened.runtime.run();
    assert_eq!(now(&changes).when, When::After);
    assert!(changes.error("t1").is_some());

    opened.calls.accept("SetReviewAfterMerge");
    changes.choose(&card, &now(&changes), When::None);
    assert!(changes.error("t1").is_none());
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("SetReviewAfterMerge")[0]["review"],
        "none"
    );
    assert_eq!(now(&changes).when, When::None, "until the card says so");
}

#[test]
fn a_team_saved_shows_until_the_task_reads_otherwise() {
    let opened = opened();
    let changes = SmallChanges::new(opened.workspace.clone(), &opened.scope);
    let card = card(json!({}));
    let step = |key: &str, agent: &str, skipped: bool| -> PlanStep {
        decoded(json!({ "key": key, "agentId": agent, "model": null, "skipped": skipped }))
    };
    let planned = step("implement", "claude-code", false);
    let saved = [
        step("implement", "opencode", false),
        step("review", "codex", true),
    ];
    changes.saved(&card, Some(&planned), &saved);
    let now =
        |planned: &PlanStep| shown(&card, &changes.pressed("t1"), Some(planned), &[], |_| None);
    let shown = now(&planned);
    assert_eq!(shown.lead.agent_id, "opencode");
    assert_eq!((shown.reviewer, shown.when), (None, When::None));
    // The composer puts another agent on it: that is what leads it now.
    assert_eq!(
        now(&step("implement", "codex", false)).lead.agent_id,
        "codex"
    );
}

#[test]
fn a_late_refusal_leaves_the_review_where_the_person_put_it_since() {
    let opened = opened();
    let changes = SmallChanges::new(opened.workspace.clone(), &opened.scope);
    let card = card(json!({}));
    let now = |changes: &SmallChanges| shown(&card, &changes.pressed("t1"), None, &[], |_| None);
    let gone = ErrorCode::NotFound(ErrorCodeNotFound::default());
    opened.calls.refuse("MakeItAFullTask", gone);
    opened.calls.hold("MakeItAFullTask");
    opened.calls.accept("SetReviewAfterMerge");
    changes.choose(&card, &now(&changes), When::Before);
    changes.choose(&card, &now(&changes), When::None);
    opened.runtime.run();
    assert!(opened.calls.let_go("MakeItAFullTask"));
    opened.runtime.run();
    assert_eq!(now(&changes).when, When::None);
}
