//! Who does a task, changed from its dialog (the renderer's `team.test.tsx`): what each task's team can change, what the
//! dialog shows of it, and what it saves.

mod board_fixtures;
mod models_fixtures;
mod support;

use althar_contract::{BoardTask, ErrorCode, ErrorCodeNotFound, PlanStepKey, TaskEnd};
use althar_window::features::team::{Busy, ChangeTeam, How, TeamShown, can_hold, team_change_of};
use althar_window::shared::models::Choice;
use althar_words::words;
use board_fixtures::{change_json, over, task, task_json};
use models_fixtures::agents;
use serde_json::{Value, json};
use support::{Opened, opened};

fn step(key: &str, agent: &str, skipped: bool) -> Value {
    json!({ "key": key, "agentId": agent, "model": null, "skipped": skipped })
}

/// The task with its plan laid over.
fn planned(with: Value, plan: Value) -> BoardTask {
    let mut made = over(task_json(json!({})), with);
    made["plan"] = over(made["plan"].clone(), plan);
    task(made)
}

fn at_work(with: Value) -> BoardTask {
    planned(
        over(json!({ "phase": "running", "reviewerChange": "now" }), with),
        json!({}),
    )
}

fn with_review(skipped: bool, with: Value) -> BoardTask {
    planned(
        over(json!({ "phase": "running", "reviewerChange": "now" }), with),
        json!({ "steps": [step("implement", "claude-code", false), step("review", "codex", skipped)] }),
    )
}

/// A dialog open on `task`, and what it shows of it.
struct Dialog {
    opened: Opened,
    team: ChangeTeam,
    task: BoardTask,
}

fn dialog(task: BoardTask) -> Dialog {
    let opened = opened();
    let team =
        ChangeTeam::open(&opened.workspace, &task, false, &opened.scope).expect("it has a plan");
    Dialog { opened, team, task }
}

impl Dialog {
    fn shown(&self) -> TeamShown {
        self.team.shown(Some(&self.task), &agents())
    }

    fn save(&self, start: bool) {
        self.team.save(start, Some(&self.task), &agents());
    }

    fn why(&self, key: PlanStepKey) -> Option<String> {
        self.shown()
            .steps
            .into_iter()
            .find(|one| one.step.key == key)
            .and_then(|one| one.why)
    }

    fn shows(&self, key: PlanStepKey) -> bool {
        self.shown().steps.iter().any(|one| one.step.key == key)
    }
}

fn gone() -> ErrorCode {
    ErrorCode::NotFound(ErrorCodeNotFound::default())
}

#[test]
fn starts_or_only_changes_while_it_hasnt_begun_and_changes_after_until_it_is_settled() {
    let of = |with: Value| team_change_of(&planned(with, json!({})));
    assert_eq!(of(json!({ "phase": "held" })), Some(How::Starts));
    assert_eq!(of(json!({ "phase": "planned" })), Some(How::Starts));
    let queued =
        json!({ "phase": "running", "planWaits": true, "queued": { "busy": 4, "atOnce": 4 } });
    assert_eq!(of(queued.clone()), Some(How::Waits));
    assert_eq!(
        of(over(queued, json!({ "planWaits": false }))),
        Some(How::Begun)
    );
    for phase in ["running", "waiting", "ready", "kept", "stopped"] {
        assert_eq!(of(json!({ "phase": phase })), Some(How::Begun), "{phase}");
    }
    assert_eq!(of(json!({ "phase": "settled" })), None);
    assert_eq!(of(json!({ "phase": "drafting" })), None);
    assert_eq!(team_change_of(&task(json!({ "plan": null }))), None);
}

#[test]
fn says_which_tasks_can_be_held() {
    assert!(can_hold(&task(json!({ "phase": "planned" }))));
    assert!(can_hold(&task(
        json!({ "phase": "running", "holdable": true })
    )));
    assert!(!can_hold(&task(json!({ "phase": "running" }))));
    assert!(!can_hold(&task(json!({ "phase": "held" }))));
}

#[test]
fn saves_only_the_edited_step_of_a_task_at_work_with_no_start_and_no_ending_to_pick() {
    let d = dialog(at_work(json!({})));
    let shown = d.shown();
    assert!((shown.saves, shown.starts, shown.end) == (true, false, None));
    let text = &words().app.task.team;
    assert_eq!(
        d.why(PlanStepKey::Implement).as_deref(),
        Some(text.next_turn)
    );
    d.opened.calls.accept("ChangeTeam");
    d.team.skip(true);
    d.save(false);
    assert_eq!(d.shown().busy, Some(Busy::Save), "from the press");
    d.save(false);
    d.opened.runtime.run();
    let made = d.opened.calls.made_of("ChangeTeam");
    assert_eq!(made.len(), 1, "a second press while it goes is none");
    assert_eq!(made[0]["taskId"], "t1");
    assert_eq!(made[0]["steps"], json!([step("review", "codex", true)]));
    assert!(d.opened.calls.made_of("ChangePlan").is_empty());
    assert!(d.team.closed());
    assert_eq!(d.team.saved().len(), 1);
}

#[test]
fn says_when_a_change_of_the_reviewer_takes_effect() {
    let text = &words().app.task.team;
    let review = |with: Value| dialog(at_work(with)).why(PlanStepKey::Review);
    assert_eq!(
        review(json!({ "reviewerChange": "next_round" })).as_deref(),
        Some(text.next_round)
    );
    assert_eq!(
        review(json!({ "reviewerChange": "next_ship" })).as_deref(),
        Some(text.next_ship)
    );
    let merged = change_json(json!({ "state": "merged" }));
    assert_eq!(
        review(json!({ "phase": "ready", "change": merged })).as_deref(),
        Some(text.next_ship)
    );
    // Its work up already, a review added reads it as it stands.
    let d = dialog(with_review(
        true,
        json!({ "phase": "ready", "change": change_json(json!({})) }),
    ));
    assert_eq!(d.why(PlanStepKey::Review), None);
    d.team.skip(false);
    assert_eq!(d.why(PlanStepKey::Review).as_deref(), Some(text.reads_now));
}

#[test]
fn offers_a_review_to_a_change_that_has_none_and_shows_a_plain_task_only_what_it_has() {
    let alone = json!({ "steps": [step("implement", "claude-code", false)] });
    let none = |kind: &str| {
        dialog(planned(
            json!({ "phase": "running", "reviewerChange": "now", "kind": kind }),
            alone.clone(),
        ))
    };
    assert!(!none("plain").shows(PlanStepKey::Review));
    assert!(!dialog(with_review(true, json!({ "kind": "plain" }))).shows(PlanStepKey::Review));
    let d = none("change");
    assert!(
        d.shown().steps[1].step.skipped,
        "off, for the person to add"
    );
    d.opened.calls.accept("ChangeTeam");
    d.team.skip(false);
    d.save(false);
    d.opened.runtime.run();
    assert_eq!(
        d.opened.calls.made_of("ChangeTeam")[0]["steps"],
        json!([step("review", "codex", false)]),
        "another agent than its lead"
    );
}

#[test]
fn keeps_what_the_person_changed_over_what_moves_meanwhile_and_says_it_settled() {
    let d = dialog(at_work(json!({})));
    d.team.choose(
        PlanStepKey::Implement,
        Choice::new("codex", Some("large"), None),
    );
    let moved = planned(
        json!({ "phase": "running" }),
        json!({ "steps": [step("implement", "opencode", false), step("review", "opencode", false)] }),
    );
    let shown = d.team.shown(Some(&moved), &agents());
    let who: Vec<&str> = shown
        .steps
        .iter()
        .map(|one| one.step.agent_id.as_str())
        .collect();
    assert_eq!(who, ["codex", "opencode"]);

    let shown = d
        .team
        .shown(Some(&task(json!({ "phase": "settled" }))), &agents());
    assert_eq!(shown.settled, Some(words().app.task.team.settled));
    assert!(!shown.saves);
    // Gone from the board says so too.
    assert!(d.team.shown(None, &agents()).settled.is_some());
}

#[test]
fn a_plan_on_its_countdown_is_held_as_it_opens_and_starts_with_its_new_team_once_it_is() {
    let d = dialog(planned(
        json!({ "phase": "planned" }),
        json!({ "end": "draft" }),
    ));
    for call in ["ChangePlan", "StartPlan"] {
        d.opened.calls.accept(call);
    }
    d.opened.calls.hold("HoldPlan");
    d.opened.runtime.run();
    assert_eq!(d.opened.calls.made_of("HoldPlan")[0]["planId"], "pln1");
    assert!(d.shown().starts);
    assert_eq!(d.shown().end, Some(TaskEnd::Draft));
    d.team.end(TaskEnd::Here);
    d.save(true);
    d.opened.runtime.run();
    assert!(
        d.opened.calls.made_of("ChangePlan").is_empty(),
        "its hold hasn't answered"
    );
    d.opened.calls.answer("HoldPlan", |_| Ok(json!(true)));
    assert!(d.opened.calls.let_go("HoldPlan"));
    d.opened.runtime.run();
    assert_eq!(d.opened.calls.made_of("ChangePlan")[0]["end"], "here");
    assert_eq!(d.opened.calls.made_of("StartPlan").len(), 1);
    assert!(d.team.closed());
}

#[test]
fn one_begun_before_its_hold_reached_it_changes_as_a_running_task_does() {
    let d = dialog(planned(json!({ "phase": "planned" }), json!({})));
    d.opened.calls.answer("HoldPlan", |_| Ok(json!(false)));
    d.opened.calls.accept("ChangeTeam");
    d.opened.runtime.run();
    assert!(!d.shown().starts);
    d.team.skip(true);
    d.save(false);
    d.opened.runtime.run();
    assert_eq!(d.opened.calls.made_of("ChangeTeam").len(), 1);
    assert!(d.opened.calls.made_of("ChangePlan").is_empty());
}

#[test]
fn stays_open_with_why_where_it_wasnt_taken() {
    let d = dialog(at_work(json!({})));
    d.opened.calls.refuse("ChangeTeam", gone());
    d.team.skip(true);
    d.save(false);
    d.opened.runtime.run();
    let shown = d.shown();
    assert!(!d.team.closed());
    assert!(shown.error.is_some());
    assert_eq!(shown.busy, None);
}
