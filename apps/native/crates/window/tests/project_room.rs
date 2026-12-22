//! A project room's own presses (`features/project/useProject.ts`; the renderer's `project.test.tsx` and
//! `notBegun.test.tsx`, their cases of what a press shows at once, sends and says on a refusal: the cards as they are
//! drawn are the view's).
mod support;

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::keys;
use althar_contract::{CoordinatorSnapshot, ErrorCode, ErrorCodeNotFound};
use althar_store::sync::GATHER;
use althar_store::testing::ChangeOptions;
use althar_store::wire::CollectionKey;
use althar_window::data::boards::board_snapshot_of;
use althar_window::features::project::room::{ProjectRoom, RunRef};
use althar_window::shared::conversation::{Conversation, ConversationOf};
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
