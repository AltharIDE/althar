//! Who does a task, changed from its dialog (the renderer's `team.test.tsx`): what each task's team can change, what the
//! dialog shows of it, and what it saves.

mod board_fixtures;
mod models_fixtures;
mod support;

use althar_contract::{BoardTask, ErrorCode, ErrorCodeNotFound, PlanStep, PlanStepKey, TaskEnd};
use althar_window::features::team::offer::{OfferStands, ReviewOffers, Reviewer};
use althar_window::features::team::{
    Busy, ChangeTeam, How, TeamOf, TeamShown, TeamStands, can_hold, team_change_of, team_line,
    yet_to_begin,
};
use althar_window::shared::models::Choice;
use althar_window::shared::models::model_names::ModelNames;
use althar_words::words;
use board_fixtures::{change_json, over, task, task_json};
use models_fixtures::{agents, models};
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
    // Asked to be abandoned from its row, it is asked again once it has work to lose.
    assert!(yet_to_begin(&planned(
        json!({ "phase": "held" }),
        json!({})
    )));
    assert!(!yet_to_begin(&planned(
        json!({ "phase": "running" }),
        json!({})
    )));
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
fn what_was_saved_goes_though_the_screen_is_left_before_its_hold_answers() {
    let d = dialog(planned(json!({ "phase": "planned" }), json!({})));
    for call in ["ChangePlan", "StartPlan"] {
        d.opened.calls.accept(call);
    }
    d.opened.calls.hold("HoldPlan");
    d.opened.runtime.run();
    d.team.skip(true);
    d.save(true);
    let Dialog { opened, team, .. } = d;
    drop(team);
    opened.calls.answer("HoldPlan", |_| Ok(json!(true)));
    assert!(opened.calls.let_go("HoldPlan"));
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("ChangePlan").len(), 1);
    assert_eq!(opened.calls.made_of("StartPlan").len(), 1);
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

/* ---- opened by its id, from a card or a row ---- */

fn stands(open: &Opened, team: &TeamOf, tasks: Option<&[BoardTask]>) -> TeamStands {
    team.stands(&open.workspace, tasks, None, &open.scope)
}

fn said(stands: TeamStands) -> (String, &'static str) {
    match stands {
        TeamStands::Not { title, said } => (title, said),
        TeamStands::Team(_) => panic!("the team already"),
        TeamStands::Unread(why) => panic!("unread: {why}"),
    }
}

#[test]
fn opened_before_the_board_is_read_it_says_so_and_becomes_the_team_once_it_is() {
    let (open, t) = (opened(), &words().app.task.team);
    let task = at_work(json!({}));
    let team = TeamOf::new(&task.task_id);
    assert_eq!(said(stands(&open, &team, None)), (String::new(), t.reading));
    let read = std::slice::from_ref(&task);
    assert!(matches!(
        stands(&open, &team, Some(read)),
        TeamStands::Team(_)
    ));
    // It stays the team once it has been, whatever the board reads next, until it is closed.
    let TeamStands::Team(shown) = stands(&open, &team, Some(&[])) else {
        panic!("the team");
    };
    assert!(!team.closed());
    shown.close();
    assert!(team.closed());
}

#[test]
fn opened_on_a_task_gone_or_settled_it_says_so_and_why_the_board_cant_be_read() {
    let (open, t) = (opened(), &words().app.task.team);
    let settled = at_work(json!({ "phase": "settled" }));
    let team = TeamOf::new(&settled.task_id);
    assert_eq!(
        said(stands(&open, &team, Some(&[]))),
        (String::new(), t.begun)
    );
    let title = settled.title.clone();
    assert_eq!(
        said(stands(&open, &team, Some(&[settled]))),
        (title, t.settled)
    );
    let unread = team.stands(&open.workspace, None, Some("Gone.".to_owned()), &open.scope);
    assert!(matches!(unread, TeamStands::Unread(why) if why == "Gone."));
}

#[test]
fn says_the_team_in_a_line_at_the_head_of_a_rows_menu() {
    let names = ModelNames::new(Some(&models()), Some(&agents()));
    let line = |task: &BoardTask| {
        let plan = task.plan.as_ref().expect("a plan");
        team_line(plan, &names).expect("a line")
    };
    let t = &words().app.task.team;
    let task = with_review(false, json!({}));
    let reviewer = {
        let steps = &task.plan.as_ref().expect("a plan").steps;
        let review = steps.iter().find(|step| step.key == PlanStepKey::Review);
        let review = review.expect("a review");
        names
            .model(Some(&review.agent_id), review.model.as_deref(), None)
            .name
    };
    assert!(
        line(&task).ends_with(&t.reviews(&reviewer)),
        "{}",
        line(&task)
    );
    let skipped = with_review(true, json!({}));
    assert!(line(&skipped).ends_with(t.no_review), "{}", line(&skipped));
}

/* ---- a review offered in the thread ---- */

fn offered(open: bool) -> BoardTask {
    let offer = step("review", "codex", false);
    let mut task = at_work(json!({}));
    let plan = task.plan.as_mut().expect("a plan");
    plan.steps.retain(|step| step.key != PlanStepKey::Review);
    if open {
        task.review_offer = Some(serde_json::from_value(offer).expect("a step"));
    }
    task
}

fn open_offer(offers: &ReviewOffers, task: &BoardTask) -> (PlanStep, Option<String>) {
    match offers.stands("i1", task) {
        Some(OfferStands::Open { step, error }) => (step, error),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_review_offered_adds_the_reviewer_it_names_without_resubmitting_the_lead() {
    let open = opened();
    open.calls.accept("ChangeTeam");
    let offers = ReviewOffers::new(open.workspace.clone(), &open.scope);
    let task = offered(true);
    let (step, error) = open_offer(&offers, &task);
    assert_eq!((step.agent_id.as_str(), error), ("codex", None));
    assert!(open.calls.made().is_empty(), "nothing is added unasked");
    offers.add("i1", &task.task_id, &step);
    // Shown from the press, though the card is read again with the offer before the runtime answers.
    let answered = OfferStands::Answered(Some(Reviewer {
        agent_id: "codex".to_owned(),
        model: None,
    }));
    assert_eq!(offers.stands("i1", &task), Some(answered));
    open.runtime.run();
    let made = &open.calls.made_of("ChangeTeam")[0];
    assert_eq!(made["taskId"], json!(task.task_id));
    let steps = made["steps"].as_array().expect("its steps");
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0]["key"], json!("review"));
}

#[test]
fn a_review_turned_down_says_so_and_is_offered_again_with_why_where_that_failed() {
    let open = opened();
    open.calls.refuse("DeclineReview", gone());
    let offers = ReviewOffers::new(open.workspace.clone(), &open.scope);
    let task = offered(true);
    let (step, _) = open_offer(&offers, &task);
    offers.decline("i1", &task.task_id, &step);
    assert_eq!(
        offers.stands("i1", &task),
        Some(OfferStands::Answered(None))
    );
    open.runtime.run();
    assert_eq!(open.calls.made_of("DeclineReview").len(), 1);
    assert!(open_offer(&offers, &task).1.is_some());
    // Turned down, or no longer the task's to take: nobody reviews it, or who does.
    assert_eq!(
        offers.stands("i1", &offered(false)),
        Some(OfferStands::Answered(None))
    );
}
