//! The presses of a task's header and thread (the renderer's `useTask.ts`): what each shows from the press on, and what it
//! asks of the runtime.

mod support;

use std::rc::Rc;

use althar_client::reads::keys;
use althar_contract::{
    ErrorCode, ErrorCodeDraftChanged, ErrorCodeDraftChangedWhat, ThreadSnapshot,
};
use althar_window::features::task::model::TaskModel;
use althar_window::shared::conversation::Composing;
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
