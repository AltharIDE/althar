//! What a task changed, over its window (the renderer's `useChanges.ts` and `useLineComments.ts`).

mod support;

use std::rc::Rc;

use althar_contract::{FileDiff, LineComment, TaskFinding, ThreadSnapshot};
use althar_window::features::task::changes::{Changes, Reading, finding_for, line_is_earlier};
use althar_window::model::moved;
use althar_window::shared::conversation::Composing;
use althar_window::state::Saved;
use serde_json::{Value, json};
use support::{Opened, opened};

fn finding(id: &str, review: &str, severity: &str, path: &str) -> Value {
    json!({
        "id": id, "review": review, "round": 1, "severity": severity, "state": "open",
        "title": null, "claim": "It is wrong", "commit": null, "reason": null, "file": path,
        "line": 2, "at": { "path": path, "line": 2, "changed": path != "README.md", "untouched": path == "README.md" },
    })
}

fn findings() -> Vec<TaskFinding> {
    let all = json!([
        finding("one", "review-1", "nit", "src/a.ts"),
        finding("two", "review-1", "blocking", "src/b.ts"),
        finding("three", "review-2", "major", "src/a.ts"),
    ]);
    serde_json::from_value(all).expect("findings")
}

#[test]
fn opens_a_review_on_the_finding_pressed_or_its_worst() {
    let all = findings();
    let on = |review, index| finding_for(&all, review, index).map(|one| one.id.as_str());
    assert_eq!(on(Some("review-1"), Some(0)), Some("one"));
    assert_eq!(on(Some("review-1"), None), Some("two"));
    // One past those it has is its worst.
    assert_eq!(on(Some("review-1"), Some(9)), Some("two"));
    assert_eq!(on(Some("review-3"), None), None);
    assert_eq!(on(None, None), None);
}

fn diff(truncated: bool) -> FileDiff {
    let file = json!({ "path": "src/a.ts", "status": "modified", "add": 1, "del": 1, "binary": false, "uncommitted": false });
    serde_json::from_value(json!({
        "file": file,
        "lines": [
            { "kind": "hunk", "text": "@@ -1,3 +1,3 @@" },
            { "kind": "context", "old": 1, "new": 1, "text": "a" },
            { "kind": "removed", "old": 2, "text": "b" },
            { "kind": "added", "new": 2, "text": "c" },
        ],
        "truncated": truncated,
    }))
    .expect("a diff")
}

fn comment(side: &str, start: i64, end: i64, code: Value) -> LineComment {
    serde_json::from_value(json!({
        "path": "src/a.ts", "side": side, "start": start, "end": end, "code": code, "note": "Why?",
    }))
    .expect("a comment")
}

#[test]
fn a_comment_is_earlier_once_its_lines_read_otherwise() {
    let as_quoted = json!([{ "kind": "context", "text": "a" }, { "kind": "added", "text": "c" }]);
    let moved = json!([{ "kind": "added", "text": "else" }]);
    let now = |comment: &LineComment, cut| line_is_earlier(comment, &diff(cut));
    assert_eq!(now(&comment("new", 1, 2, as_quoted), false), Some(false));
    assert_eq!(now(&comment("new", 2, 2, moved), false), Some(true));
    let removed = json!([{ "kind": "removed", "text": "b" }]);
    assert_eq!(now(&comment("old", 2, 2, removed), false), Some(false));
    // Past what was read: gone, or not known where the diff was cut.
    let past = json!([{ "kind": "added", "text": "z" }]);
    assert_eq!(now(&comment("new", 9, 9, past.clone()), false), Some(true));
    assert_eq!(now(&comment("new", 9, 9, past), true), None);
}

fn head() -> ThreadSnapshot {
    let file = |path: &str| json!({ "path": path, "status": "modified", "add": 1, "del": 0, "binary": false, "uncommitted": false });
    serde_json::from_value(json!({
        "threadId": "th1", "cursor": 10, "project": { "id": "p1", "name": "kestrel" }, "host": null,
        "task": {
            "id": "t1", "title": "Add a retry", "description": "", "request": null,
            "kind": "change", "slug": "add-a-retry", "state": "active", "branch": "althar/a",
            "worktree": "/w", "baseRef": "main", "phase": "running", "waits": null, "queued": null,
            "steps": [], "lead": null, "step": null, "stepAt": null, "startedAt": null,
            "settledAt": null, "issue": null, "changes": [],
            "files": [file("bun.lock"), file("src/a.ts"), file("src/b.ts")], "commits": 0,
            "here": [], "merged": [], "actions": [], "planId": null, "runnables": [],
            "launches": [], "resolveConflicts": { "task": null, "project": false },
            "allowEverything": { "task": false, "project": false },
        },
        "session": null, "attention": [], "items": [], "earlier": false, "reports": [],
    }))
    .expect("a head")
}

struct View {
    opened: Opened,
    changes: Changes,
    head: ThreadSnapshot,
}

fn view() -> View {
    let opened = opened();
    opened.calls.answer("GetTaskFindings", |_| {
        Ok(json!({
            "review": "review-1",
            "findings": [
                finding("one", "review-1", "nit", "src/b.ts"),
                finding("two", "review-1", "blocking", "README.md"),
            ],
        }))
    });
    opened
        .calls
        .answer("GetLineComments", |_| Ok(json!({ "comments": [] })));
    opened.calls.answer("GetFileDiff", |_| {
        Ok(serde_json::to_value(diff(false)).unwrap())
    });
    let composing = Composing::of(&Saved::in_memory(), &opened.scope);
    let comments = composing.comments.clone();
    let changes = Changes::new(opened.workspace.clone(), comments, "draft", &opened.scope);
    View {
        opened,
        changes,
        head: head(),
    }
}

impl View {
    /// Draws until what it reads is settled.
    fn draw(&self) {
        for _ in 0..4 {
            self.changes.look(&self.head);
            self.opened.runtime.run();
        }
        self.changes.look(&self.head);
    }

    fn read(&self) -> Vec<Value> {
        self.opened.calls.made_of("GetFileDiff")
    }
}

#[test]
fn reads_nothing_until_it_opens_then_the_first_file_that_was_written() {
    let view = view();
    view.draw();
    assert_eq!(view.read(), Vec::<Value>::new());
    view.changes.show(None);
    view.draw();
    assert_eq!(
        view.changes.selected(&view.head).as_deref(),
        Some("src/a.ts")
    );
    assert_eq!(view.read(), [json!({ "path": "src/a.ts", "taskId": "t1" })]);
    assert!(matches!(view.changes.reading(), Reading::Ready(diff) if Rc::strong_count(&diff) > 0));
}

/// The task's view alone shows it: no other part of the window is drawn again, in the midst of the dialog's opening.
#[test]
fn a_diff_read_tells_its_own_view_alone() {
    let view = view();
    view.changes.show(None);
    let (all, told) = (moved(), view.opened.told.get());
    view.draw();
    assert!(matches!(view.changes.reading(), Reading::Ready(_)));
    assert!(view.opened.told.get() > told, "its view is told");
    assert_eq!(moved(), all, "and no other");
}

#[test]
fn opened_on_a_review_it_goes_to_its_worst_finding_in_a_file_left_alone() {
    let view = view();
    view.changes.show_findings("item-1", None);
    view.draw();
    assert_eq!(view.changes.finding().as_deref(), Some("two"));
    assert_eq!(
        view.changes.selected(&view.head).as_deref(),
        Some("README.md")
    );
    assert_eq!(view.changes.untouched(), ["README.md"]);
    // Read whole, as the change says nothing of it.
    let read = json!({ "path": "README.md", "taskId": "t1", "untouched": true });
    assert_eq!(view.read(), [read]);
}

#[test]
fn a_comment_written_on_lines_waits_with_the_next_message() {
    let view = view();
    view.changes.show(None);
    let code = json!([{ "kind": "added", "text": "c" }]);
    view.changes.add(comment("new", 2, 2, code));
    let waiting = view.changes.waiting();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].0, 1);
    view.changes.edit(&waiting[0].1.id, "Why c?");
    assert_eq!(view.changes.waiting()[0].1.note, "Why c?");
    view.changes.remove(&waiting[0].1.id);
    assert_eq!(view.changes.gathered(), 0);
}

#[test]
fn a_comment_waiting_on_a_file_the_change_no_longer_has_opens_on_one_it_does() {
    let view = view();
    let head = head();
    view.changes.show_waiting(&head, "c1", "src/gone.ts");
    assert!(view.changes.is_open());
    assert_eq!(view.changes.comment().as_deref(), Some("c1"));
    let on = view.changes.selected(&head).expect("a file");
    assert!(head.task.files.iter().any(|file| file.path == on), "{on}");
    let last = &head.task.files.last().expect("a file").path;
    view.changes.show_waiting(&head, "c2", last);
    assert_eq!(view.changes.selected(&head).as_ref(), Some(last));
}
