#![cfg(feature = "wip-finder")]
//! What the finder lists (`tests/renderer/features/finder/finderEntries.test.ts`).

use althar_contract::{ChangeSummary, ProjectSummary, SearchDocument, ThreadSnapshot};
use althar_window::features::finder::entries::{Borrowed, Room, entries_for, with_task_actions};
use althar_window::features::finder::model::{Command, Context, ContextProject, Entry, Go};
use serde_json::{Value, json};

/// `Date.now()`, as the test has it.
const NOW: f64 = 1_790_000_000_000.0;

fn context() -> Context {
    Context {
        project: Some("p1".to_owned()),
        task: Some("t1".to_owned()),
        projects: vec![ContextProject {
            id: "p1".to_owned(),
            name: "Project".to_owned(),
        }],
        usage: Default::default(),
    }
}

/// `fixtures.project`.
fn project() -> ProjectSummary {
    serde_json::from_value(json!({
        "id": "p1", "name": "kestrel", "slug": "kestrel", "ink": "teal",
        "lastWorkAt": "2026-10-05T09:00:00.000Z", "repository": "/code/kestrel",
        "repositories": ["kestrel"], "worktrees": "/Users/me/Althar/kestrel", "tasks": 1, "running": 1,
        "yours": 0, "working": 1, "usageLimit": "move", "rotateAccounts": true, "onlyAccounts": null,
    }))
    .expect("a project")
}

/// `over` laid over `base`, a field at a time.
fn laid(mut base: Value, over: Value) -> Value {
    for (key, value) in over.as_object().expect("an object") {
        base[key] = value.clone();
    }
    base
}

/// `fixtures.change`: the default pull request, with `over` laid over it.
fn change(over: Value) -> ChangeSummary {
    let base = json!({
        "product": "github", "number": 12, "title": "Add a retry",
        "url": "https://github.com/kestrel/api/pull/12", "state": "open", "draft": true,
        "noun": "pull request", "short": "PR", "prefix": "#", "repository": "kestrel/api",
        "slug": null, "additions": 12, "deletions": 3, "changedFiles": 2, "head": "abc123",
        "checks": {
            "outcome": "failed", "passed": 1, "failed": 1, "running": 0, "total": 2,
            "failing": ["test"],
            "list": [
                { "name": "test", "state": "failed", "summary": "2 failed" },
                { "name": "lint", "state": "passed", "summary": null },
            ],
        },
        "listening": true, "localHead": null, "unpushed": 0, "diverged": null,
    });
    serde_json::from_value(laid(base, over)).expect("a change")
}

/// `fixtures.snapshot`: a running task of the kestrel project, with `task` laid over it and `attention` in place of
/// its own.
fn snapshot(task: Value, attention: Value) -> ThreadSnapshot {
    let base = json!({
        "threadId": "th1", "cursor": 10,
        "project": { "id": "p1", "name": "kestrel" },
        "host": { "product": "github", "name": "GitHub", "webUrl": "https://github.com", "connected": true },
        "task": {
            "id": "t1", "title": "Add a retry", "description": "", "request": null, "slug": "add-a-retry",
            "state": "active", "branch": "althar/add-a-retry", "worktree": "/w/kestrel", "baseRef": "main",
            "phase": "running", "waits": null, "queued": null, "steps": [], "lead": null, "step": null,
            "stepAt": null, "startedAt": null, "settledAt": null, "issue": null, "changes": [], "files": [],
            "commits": 0, "here": [], "merged": [], "actions": ["stop", "abandon"], "planId": null,
            "runnables": [], "launches": [],
            "resolveConflicts": { "task": null, "project": false },
            "allowEverything": { "task": false, "project": false },
        },
        "session": {
            "id": "s1", "agentId": "claude-code", "agentName": "Claude Code", "state": "active",
            "model": "opus", "account": null, "effort": "high", "models": ["opus", "sonnet"],
            "turnRunning": false, "turnStartedAt": null, "turnEndedAt": null, "held": true,
            "context": null, "background": [],
        },
        "attention": attention, "items": [], "earlier": false, "reports": [],
    });
    let mut whole = base;
    whole["task"] = laid(whole["task"].clone(), task);
    serde_json::from_value(whole).unwrap_or_else(|error| panic!("a snapshot: {error}"))
}

fn doc(over: Value) -> SearchDocument {
    let base = json!({
        "id": "task:t1", "kind": "task", "projectId": "p1", "taskId": "t1", "threadId": "th1",
        "itemId": null, "title": "Task", "body": "", "ref": "task", "url": null,
        "changedAt": "2026-09-29T12:00:00Z", "state": "running",
    });
    serde_json::from_value(laid(base, over)).expect("a document")
}

fn entries(
    documents: &[SearchDocument],
    projects: &[ProjectSummary],
    files: &[String],
    file_thread: Option<&str>,
) -> Vec<Entry> {
    entries_for(
        documents,
        projects,
        &context(),
        files,
        file_thread,
        &Borrowed::default(),
        NOW,
    )
}

fn one<'a>(entries: &'a [Entry], id: &str) -> &'a Entry {
    entries
        .iter()
        .find(|entry| entry.id == id)
        .unwrap_or_else(|| panic!("an entry {id}"))
}

fn merges(entry: &Entry) -> Vec<Go> {
    entry
        .acts
        .iter()
        .flatten()
        .filter(|act| matches!(act.go, Go::Merge { .. }))
        .map(|act| act.go.clone())
        .collect()
}

fn act_ids(entry: &Entry) -> Vec<&str> {
    entry
        .acts
        .iter()
        .flatten()
        .map(|act| act.id.as_str())
        .collect()
}

fn merge(task_id: &str, head: &str, url: &str) -> Go {
    Go::Merge {
        task_id: task_id.to_owned(),
        head: head.to_owned(),
        url: url.to_owned(),
    }
}

#[test]
fn uses_the_latest_task_snapshot_for_commands_and_merges_with_each_change_s_stable_url_and_head() {
    let listed = entries(
        &[
            doc(json!({})),
            doc(json!({ "id": "task:t2", "taskId": "t2" })),
        ],
        &[project()],
        &[],
        None,
    );
    // `withTaskActions(entries, undefined)` is `entries` itself.
    assert_eq!(with_task_actions(listed.clone(), None), listed);
    let pull = |number: u32, rest: Value| {
        change(laid(
            json!({ "url": format!("https://github.com/a/repo/pull/{number}"), "number": number }),
            rest,
        ))
    };
    let latest_task = json!({
        "id": "t1", "phase": "ready", "actions": ["resume"],
        "changes": [
            pull(1, json!({ "head": "first", "queued": false })),
            pull(2, json!({ "head": "second", "queued": false })),
            pull(3, json!({ "head": null })),
            pull(4, json!({ "head": "queued", "queued": true })),
            pull(5, json!({ "state": "closed", "head": "closed" })),
        ],
    });
    let latest = snapshot(latest_task.clone(), json!([]));
    let updated = with_task_actions(listed.clone(), Some(&latest));
    let task = one(&updated, "task:t1");
    assert_eq!(
        merges(task),
        [
            merge("t1", "first", "https://github.com/a/repo/pull/1"),
            merge("t1", "second", "https://github.com/a/repo/pull/2"),
        ]
    );
    assert!(act_ids(task).contains(&"resume"));
    assert!(!act_ids(task).contains(&"stop"));
    assert_eq!(one(&updated, "task:t2"), one(&listed, "task:t2"));
    let busy = with_task_actions(
        listed.clone(),
        Some(&snapshot(
            laid(
                latest_task.clone(),
                json!({ "phase": "running", "actions": [] }),
            ),
            json!([]),
        )),
    );
    assert!(merges(one(&busy, "task:t1")).is_empty());
    let mergeable = with_task_actions(
        listed.clone(),
        Some(&snapshot(
            laid(
                latest_task,
                json!({ "phase": "running", "mergeable": true }),
            ),
            json!([]),
        )),
    );
    assert_eq!(merges(one(&mergeable, "task:t1")).len(), 2);
}

#[test]
fn routes_notes_to_settings_project_conversations_to_their_exact_item_and_task_messages_to_their_thread_item()
 {
    let documents = [
        doc(json!({ "id": "note", "kind": "note", "taskId": null, "ref": "" })),
        doc(json!({
            "id": "conversation", "kind": "conversation", "taskId": null, "itemId": "project-message",
            "threadId": "coordinator",
        })),
        doc(json!({ "id": "said", "kind": "said", "itemId": "task-message" })),
        doc(json!({
            "id": "issue", "kind": "issue", "state": "In progress", "url": "https://linear.app/issue/1",
            "ref": "DEV-1",
        })),
        doc(json!({ "id": "pull", "kind": "pull", "state": "open", "ref": "#1" })),
    ];
    let listed = entries(&documents, &[], &["src/file.ts".to_owned()], Some("th1"));
    assert_eq!(
        one(&listed, "note").go,
        Go::Project {
            project: "p1".to_owned(),
            room: Some(Room::Settings.as_str().to_owned()),
            section: Some("notes".to_owned()),
            at: None,
            thread_id: None,
        }
    );
    assert_eq!(
        one(&listed, "conversation").go,
        Go::Project {
            project: "p1".to_owned(),
            room: Some(Room::Talk.as_str().to_owned()),
            section: None,
            at: Some("project-message".to_owned()),
            thread_id: Some("coordinator".to_owned()),
        }
    );
    assert_eq!(
        one(&listed, "said").go,
        Go::Task {
            slug: "th1".to_owned(),
            at: Some("task-message".to_owned()),
        }
    );
    let issue = one(&listed, "issue");
    assert_eq!(
        issue.stand.as_ref().map(|stand| stand.word.as_str()),
        Some("In progress")
    );
    assert_eq!(
        issue
            .acts
            .iter()
            .flatten()
            .find(|act| act.id == "host")
            .map(|act| &act.go),
        Some(&Go::External {
            url: "https://linear.app/issue/1".to_owned()
        })
    );
    let file = one(&listed, "file:th1:src/file.ts");
    assert_eq!(file.title, "file.ts");
    assert_eq!(
        file.go,
        Go::File {
            thread_id: "th1".to_owned(),
            path: "src/file.ts".to_owned(),
        }
    );
    assert_eq!(
        file.acts
            .iter()
            .flatten()
            .find(|act| act.id == "copy")
            .map(|act| &act.go),
        Some(&Go::Copy {
            text: "src/file.ts".to_owned()
        })
    );
}

#[test]
fn finds_a_task_by_all_linked_issue_and_pr_keys_while_keeping_unlinked_records_distinct() {
    let listed = entries(
        &[
            doc(json!({ "state": "stopped" })),
            doc(json!({ "id": "pull", "kind": "pull", "ref": "#11" })),
            doc(json!({ "id": "issue", "kind": "issue", "ref": "DEV-12", "state": "" })),
            doc(json!({
                "id": "unlinked", "kind": "issue", "taskId": null, "ref": "DEV-13", "state": "",
            })),
        ],
        &[project()],
        &[],
        None,
    );
    let task = one(&listed, "task:t1");
    assert_eq!(
        task.keys.as_deref(),
        Some(&["task".to_owned(), "#11".to_owned(), "DEV-12".to_owned()][..])
    );
    assert_eq!(
        task.facts.as_deref(),
        Some(&["#11".to_owned(), "DEV-12".to_owned()][..])
    );
    assert!(act_ids(task).contains(&"resume"));
    assert_eq!(one(&listed, "unlinked").stand, None);
    assert_eq!(
        one(&listed, "action:task:t1:resume").go,
        Go::Command {
            command: Command::Resume,
            task_id: Some("t1".to_owned()),
        }
    );
}

#[test]
fn exposes_permissions_by_their_attention_id_using_the_title_where_no_command_was_supplied() {
    let listed = entries(&[doc(json!({}))], &[project()], &[], None);
    let permission = json!({
        "id": "permission", "kind": "permission", "stuck": null, "title": "Use tool", "reason": "Asked",
        "command": null, "held": true, "createdAt": "2026-09-29T12:00:00Z",
    });
    let command = laid(
        permission.clone(),
        json!({ "id": "command", "command": "git status" }),
    );
    let updated = with_task_actions(
        listed,
        Some(&snapshot(json!({}), json!([permission, command]))),
    );
    let actions = one(&updated, "task:t1").acts.clone().unwrap_or_default();
    let allow = |id: &str| actions.iter().find(|act| act.id == id).cloned();
    let said = allow("allow:permission").expect("an allow");
    assert_eq!(said.title, "Allow Use tool");
    assert_eq!(
        said.go,
        Go::Allow {
            attention_id: "permission".to_owned()
        }
    );
    let said = allow("allow:command").expect("an allow");
    assert_eq!(said.title, "Allow git status");
    assert_eq!(
        said.go,
        Go::Allow {
            attention_id: "command".to_owned()
        }
    );
}
