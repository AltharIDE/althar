//! A project room's own presses (`features/project/useProject.ts`; the renderer's `project.test.tsx` and
//! `notBegun.test.tsx`, their cases of what a press shows at once, sends and says on a refusal: the cards as they are
//! drawn are the view's).
mod support;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::Failed;
use althar_client::reads::keys;
use althar_contract::{
    BoardTaskPlan, CoordinatorSnapshot, ErrorCode, ErrorCodeNotFound, PlanStepKey, TaskCard,
    TaskEnd, WorksIn,
};
use althar_store::screens::Thread;
use althar_store::sync::GATHER;
use althar_store::testing::ChangeOptions;
use althar_store::wire::{CollectionKey, KeptObject};
use althar_window::data::boards::Stood;
use althar_window::data::boards::board_snapshot_of;
use althar_window::features::project::model::ProjectModel;
use althar_window::features::project::plan_card::{PlanNow, Plans};
use althar_window::features::project::room::{ProjectRoom, RunRef};
use althar_window::features::project::rooms::Room;
use althar_window::features::project::runs_on::{ANY, HOME};
use althar_window::features::project::talk::TalkModel;
use althar_window::shared::cards::run_of::{self, RanAt};
use althar_window::shared::conversation::{Composing, Conversation, ConversationOf};
use althar_window::shared::models::Choice;
use althar_window::shared::models::model_names::ModelNames;
use althar_window::state::Saved;
use futures_lite::future::BoxedLocal;
use serde_json::{Value, json};
use support::{Opened, opened};

struct View {
    opened: Opened,
    room: ProjectRoom,
    conversation: Conversation<CoordinatorSnapshot>,
    project: String,
    task: String,
}

fn none() -> ChangeOptions {
    ChangeOptions::default()
}

/// A run, as the runtime says it started.
fn launch() -> Value {
    json!({
        "command": "bun run dev", "ended": null, "id": "l1", "startedAt": "2026-10-01T10:00:00.000Z",
        "where": "kestrel",
    })
}

fn not_found() -> ErrorCode {
    ErrorCode::NotFound(ErrorCodeNotFound::default())
}

/// Runs the store until it reads nothing and the fake has nothing more to send.
fn idle(opened: &Opened) {
    let mut quiet = 0;
    for _ in 0..2_000 {
        opened.runtime.run();
        let busy = opened.workspace.synced().busy();
        if busy.gathering {
            quiet = 0;
            opened.runtime.adjust(GATHER);
        } else if !busy.reading && opened.fake.drained() {
            quiet += 1;
            if quiet >= 8 {
                return;
            }
        } else {
            quiet = 0;
        }
        opened.runtime.adjust(1);
    }
    panic!("the store never settled");
}

/// A coordinator's head, with the items given (any kind: what a clear takes is by kind) and its view at `version`.
fn head(items: Vec<Value>, version: i64) -> CoordinatorSnapshot {
    serde_json::from_value(json!({
        "cursor": 3, "earlier": false, "host": null, "items": items, "launches": [],
        "project": { "id": "p1", "name": "kestrel" }, "runnables": [], "session": null, "threadId": "thc",
        "view": {
            "clearable": true, "cleared": false, "earlierOpen": false, "forgettable": true, "from": null,
            "version": version,
        },
    }))
    .unwrap_or_else(|failed| panic!("a head: {failed}"))
}

/// The room of a project with one task on its board, over a coordinator's thread `thc`.
fn view() -> View {
    let opened = opened();
    let project = opened.fake.add_project("kestrel", none());
    let task = opened.fake.add_task(&project, "Add a retry", none());
    opened.fake.deliver();
    for key in [
        CollectionKey::Projects,
        CollectionKey::open(project.clone()),
        CollectionKey::settled(project.clone()),
    ] {
        opened.runtime.start(opened.workspace.synced().hold(key));
    }
    idle(&opened);
    let conversation = Conversation::new(
        opened.workspace.clone(),
        ConversationOf {
            head: keys::coordinator(&project),
            thread_id: Some("thc".to_owned()),
            pick_starts: false,
        },
        &opened.scope,
        false,
    );
    let room = ProjectRoom::new(
        opened.workspace.clone(),
        &project,
        conversation.clone(),
        &opened.scope,
    );
    View {
        opened,
        room,
        conversation,
        project,
        task,
    }
}

impl View {
    /// Its head reads, where a test looks for what a press alone says: one that can't be read says why in the same line.
    fn head_reads(&self) {
        let read = serde_json::to_value(head(Vec::new(), 1)).unwrap();
        self.opened
            .calls
            .answer("GetCoordinator", move |_| Ok(read.clone()));
        idle(&self.opened);
    }

    /// Starts what a press gave to run, as its screen does: whether it went, once it has.
    fn run(&self, went: BoxedLocal<bool>) -> Rc<Cell<Option<bool>>> {
        let said = Rc::new(Cell::new(None));
        let to = said.clone();
        self.opened
            .scope
            .detach(async move { to.set(Some(went.await)) });
        self.opened.runtime.run();
        said
    }

    /// Where the board shows a task now.
    fn phase(&self) -> Option<String> {
        let synced = self.opened.workspace.synced();
        let snapshot = synced.snapshot();
        let board = synced.store().screens().board(&self.project);
        let board = board_snapshot_of(&board.read(&snapshot))?;
        board
            .tasks
            .iter()
            .find(|one| one.task_id == self.task)
            .map(|one| one.phase.as_str().to_owned())
    }

    fn head_is(&self, snapshot: CoordinatorSnapshot) {
        self.opened
            .workspace
            .reads()
            .set::<CoordinatorSnapshot>(&keys::coordinator(&self.project).key, move |_| {
                Some(snapshot)
            });
    }

    fn sent(&self, tag: &str) -> Vec<Value> {
        self.opened.calls.made_of(tag)
    }
}

#[test]
fn starts_a_held_plan_on_the_chosen_worker() {
    let view = view();
    view.head_reads();
    let worker = format!("wrk_{}", "a".repeat(32));
    view.opened.calls.refuse("StartPlan", not_found());
    let said = view.run(view.room.start_plan("pln1", Some(Some(&worker))));
    idle(&view.opened);
    let made = view.sent("StartPlan");
    assert_eq!(made[0]["planId"], "pln1");
    assert_eq!(made[0]["workerId"], worker.as_str());
    // Refused, it says why over the composer, and is not under way any more.
    assert_eq!(said.get(), Some(false));
    assert!(view.conversation.error().is_some_and(|why| !why.is_empty()));
    assert!(view.conversation.busy().is_empty());
    // Pressed again, the line is cleared, and it goes.
    view.opened.calls.accept("StartPlan");
    let again = view.run(view.room.start_plan("pln1", Some(Some(&worker))));
    assert_eq!(view.conversation.error(), None);
    idle(&view.opened);
    assert_eq!(again.get(), Some(true));
    assert_eq!(view.sent("StartPlan").len(), 2);
}

#[test]
fn holds_changes_and_starts_a_plan_before_it_starts_on_its_own() {
    let view = view();
    for tag in ["StartPlan", "ChangePlan"] {
        view.opened.calls.accept(tag);
    }
    view.opened.calls.answer("HoldPlan", |_| Ok(json!(true)));
    let steps = json!([
        { "key": "implement", "agentId": "claude-code", "model": null, "skipped": false },
        { "key": "review", "agentId": "codex", "model": null, "effort": "high", "skipped": false },
    ]);
    view.run(
        view.room
            .change_plan("pln1", steps.clone(), Some(Value::Null), None, None),
    );
    view.run(view.room.hold_plan("pln1"));
    view.run(view.room.start_plan("pln1", None));
    idle(&view.opened);
    let changed = &view.sent("ChangePlan")[0];
    assert_eq!(changed["planId"], "pln1");
    assert_eq!(changed["steps"], steps);
    assert_eq!(changed["end"], Value::Null);
    assert_eq!(view.sent("HoldPlan")[0]["planId"], "pln1");
    // Start now says nothing of where it runs: where it was placed before.
    let started = &view.sent("StartPlan")[0];
    assert_eq!(started["planId"], "pln1");
    assert!(started.get("workerId").is_none());
}

#[test]
fn says_when_a_plan_could_not_be_held() {
    let view = view();
    view.opened.calls.refuse("HoldPlan", not_found());
    let said = view.run(view.room.hold_plan("pln1"));
    idle(&view.opened);
    assert_eq!(said.get(), Some(false));
    assert!(view.conversation.error().is_some_and(|why| !why.is_empty()));
}

#[test]
fn says_where_a_planned_task_runs_once_it_starts_and_when_that_was_chosen() {
    let view = view();
    view.opened.calls.answer("PlacePlan", |_| Ok(json!(true)));
    let said = view.run(view.room.place_plan("pln1", None, Some(12.0)));
    idle(&view.opened);
    assert_eq!(said.get(), Some(true));
    let made = &view.sent("PlacePlan")[0];
    assert_eq!(made["planId"], "pln1");
    assert_eq!(made["workerId"], Value::Null);
    assert_eq!(made["chosenAt"], 12.0);
}

#[test]
fn stops_a_task_waiting_for_another_and_reopens_one_a_plan_waits_for() {
    let view = view();
    view.opened.calls.accept("StopWaiting");
    view.opened.calls.accept("ReopenTask");
    view.run(view.room.stop_waiting("t2", "t1"));
    view.run(view.room.reopen_task("t1"));
    idle(&view.opened);
    let stopped = &view.sent("StopWaiting")[0];
    assert_eq!(
        (stopped["taskId"].as_str(), stopped["on"].as_str()),
        (Some("t2"), Some("t1"))
    );
    assert_eq!(view.sent("ReopenTask")[0]["taskId"], "t1");
}

#[test]
fn shows_discard_at_once_and_as_it_was_again_where_the_runtime_turns_it_down() {
    let view = view();
    assert_eq!(view.phase().as_deref(), Some("running"));
    view.opened.calls.refuse("AbandonTask", not_found());
    let went = view.room.discard_task(&view.task);
    // In the frame it is pressed: the card is discarded.
    assert_eq!(view.phase().as_deref(), Some("settled"));
    let said = view.run(went);
    idle(&view.opened);
    assert_eq!(said.get(), Some(false));
    assert_eq!(view.phase().as_deref(), Some("running"));
    // The line says why.
    assert!(view.conversation.error().is_some_and(|why| !why.is_empty()));
}

#[test]
fn takes_the_conversation_from_the_thread_at_once_on_a_clear_and_puts_it_back_where_it_fails() {
    let view = view();
    view.head_is(head(
        vec![
            json!({ "kind": "chatter", "id": "m1" }),
            json!({ "kind": "chatter", "id": "m2" }),
        ],
        3,
    ));
    view.opened.calls.refuse("ClearView", not_found());
    view.opened.calls.hold("ClearView");
    let went = view.room.clear_view();
    // Gone from the press, before the runtime has it.
    let mut gone: Vec<String> = view.room.gone().into_iter().collect();
    gone.sort();
    assert_eq!(gone, ["m1", "m2"]);
    let said = view.run(went);
    view.opened.calls.let_go("ClearView");
    idle(&view.opened);
    // Refused, it is back, and the line says why.
    assert_eq!(said.get(), Some(false));
    assert!(view.room.gone().is_empty());
    assert!(view.conversation.error().is_some_and(|why| !why.is_empty()));
    assert_eq!(view.sent("ClearView")[0]["threadId"], "thc");
}

#[test]
fn keeps_the_conversation_gone_until_the_thread_is_read_rewritten() {
    let view = view();
    view.head_is(head(vec![json!({ "kind": "chatter", "id": "m1" })], 3));
    view.opened.calls.accept("ClearView");
    let said = view.run(view.room.clear_view());
    idle(&view.opened);
    assert_eq!(said.get(), Some(true));
    assert_eq!(view.room.gone().len(), 1);
    // The thread is read rewritten: its view is another version, and what was held back is no more.
    view.head_is(head(Vec::new(), 4));
    assert!(view.room.gone().is_empty());
}

#[test]
fn forgets_the_conversation_and_reads_the_thread_whole_again_and_undoes_a_clear() {
    let view = view();
    for tag in ["ForgetConversation", "UndoClearView", "ShowEarlier"] {
        view.opened.calls.accept(tag);
    }
    view.run(view.room.forget_conversation());
    view.run(view.room.undo_clear_view());
    view.run(view.room.show_earlier(true));
    idle(&view.opened);
    assert_eq!(view.sent("ForgetConversation")[0]["threadId"], "thc");
    assert_eq!(view.sent("UndoClearView")[0]["threadId"], "thc");
    let earlier = &view.sent("ShowEarlier")[0];
    assert_eq!(
        (earlier["threadId"].as_str(), earlier["open"].as_bool()),
        (Some("thc"), Some(true))
    );
}

#[test]
fn runs_the_project_on_its_default_branch_from_its_front_and_says_where_the_runtime_refused() {
    let view = view();
    view.opened.calls.answer("RunProject", |_| Ok(launch()));
    let said = view.run(view.room.run_project(None, None, &RunRef::default()));
    idle(&view.opened);
    assert_eq!(said.get(), Some(true));
    let made = &view.sent("RunProject")[0];
    assert_eq!(made["projectId"], view.project.as_str());
    assert_eq!(made["taskId"], Value::Null);
    assert_eq!(made["threadId"], "thc");
    assert!(made.get("runnableId").is_none());
    // A task's worktree, and a runnable picked.
    let said = view.run(
        view.room
            .run_project(Some("t1"), Some("dev"), &RunRef::default()),
    );
    idle(&view.opened);
    assert_eq!(said.get(), Some(true));
    let made = &view.sent("RunProject")[1];
    assert_eq!(
        (made["taskId"].as_str(), made["runnableId"].as_str()),
        (Some("t1"), Some("dev"))
    );
    view.opened.calls.refuse("RunProject", not_found());
    let said = view.run(view.room.run_project(None, None, &RunRef::default()));
    idle(&view.opened);
    assert_eq!(said.get(), Some(false));
    assert!(view.conversation.error().is_some_and(|why| !why.is_empty()));
}

#[test]
fn runs_one_on_a_branch_fetched_by_althar_and_throws_what_went_wrong_for_its_line() {
    let view = view();
    view.head_reads();
    let at = RunRef {
        branch: Some("release/0.8.0".to_owned()),
        pull_request: None,
        repository: Some("repo_api".to_owned()),
    };
    view.opened.calls.refuse("RunProject", not_found());
    let result: Rc<Cell<Option<bool>>> = Rc::default();
    let to = result.clone();
    let went = view.room.run_ref("dev", &at);
    view.opened
        .scope
        .detach(async move { to.set(Some(went.await.is_ok())) });
    idle(&view.opened);
    assert_eq!(result.get(), Some(false));
    let made = &view.sent("RunProject")[0];
    assert_eq!(made["branch"], "release/0.8.0");
    assert_eq!(made["repository"], "repo_api");
    assert_eq!(made["runnableId"], "dev");
    // What went wrong is the caller's to say: the room's line stays clear.
    assert_eq!(view.conversation.error(), None);
}

#[test]
fn holds_the_plan_before_the_host_is_asked_for_a_branch_and_leaves_it_held_where_the_host_refuses()
{
    let view = view();
    view.opened.calls.answer("HoldPlan", |_| Ok(json!(true)));
    view.opened.calls.refuse("CreateBranch", not_found());
    view.opened.calls.accept("ChangePlan");
    let said = view.run(view.room.change_plan_to_new_branch(
        "pln1",
        json!([]),
        Some(json!("draft")),
        "repo_api",
        "release/0.9.0",
    ));
    idle(&view.opened);
    assert_eq!(said.get(), Some(false));
    assert_eq!(view.sent("HoldPlan")[0]["planId"], "pln1");
    let made = &view.sent("CreateBranch")[0];
    assert_eq!(made["branch"], "release/0.9.0");
    assert_eq!(made["repositoryId"], "repo_api");
    // Held, and not changed: it stays toward its old branch, the line saying why.
    assert!(view.sent("ChangePlan").is_empty());
    assert!(view.conversation.error().is_some_and(|why| !why.is_empty()));
    // Made, the plan goes toward it.
    view.opened
        .calls
        .answer("CreateBranch", |_| Ok(json!("release/0.9.0")));
    let said = view.run(view.room.change_plan_to_new_branch(
        "pln1",
        json!([]),
        Some(json!("draft")),
        "repo_api",
        "release/0.9.0",
    ));
    idle(&view.opened);
    assert_eq!(said.get(), Some(true));
    assert_eq!(view.sent("ChangePlan")[0]["toward"], "release/0.9.0");
    assert_eq!(view.sent("ChangePlan")[0]["end"], "draft");
}

/// A plan as its card carries it, its steps the lead's and a review.
fn plan() -> BoardTaskPlan {
    serde_json::from_value(json!({
        "id": "pln1", "reason": null, "end": "draft", "startsAt": "2030-01-01T00:00:00.000Z",
        "worksIn": "worktree", "defaultBranch": "main", "branches": ["main", "release/0.9.0"],
        "steps": [
            { "key": "implement", "agentId": "claude-code", "model": null, "skipped": false },
            { "key": "review", "agentId": "codex", "model": null, "skipped": false },
        ],
    }))
    .unwrap()
}

fn planned(phase: &str) -> TaskCard {
    let mut card = json!({
        "answer": null, "branch": null, "change": null, "conflictUnsent": null, "handedBack": null,
        "issue": null, "kind": "change", "lead": "claude-code", "leadEffort": null, "leadModel": null,
        "phase": phase, "queued": null, "slug": "add-a-retry", "startedAt": null, "step": null,
        "summary": null, "taskId": "t1", "threadId": "th1", "title": "Add a retry", "waits": null,
        "waitsFor": [
            { "taskId": "t2", "threadId": "th2", "title": "Pairing", "slug": "pairing", "stands": "working" },
            { "taskId": "t3", "threadId": "th3", "title": "Seal", "slug": "seal", "stands": "abandoned" },
        ],
    });
    card["plan"] = serde_json::to_value(plan()).unwrap();
    serde_json::from_value(card).unwrap_or_else(|failed| panic!("a card: {failed}"))
}

fn plans(view: &View) -> Plans {
    Plans::new(
        view.opened.workspace.clone(),
        &view.project,
        view.room.clone(),
        &view.opened.scope,
    )
}

fn now(plans: &Plans, card: &TaskCard) -> PlanNow {
    plans.now(card, &plan(), &ModelNames::new(None, None), &|id| {
        id.to_owned()
    })
}

#[test]
fn a_plan_held_shows_held_from_the_press_and_counts_down_again_where_it_was_refused() {
    let view = view();
    let plans = plans(&view);
    view.opened.calls.refuse("HoldPlan", not_found());
    let card = planned("planned");
    assert!(!now(&plans, &card).held);
    plans.hold(&plan());
    assert!(now(&plans, &card).held);
    idle(&view.opened);
    assert!(!now(&plans, &card).held);
    assert!(view.conversation.error().is_some_and(|why| !why.is_empty()));
    assert!(now(&plans, &planned("held")).held);
}

#[test]
fn a_plan_changed_shows_each_change_at_once_and_sends_the_whole_of_it() {
    let view = view();
    let plans = plans(&view);
    view.opened.calls.accept("ChangePlan");
    let card = planned("planned");
    plans.skip(&plan(), |key| (key == PlanStepKey::Review).then_some(true));
    plans.choose(
        &plan(),
        PlanStepKey::Implement,
        &Choice {
            agent_id: "codex".into(),
            model: Some("gpt".into()),
            effort: Some("high".into()),
        },
    );
    plans.end(&plan(), TaskEnd::Here);
    plans.work_in(&plan(), WorksIn::Checkout, false);
    plans.toward(&plan(), "release/0.9.0");
    let shown = now(&plans, &card).chosen;
    assert!(shown.steps[1].skipped);
    assert_eq!(shown.steps[0].agent_id, "codex");
    assert_eq!(shown.end, Some(TaskEnd::Here));
    assert_eq!(shown.works_in, Some(WorksIn::Checkout));
    assert_eq!(shown.toward.as_deref(), Some("release/0.9.0"));
    idle(&view.opened);
    let made = view.sent("ChangePlan");
    let last = made.last().unwrap();
    assert_eq!(last["steps"][0]["agentId"], "codex");
    assert_eq!(last["steps"][1]["skipped"], true);
    assert_eq!(last["end"], "here");
    assert_eq!(last["toward"], "release/0.9.0");
    // Only what the press changed is said: where it works goes with its own press, and its branch with its own.
    assert_eq!(made[3]["worksIn"], "checkout");
    assert!(made[3].get("toward").is_none());
    // Over, the runtime's copy is what shows.
    assert_eq!(now(&plans, &card).chosen.steps[0].agent_id, "claude-code");
}

#[test]
fn the_default_branch_is_none_of_the_plans_own() {
    let view = view();
    let plans = plans(&view);
    view.opened.calls.accept("ChangePlan");
    plans.toward(&plan(), "main");
    idle(&view.opened);
    assert_eq!(view.sent("ChangePlan")[0]["toward"], Value::Null);
}

#[test]
fn a_start_turned_down_can_be_pressed_again() {
    let view = view();
    let plans = plans(&view);
    let card = planned("held");
    view.opened.calls.refuse("StartPlan", not_found());
    plans.start(&plan());
    assert_eq!(now(&plans, &card).attempt, 0);
    idle(&view.opened);
    assert_eq!(now(&plans, &card).attempt, 1);
    // Never placed, it says nothing of where it runs.
    assert!(view.sent("StartPlan")[0].get("workerId").is_none());
}

#[test]
fn a_place_chosen_shows_at_once_and_goes_back_where_it_was_turned_down() {
    let view = view();
    let plans = plans(&view);
    let card = planned("held");
    view.opened.calls.refuse("PlacePlan", not_found());
    assert_eq!(now(&plans, &card).selected, HOME);
    plans.place(&card, &plan(), ANY, false);
    assert_eq!(now(&plans, &card).selected, ANY);
    assert!(now(&plans, &card).lead_elsewhere);
    idle(&view.opened);
    assert_eq!(now(&plans, &card).selected, HOME);
}

#[test]
fn a_task_let_go_of_is_gone_from_the_press_and_back_where_it_did_not_go() {
    let view = view();
    let plans = plans(&view);
    let card = planned("held");
    let names = |plans: &Plans| {
        plans
            .waits_for(&card)
            .iter()
            .map(|one| one.title.clone())
            .collect::<Vec<_>>()
    };
    view.opened.calls.refuse("StopWaiting", not_found());
    assert_eq!(names(&plans), ["Pairing", "Seal"]);
    plans.stop_waiting("t1", "t2");
    assert_eq!(names(&plans), ["Seal"]);
    idle(&view.opened);
    assert_eq!(names(&plans), ["Pairing", "Seal"]);
}

/// The coordinator's conversation, as its screen has it, with `head` read.
fn talk(view: &View) -> (TalkModel, Composing) {
    let composing = Composing::of(&Saved::in_memory(), &view.opened.scope);
    let talk = TalkModel::new(
        view.opened.workspace.clone(),
        &view.project,
        "thc",
        view.conversation.clone(),
        &composing,
        &view.opened.scope,
    );
    view.head_is(head(Vec::new(), 1));
    (talk, composing)
}

#[test]
fn words_said_from_elsewhere_start_the_agent_picked_and_wait_in_the_composer_where_they_didnt_go() {
    let view = view();
    let (talk, composing) = talk(&view);
    // The one picked, not the one Althar would suggest.
    talk.lead()
        .choose(None, Choice::new("codex", Some("large"), None));
    view.opened.runtime.run();
    view.opened
        .calls
        .answer("StartSession", |_| Ok(json!("s1")));
    view.opened.calls.accept("Send");
    let taken = view.run(talk.say_for("Make it a task."));
    assert_eq!(taken.get(), Some(true));
    let started = view.sent("StartSession");
    assert_eq!(
        started.last().map(|start| start["agentId"].clone()),
        Some(json!("codex"))
    );
    assert_eq!(view.sent("Send")[0]["body"], "Make it a task.");
    assert_eq!(composing.drafts.text(talk.draft()), "");

    composing
        .drafts
        .set_text(talk.draft(), |_| "Half written".into());
    view.opened.calls.refuse("Send", not_found());
    let taken = view.run(talk.say_for("And this."));
    assert_eq!(taken.get(), Some(false));
    assert!(view.conversation.error().is_some());
    assert_eq!(
        composing.drafts.text(talk.draft()),
        "Half written\n\nAnd this."
    );
}

/// Forgetting the conversation, pressed before a clear has answered: what the clear took stays gone.
#[test]
fn forgetting_the_conversation_as_its_view_clears_brings_nothing_back() {
    let view = view();
    let (talk, _) = talk(&view);
    let said = KeptObject::from_json(json!({
        "kind": "item", "id": "m1", "threadId": "thc", "at": 1,
        "item": {
            "id": "m1", "kind": "user_message", "sequence": 1, "agentId": null,
            "createdAt": "2026-10-01T10:00:00.000Z",
            "content": { "text": "Why does it wait?", "links": [], "pictures": [], "files": [] },
        },
    }))
    .unwrap_or_else(|failed| panic!("an item: {failed}"));
    let synced = view.opened.workspace.synced();
    let thread = synced.store().screens().thread("thc");
    let empty = thread.read(&synced.snapshot());
    talk.read(&Arc::new(Thread {
        items: vec![Arc::new(said)],
        ..(*empty).clone()
    }));
    view.opened.calls.hold("ClearView");
    view.opened.calls.hold("ForgetConversation");
    assert_eq!(talk.items().len(), 1);
    talk.clear(false);
    assert!(talk.items().is_empty());
    talk.clear(true);
    assert!(talk.items().is_empty());
}

#[test]
fn runs_what_a_card_ran_again_where_it_ran() {
    let view = view();
    view.opened.calls.answer("RunProject", |_| Ok(launch()));
    view.run(view.room.run_again(&RanAt {
        task_id: Some("t1".to_owned()),
        runnable_id: Some("dev".to_owned()),
        at: Some(run_of::RunRef::Branch("release/0.8.0".to_owned())),
    }));
    idle(&view.opened);
    let made = &view.sent("RunProject")[0];
    assert_eq!(made["taskId"], "t1");
    assert_eq!(made["runnableId"], "dev");
    assert_eq!(made["branch"], "release/0.8.0");
    // A pull request's the same; one of the project's own place says neither.
    view.run(view.room.run_again(&RanAt {
        at: Some(run_of::RunRef::PullRequest("12".to_owned())),
        ..RanAt::default()
    }));
    idle(&view.opened);
    let made = &view.sent("RunProject")[1];
    assert_eq!(made["pullRequest"], "12");
    assert_eq!(made["taskId"], Value::Null);
}

/// Said over the composer, what failed in the conversation isn't said over the page too, nor on the project's settings;
/// why the projects can't be read is, on its home.
#[test]
fn what_failed_in_the_conversation_is_said_over_its_composer_alone() {
    let on = opened();
    on.calls.hold("GetCoordinator");
    on.calls.answer("ListProjects", |_| {
        Err(Failed::said("They couldn't be read."))
    });
    let model = ProjectModel::new(on.workspace.clone(), "p1", &on.scope);
    on.runtime
        .finish(
            on.workspace
                .reads()
                .fetch(&keys::projects(), althar_contract::Lane::Immediate),
        )
        .err();
    assert!(model.said_over(Room::Board).is_some());
    assert_eq!(model.said_over(Room::Settings), None);
    model.conversation().fail(&Failed::said("It didn't go."));
    assert!(model.conversation().error().is_some());
    for room in [Room::Both, Room::Board, Room::Talk, Room::Settings] {
        assert_eq!(model.said_over(room), None);
    }
}

/// A screen that shows a card or two of a board is drawn again as one of those is another, and not as another task's agent works;
/// where it read all of the board, for any.
#[test]
fn what_a_screen_read_of_the_board_is_what_it_hears_of() {
    let view = view();
    let other = (view.opened.fake).add_task(&view.project, "Round it", none());
    view.opened.fake.deliver();
    idle(&view.opened);
    let stood = Stood::new(view.opened.workspace.clone());
    let renames = |task: &str, title: &str| {
        view.opened.fake.rename(task, title, none());
        view.opened.fake.deliver();
        idle(&view.opened);
    };
    let title = || stood.task(&view.task).map(|task| task.title);
    assert!(!stood.moved(), "it read nothing");
    assert_eq!(title().as_deref(), Some("Add a retry"));
    assert!(!stood.moved());
    renames(&other, "Round refunds");
    assert!(!stood.moved(), "another task's");
    renames(&view.task, "Retry twice");
    assert!(stood.moved());
    assert!(!stood.moved(), "said once");
    assert_eq!(title().as_deref(), Some("Retry twice"));
    // One it asked for that isn't there yet, until it is.
    assert!(stood.task("none").is_none() && !stood.moved());
    assert!(stood.board(&view.project).is_some());
    renames(&other, "Round refunds to the cent");
    assert!(stood.moved());
}
