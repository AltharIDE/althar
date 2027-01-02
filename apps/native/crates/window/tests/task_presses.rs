//! The presses of a task's header and thread (the renderer's `useTask.ts`): what each shows from the press on, and what it
//! asks of the runtime.

mod support;

use std::rc::Rc;

use althar_client::Failed;
use althar_client::reads::keys;
use althar_contract::{
    ApiError, ErrorCode, ErrorCodeDraftChanged, ErrorCodeDraftChangedWhat, ErrorCodeNotFound,
    ThreadSnapshot,
};
use althar_window::features::task::model::{TaskModel, ToClose};
use althar_window::shared::conversation::Composing;
use althar_window::shared::conversation::picks::Picks;
use althar_window::shared::thread::blocks::Block;
use althar_window::shared::thread::rounds::RoundBlock;
use althar_window::state::Saved;
use serde_json::{Value, json};
use support::{Opened, opened};

fn snapshot(over: Value) -> Value {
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
    json!({
        "threadId": "th1", "cursor": 10, "project": { "id": "p1", "name": "kestrel" }, "host": null,
        "task": task, "session": null, "attention": [], "items": [], "earlier": false, "reports": [],
    })
}

struct View {
    opened: Opened,
    model: TaskModel,
}

fn view(task: Value) -> View {
    let opened = opened();
    let head = snapshot(task);
    let kept: ThreadSnapshot = serde_json::from_value(head.clone()).unwrap();
    opened.calls.answer("GetThread", move |_| Ok(head.clone()));
    let composing = Composing::of(&Saved::in_memory(), &opened.scope);
    let model = TaskModel::new(opened.workspace.clone(), "th1", &composing, &opened.scope);
    opened
        .workspace
        .reads()
        .set::<ThreadSnapshot>(&keys::thread("th1").key, move |_| Some(kept));
    View { opened, model }
}

impl View {
    fn task(&self) -> althar_contract::ThreadSnapshotTask {
        Rc::unwrap_or_clone(self.model.head().expect("a head")).task
    }
}

#[test]
fn moving_it_to_a_worker_shows_it_going_there_at_once() {
    let view = view(json!({}));
    view.opened.calls.hold("MoveTaskTo");
    view.model.move_to("worker-1", None);
    assert_eq!(
        view.task().placing.map(|placing| placing.to).as_deref(),
        Some("worker-1")
    );
    view.opened.runtime.run();
    assert_eq!(view.opened.calls.made_of("MoveTaskTo")[0]["to"], "worker-1");
}

#[test]
fn an_issue_left_open_shows_so_on_the_issue_it_names_alone() {
    let issue = |key: &str| {
        json!({
            "key": key, "ref": key, "link": format!("link-{key}"), "product": "linear", "title": key,
            "url": "https://linear.app", "status": { "name": "Todo", "category": "todo" },
            "priority": null, "container": null,
        })
    };
    let view = view(json!({ "fromIssues": [issue("KES-1"), issue("KES-2")] }));
    view.opened.calls.hold("SetTaskIssuePart");
    view.model.set_issue_part(true, "link-KES-2");
    let parts: Vec<Option<bool>> = view
        .task()
        .from_issues
        .into_iter()
        .flatten()
        .map(|one| one.part_of)
        .collect();
    assert_eq!(parts, [None, Some(true)]);
    assert_eq!(view.task().issue_part_of, None);
}

#[test]
fn what_it_changed_is_read_afresh_from_git() {
    let view = view(json!({}));
    let mut fresh = snapshot(json!({ "commits": 3 }));
    fresh["cursor"] = json!(12);
    view.opened
        .calls
        .answer("GetThread", move |_| Ok(fresh.clone()));
    view.model.read_files();
    view.opened.runtime.run();
    let asked = view.opened.calls.made_of("GetThread");
    assert!(asked.iter().any(|one| one["fresh"] == json!(true)));
    assert_eq!(view.task().commits.get(), 3.);
}

#[test]
fn a_branch_that_cant_be_worked_toward_says_why_where_it_was_asked() {
    let view = view(json!({}));
    view.opened.calls.refuse(
        "WorkToward",
        ErrorCode::DraftChanged(ErrorCodeDraftChanged {
            tag: Default::default(),
            what: ErrorCodeDraftChangedWhat::Issue,
            extra: Default::default(),
        }),
    );
    let refused: Rc<std::cell::RefCell<Option<String>>> = Rc::default();
    let hears = refused.clone();
    let asking = view.model.work_toward("release");
    view.opened
        .scope
        .detach(async move { *hears.borrow_mut() = asking.await });
    view.opened.runtime.run();
    assert!(refused.borrow().is_some());
    assert_eq!(
        view.model.conversation().error(),
        None,
        "the field says it, not the composer"
    );
}

#[test]
fn a_press_a_host_refused_for_its_sign_in_offers_signing_in_again_until_it_is_dismissed() {
    let view = view(json!({}));
    let refused = |why: &str| -> ErrorCode {
        serde_json::from_value(
            json!({ "_tag": "ConnectorFailed", "service": "github", "why": why }),
        )
        .unwrap()
    };
    view.opened
        .calls
        .refuse("StopTask", refused("unauthorized"));
    view.model.stop();
    view.opened.runtime.run();
    assert!(view.model.conversation().error().is_some());
    assert!(view.model.host_signed_out());
    view.model.conversation().dismiss_error();
    assert!(!view.model.host_signed_out());
    view.opened.calls.refuse("StopTask", refused("unreachable"));
    view.model.stop();
    view.opened.runtime.run();
    assert!(view.model.conversation().error().is_some());
    assert!(!view.model.host_signed_out());
}

#[test]
fn a_task_on_a_worker_not_listed_offers_its_leads_agent_alone() {
    let lead = json!({ "agentId": "codex", "model": null, "account": null });
    let view = view(json!({ "workerId": "worker-1", "lead": lead }));
    let head = view.model.head().unwrap();
    let worker = view.model.on_worker(&head).expect("its worker");
    assert_eq!(worker.worker_id, "worker-1");
    assert_eq!(worker.providers, ["codex"]);
    let here = self::view(json!({ "lead": lead }));
    let head = here.model.head().unwrap();
    assert!(here.model.on_worker(&head).is_none());
}

#[test]
fn what_its_agent_says_it_has_again_is_read_again() {
    let view = view(json!({}));
    view.opened.calls.answer("ListAgentCommands", |_| {
        Ok(json!({ "commands": [], "started": true }))
    });
    let picks = Picks::new(view.opened.workspace.clone(), &view.opened.scope);
    picks.set_about(Some("th1"), Some("codex"), None);
    view.opened.runtime.run();
    let read = || view.opened.calls.made_of("ListAgentCommands").len();
    assert_eq!(read(), 1);
    let says = |thread: &str| {
        let said = json!({ "_tag": "Commands", "threadId": thread });
        let heard = serde_json::from_value(said).unwrap();
        view.opened.workspace.live().heard(&heard);
        view.opened.runtime.run();
    };
    says("another");
    assert_eq!(read(), 1);
    says("th1");
    assert_eq!(read(), 2);
}

#[test]
fn what_moves_while_its_head_is_being_read_is_read_too() {
    let view = view(json!({}));
    let read = || view.opened.calls.made_of("GetThread").len();
    view.opened.runtime.run();
    let before = read();
    view.opened.calls.hold("GetThread");
    let asks = || {
        let reading = view.model.conversation().read_head();
        view.opened.scope.detach(reading);
        view.opened.runtime.run();
    };
    asks();
    assert_eq!(read(), before + 1);
    // Moved twice since that read began: one more read, once it has landed, says both.
    asks();
    asks();
    assert_eq!(read(), before + 1);
    assert!(view.opened.calls.let_go("GetThread"));
    view.opened.runtime.run();
    assert_eq!(read(), before + 2);
}

fn refused(code: Value, detail: Option<&str>) -> Failed {
    let mut error = ApiError::coded(serde_json::from_value(code).unwrap(), "Refused.");
    error.detail = detail.map(str::to_owned);
    Failed::of(error)
}

/// `task.test.tsx`'s pushes that failed: git's words are kept apart from the sentence, and trying again is offered only
/// where the host couldn't be reached or didn't answer.
#[test]
fn a_push_refused_keeps_what_git_said_and_goes_again_only_where_its_host_didnt_answer() {
    for (why, again) in [
        ("denied", false),
        ("unreachable", true),
        ("unanswered", true),
    ] {
        let view = view(json!({}));
        view.opened.calls.answer("PushBranch", move |_| {
            Err(refused(
                json!({ "_tag": "PushRefused", "remote": "origin", "why": why }),
                Some("fatal: no\nExit code 128."),
            ))
        });
        view.model.outputs().push_branch();
        view.opened.runtime.run();
        let said = view.model.git_said().expect("what git said");
        assert_eq!(said.detail.as_deref(), Some("fatal: no\nExit code 128."));
        assert_eq!(said.may_go_again(), again, "{why}");
        let error = view.model.error().expect("its sentence");
        assert!(!error.contains("Exit code"));
        view.model.conversation().dismiss_error();
        assert_eq!(view.model.git_said(), None);
    }
}

/// Its card says it isn't in the workspace already, so the line over the composer doesn't say it again.
#[test]
fn a_refusal_for_work_not_in_the_workspace_is_left_to_its_card() {
    let view = view(json!({}));
    view.opened.calls.answer("PushBranch", |_| {
        Err(refused(
            json!({ "_tag": "NotInWorkspace", "name": "kestrel", "why": "unsent" }),
            None,
        ))
    });
    view.model.outputs().push_branch();
    view.opened.runtime.run();
    assert!(view.model.conversation().error().is_some());
    assert_eq!(view.model.error(), None);
}

#[test]
fn a_task_nothing_was_said_in_yet_is_thinking_only_while_an_agent_is_on_its_way() {
    let thinks = |phase: &str| {
        let mut head = snapshot(json!({
            "phase": phase, "request": "Keep a session alive", "startedAt": "2026-09-29T12:00:00.000Z",
        }));
        head["accepting"] = json!("now");
        let head: ThreadSnapshot = serde_json::from_value(head).unwrap();
        let now = "2026-09-29T12:01:00Z".parse().unwrap();
        let (rounds, _) = view(json!({})).model.rounds(&head, &[], now);
        (rounds.iter()).any(|block| matches!(block, RoundBlock::Block(Block::Waiting(_))))
    };
    assert!(thinks("running"));
    // Its agent stopped twice, and its step waits on the person.
    assert!(!thinks("waiting"));
    assert!(!thinks("stopped"));
}

#[test]
fn what_a_goal_was_changed_to_is_there_again_where_it_didnt_hold() {
    let view = view(json!({ "goal": {
        "objective": "Verify staging", "status": "active", "rounds": 0, "roundLimit": 12,
        "progress": null, "detail": null, "waiting": false, "revision": 1,
    } }));
    view.opened.calls.refuse(
        "SetThreadGoal",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    view.model.edit_goal("Verify both");
    let objective = || view.task().goal.expect("a goal").objective;
    assert_eq!(objective(), "Verify both", "at once");
    view.opened.runtime.run();
    assert_eq!(objective(), "Verify staging");
    assert_eq!(view.model.goal_unsent().as_deref(), Some("Verify both"));
    view.model.put_goal_back();
    assert_eq!(view.model.goal_unsent(), None);
}

#[test]
fn a_title_that_didnt_hold_is_there_again_to_send() {
    let view = view(json!({}));
    view.opened.calls.refuse(
        "RenameTask",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    view.model.rename("Add a retry to checkout");
    assert_eq!(view.task().title, "Add a retry to checkout", "at once");
    view.opened.runtime.run();
    assert_eq!(view.task().title, "Add a retry");
    let unsent = view.model.title_unsent();
    assert_eq!(unsent.as_deref(), Some("Add a retry to checkout"));
}

/// Its card is folded as pressed: it starts afresh where the answer says it didn't go through.
#[test]
fn an_answer_to_a_checkout_or_a_step_held_says_whether_it_went_through() {
    use std::cell::Cell;

    let view = view(json!({}));
    let refused = || ErrorCode::NotFound(ErrorCodeNotFound::default());
    let calls = &view.opened.calls;
    calls.refuse("AnswerCheckout", refused());
    calls.refuse("HandOverHeld", refused());
    calls.accept("SkipReview");
    let went = |answering: futures_lite::future::BoxedLocal<bool>| {
        let heard = Rc::new(Cell::new(None));
        let hears = heard.clone();
        view.opened
            .scope
            .detach(async move { hears.set(Some(answering.await)) });
        view.opened.runtime.run();
        heard.get()
    };
    assert_eq!(went(view.model.answer_checkout("a1", "stash")), Some(false));
    let handing = view.model.hand_over_held("codex", None, None);
    assert_eq!(went(handing), Some(false));
    assert_eq!(went(view.model.skips_review()), Some(true));
}

#[test]
fn what_is_asked_of_the_lead_from_a_page_leaves_what_the_person_is_writing() {
    let view = view(json!({}));
    let drafts = view.model.composing().drafts.clone();
    drafts.set_text(view.model.draft(), |_| "And then".to_owned());
    view.opened.calls.hold("Send");
    view.model.ask_lead("Run it again");
    view.opened.runtime.run();
    let sent = view.opened.calls.made_of("Send");
    assert_eq!(sent[0]["body"], "Run it again");
    assert_eq!(drafts.text(view.model.draft()), "And then");
}

/// Bringing a pull request's commits in, or settling a conflict, is asked from its outputs, most often once its lead has
/// gone: asked of nobody, it would wait in the queue for good.
#[test]
fn what_its_outputs_ask_of_the_lead_starts_it_where_none_is_on_the_task() {
    let view = view(json!({
        "phase": "ready", "lead": { "agentId": "claude-code", "model": "opus", "account": null },
    }));
    view.opened.calls.accept("Send");
    view.opened
        .calls
        .answer("StartSession", |_| Ok(json!("s1")));
    view.model.say_to_lead("Merge what it has");
    view.opened.runtime.run();
    assert_eq!(
        view.opened.calls.made_of("Send")[0]["body"],
        "Merge what it has"
    );
    let started = view.opened.calls.made_of("StartSession");
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["agentId"], "claude-code");
}

#[test]
fn an_earlier_answer_on_an_issue_never_takes_back_the_later_one() {
    let issue = json!({
        "key": "KES-1", "ref": "KES-1", "link": "link-KES-1", "product": "linear", "title": "One",
        "url": "https://linear.app", "status": { "name": "Todo", "category": "todo" },
        "priority": null, "container": null,
    });
    let view = view(json!({ "fromIssues": [issue] }));
    view.opened.calls.accept("SetTaskIssuePart");
    view.opened.calls.hold("SetTaskIssuePart");
    view.model.set_issue_part(true, "link-KES-1");
    view.model.set_issue_part(false, "link-KES-1");
    view.opened.runtime.run();
    assert_eq!(view.task().issue_part_of, Some(false));
    // The later one is answered first.
    assert!(view.opened.calls.let_go_last("SetTaskIssuePart"));
    view.opened.runtime.run();
    assert_ne!(view.task().issue_part_of, Some(true));
}

fn to_close(url: &str) -> ToClose {
    ToClose {
        url: url.to_owned(),
        name: url.to_owned(),
        delete_branch: true,
    }
}

#[test]
fn abandoned_only_what_its_host_wouldnt_close_is_offered_again() {
    let change = |number: u32| {
        json!({
            "additions": 1, "changedFiles": 1, "checks": null, "deletions": 0, "draft": false, "head": "h",
            "listening": true, "localHead": "h", "noun": "pull request", "number": number, "prefix": "#",
            "product": "github", "repository": "kestrel/web", "short": "PR", "slug": null, "state": "open",
            "title": "Add a retry", "unpushed": 0, "url": format!("pr-{number}"), "diverged": null,
        })
    };
    let view = view(json!({ "changes": [change(1), change(2), change(3)] }));
    let abandons = |close: Vec<ToClose>| {
        let left = Rc::new(std::cell::RefCell::new(None));
        let (to, going) = (left.clone(), view.model.abandon(close));
        view.opened
            .scope
            .detach(async move { *to.borrow_mut() = going.await });
        view.opened.runtime.run();
        left.take()
    };
    view.opened.calls.accept("AbandonTask");
    view.opened.calls.answer("ClosePullRequest", |asked| {
        if asked["url"] == "pr-2" {
            Err(Failed::said("It is locked."))
        } else {
            Ok(json!({ "branch": null }))
        }
    });
    // The third is left open, as the person chose.
    let left = abandons(vec![to_close("pr-1"), to_close("pr-2")]);
    assert_eq!(left, Some(vec!["pr-2".to_owned()]));
    assert!(view.model.error().is_some());
    // Closed, its branch kept: said, with nothing left to offer.
    view.opened.calls.answer("ClosePullRequest", |_| {
        Ok(json!({ "branch": "It is protected." }))
    });
    assert_eq!(abandons(vec![to_close("pr-1")]), Some(Vec::new()));
    assert!(view.model.error().is_some());
    view.opened
        .calls
        .answer("AbandonTask", |_| Err(Failed::said("Not now.")));
    assert_eq!(abandons(vec![to_close("pr-1")]), None);
}
