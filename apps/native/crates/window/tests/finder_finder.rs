#![recursion_limit = "512"]
//! The search palette's model (`tests/renderer/features/finder/finder.test.tsx`, the cases that ask what is listed, which
//! row is picked and what Enter opens; the cases of `finderMotion.test.tsx` are the box's motion, which is the view's and
//! left out). The renderer's cases that stand a router up run the model alone: what Enter opens is [`Opens`], the page the
//! window goes to. Not here: the cases of a workspace on another computer (`connection`, the HTTPS pairing), which need
//! the workspace's own identity, and `links passages, issues and pull requests…`, which is `finder_finder_entries`.
mod support;

use std::rc::Rc;

use althar_client::CallPort as _;
use althar_client::Failed;
use althar_client::reads::Heard;
use althar_client::reads::touches::Touching;
use althar_contract::{ErrorCode, ErrorCodeNotFound};
use althar_window::features::finder::entries::Borrowed;
use althar_window::features::finder::finder::{
    FinderFrom, FinderModel, FinderOpen, Opens, Row, Shown,
};
use althar_window::features::finder::reveal_search::{reveal_search, take_for};
use althar_window::features::finder::worker::Ranker;
use althar_window::navigation::{At, Place};
use althar_window::shared::composer::drafts::{Drafts, draft_key};
use althar_window::state::Saved;
use serde_json::{Value, json};
use support::{Opened, opened};

/// `fixtures.project`, with the coordinator's thread.
fn project() -> Value {
    json!({
        "id": "p1", "name": "kestrel", "slug": "kestrel", "ink": "teal",
        "lastWorkAt": "2026-10-05T09:00:00.000Z", "repository": "/code/kestrel",
        "repositories": ["kestrel"], "worktrees": "/Users/me/Althar/kestrel", "tasks": 1, "running": 1,
        "yours": 0, "working": 1, "usageLimit": "move", "rotateAccounts": true, "onlyAccounts": null,
        "coordinatorThreadId": "co1",
    })
}

fn doc(over: Value) -> Value {
    let mut base = json!({
        "id": "task:t1", "kind": "task", "projectId": "p1", "threadId": "th1", "taskId": "t1", "itemId": null,
        "title": "Retry checkout deliveries", "body": "Use bounded retries", "ref": "retry-checkout", "url": null,
        "changedAt": "2026-11-13T00:00:00.000Z", "state": "running",
    });
    for (key, value) in over.as_object().expect("an object") {
        base[key] = value.clone();
    }
    base
}

fn documents() -> Vec<Value> {
    vec![
        doc(json!({})),
        doc(json!({
            "id": "task:t2", "taskId": "t2", "threadId": "th2", "title": "Compact the database",
            "ref": "compact-database", "state": "ready",
        })),
        doc(json!({
            "id": "note:n1", "kind": "note", "taskId": null, "threadId": "co1",
            "title": "Always merge main; never rebase a published branch.", "ref": "",
            "body": "Always merge main; never rebase a published branch.",
        })),
    ]
}

/// A running task of the kestrel project, its calls waiting on the person and its pull request ready to merge.
fn thread() -> Value {
    json!({
        "threadId": "th1", "cursor": 10,
        "project": { "id": "p1", "name": "kestrel" },
        "host": { "product": "github", "name": "GitHub", "webUrl": "https://github.com", "connected": true },
        "task": {
            "id": "t1", "title": "Retry checkout deliveries", "description": "", "request": null,
            "slug": "retry-checkout", "state": "active", "branch": "althar/add-a-retry", "worktree": "/w/kestrel",
            "baseRef": "main", "phase": "ready", "waits": null, "queued": null, "steps": [], "lead": null,
            "step": null, "stepAt": null, "startedAt": null, "settledAt": null, "issue": null,
            "changes": [{
                "product": "github", "number": 12, "title": "Add a retry",
                "url": "https://github.com/kestrel/api/pull/12", "state": "open", "draft": true,
                "noun": "pull request", "short": "PR", "prefix": "#", "repository": "kestrel/api", "slug": null,
                "additions": 12, "deletions": 3, "changedFiles": 2, "head": "abc123",
                "checks": { "outcome": "failed", "passed": 1, "failed": 1, "running": 0, "total": 2,
                    "failing": ["test"], "list": [] },
                "listening": true, "localHead": null, "unpushed": 0, "diverged": null,
            }],
            "files": [], "commits": 0, "here": [], "merged": [], "actions": ["stop", "resume"], "planId": null,
            "runnables": [], "launches": [],
            "resolveConflicts": { "task": null, "project": false },
            "allowEverything": { "task": false, "project": false },
        },
        "session": null,
        "attention": [{
            "id": "a1", "kind": "permission", "stuck": null, "title": "Read project logs",
            "reason": "The task asks for access.", "command": null, "createdAt": "2026-11-13T00:00:00.000Z",
        }],
        "items": [], "earlier": false, "reports": [],
    })
}

fn from(project_id: Option<&str>, thread: Option<&str>) -> FinderFrom {
    FinderFrom {
        project_id: project_id.map(str::to_owned),
        thread: thread.map(str::to_owned),
    }
}

struct Open {
    opened: Opened,
    model: FinderModel,
    saved: Saved,
    drafts: Drafts,
}

/// The palette opened in project p1 (or on the home, with `project` none), on a workspace that answers `documents`.
fn open_with(
    project_id: Option<&str>,
    thread_id: Option<&str>,
    setup: impl FnOnce(&Opened),
) -> Open {
    let opened = opened();
    opened.calls.answer("ListProjects", |_| {
        Ok(json!({ "cursor": 0, "projects": [project()] }))
    });
    opened.calls.answer("GetSearchDocuments", |_| {
        Ok(json!({ "documents": documents(), "next": null, "indexed": true }))
    });
    opened
        .calls
        .answer("GetSearchFiles", |_| Ok(json!({ "files": [] })));
    opened.calls.answer("GetThread", |_| Ok(thread()));
    setup(&opened);
    let saved = Saved::in_memory();
    let drafts = Drafts::new(&saved, &opened.scope);
    let model = FinderModel::new(
        opened.workspace.clone(),
        &saved,
        FinderOpen {
            from: from(project_id, thread_id),
            placing: false,
            remote: opened.calls.info().is_some(),
            dictation: false,
            borrowed: Borrowed::default(),
            now: Rc::new(|| 1_790_000_000_000.0),
            ranker: Ranker::Here,
            drafts: drafts.clone(),
        },
        &opened.scope,
    );
    Open {
        opened,
        model,
        saved,
        drafts,
    }
}

fn open() -> Open {
    open_with(Some("p1"), None, |_| {})
}

impl Open {
    /// Runs what was asked and ranked to the end.
    fn settle(&self) {
        for _ in 0..40 {
            self.opened.runtime.run();
            // The view draws as it is told the model changed, which follows what was read.
            self.model.refresh();
            self.opened.runtime.adjust(1);
        }
    }

    /// Types the words, as they are changed in the field, and waits for what they find.
    fn type_text(&self, text: &str) {
        self.model.type_text(text);
        self.settle();
    }

    /// Presses the row at `index`.
    fn pick(&self, index: usize) {
        self.model.pick(&self.rows()[index].key);
    }

    fn shown(&self) -> Shown {
        self.model.shown()
    }

    fn rows(&self) -> Vec<Row> {
        self.shown()
            .sections
            .into_iter()
            .flat_map(|section| section.rows)
            .collect()
    }

    fn row(&self, label: &str) -> Option<Row> {
        self.rows()
            .into_iter()
            .find(|row| row.label.contains(label))
    }

    fn selected(&self) -> Option<Row> {
        self.rows().into_iter().find(|row| row.selected)
    }
}

#[test]
fn waits_until_the_palette_opens_to_read_search_opens_a_result_and_closes_on_escape() {
    let finder = open_with(Some("p1"), None, |_| {});
    finder.settle();
    // Nothing typed: the workspace is asked for nothing of it but what is there.
    let first = finder.opened.calls.made_of("GetSearchDocuments");
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["search"], json!({ "text": "" }));
    finder.type_text("retry");
    assert!(finder.row("Retry checkout deliveries").is_some());
    let last = finder.opened.calls.made_of("GetSearchDocuments").pop();
    assert_eq!(last.expect("asked")["search"], json!({ "text": "retry" }));
    assert!(finder.opened.calls.made_of("SearchTasks").is_empty());
    finder.model.escape();
    assert!(finder.model.closed());
    finder.model.reopen(from(Some("p1"), None));
    finder.type_text("retry");
    assert!(finder.row("Retry checkout deliveries").is_some());
    finder.model.enter();
    assert_eq!(
        finder.model.take_opens(),
        [Opens::Task {
            thread_id: "th1".to_owned(),
            reveal: None
        }]
    );
    assert!(finder.model.closed());
}

#[test]
fn says_which_task_is_chosen_for_the_window_to_read_ahead_and_none_of_what_opens_no_task() {
    let finder = open();
    finder.type_text("retry");
    assert_eq!(finder.model.chosen_task().as_deref(), Some("th1"));
    // The window reads it, and not the box, which knows nothing of how long it stays chosen.
    assert!(finder.opened.calls.made_of("GetThread").is_empty());
    // Its actions listed, what is chosen is one of them.
    finder.model.actions();
    finder.settle();
    assert_eq!(finder.model.chosen_task(), None);
    finder.model.escape();
    finder.type_text("compact");
    assert_eq!(finder.model.chosen_task().as_deref(), Some("th2"));
    finder.type_text("!rebase");
    assert_eq!(finder.model.chosen_task(), None);
    finder.type_text("");
    finder.type_text("retry");
    finder.model.enter();
    assert_eq!(finder.model.chosen_task(), None);
}

#[test]
fn narrows_once_by_a_prefix_the_field_still_holds_as_the_next_letters_come() {
    let finder = open();
    finder.settle();
    // Typed faster than the box is drawn: the field says the prefix still.
    finder.type_text("!");
    finder.type_text("!re");
    finder.type_text("!rebase");
    let shown = finder.shown();
    assert_eq!(shown.chip.as_ref().expect("a chip").text, "Notes");
    assert_eq!(shown.field, "rebase");
    assert!(finder.row("Always merge main").is_some());
}

#[test]
fn uses_prefixes_backs_out_of_actions_and_puts_a_question_in_the_coordinator_draft() {
    let finder = open();
    finder.settle();
    finder.type_text("!rebase");
    assert_eq!(finder.shown().chip.expect("a chip").text, "Notes");
    assert!(finder.row("Always merge main").is_some());
    finder.model.right(true);
    finder.settle();
    assert!(finder.row("Copy").is_some());
    finder.model.escape();
    finder.model.escape();
    finder.type_text("");
    finder.type_text("why merge main?");
    finder.model.tab();
    assert!(finder.shown().placeholder.contains("Ask"));
    finder.settle();
    finder.model.enter();
    assert_eq!(
        finder.drafts.text(&draft_key::coordinator("p1")),
        "why merge main?"
    );
    assert!(matches!(
        finder.model.take_opens().as_slice(),
        [Opens::Project { project_id, .. }] if project_id == "p1"
    ));
}

#[test]
fn asks_the_workspace_for_related_passages_when_the_palette_switches_to_a_question() {
    let pull = doc(json!({
        "id": "link:pull", "kind": "pull", "title": "Keep checkout receipts", "ref": "845",
        "url": "https://example.com/pull/845",
    }));
    let finder = open_with(Some("p1"), None, |opened| {
        opened.calls.answer("GetSearchDocuments", move |payload| {
            let search = &payload["search"];
            let found =
                search["matchAny"] == json!(true) && search["text"] == json!("receipts #845");
            Ok(json!({
                "documents": if found { vec![pull.clone()] } else { Vec::new() },
                "next": null, "indexed": true,
            }))
        });
    });
    finder.settle();
    finder.type_text("Where are the receipts for #845?");
    finder.model.tab();
    finder.settle();
    assert!(finder.shown().placeholder.contains("Ask"));
    assert!(finder.row("Keep checkout receipts").is_some());
    let last = finder.opened.calls.made_of("GetSearchDocuments").pop();
    assert_eq!(
        last.expect("asked")["search"],
        json!({
            "text": "receipts #845", "kinds": ["said", "note", "issue", "pull", "task"], "matchAny": true,
        })
    );
}

#[test]
fn chooses_the_top_hit_once_the_results_show_not_a_row_of_the_list_typed_over() {
    let finder = open();
    finder.settle();
    finder.model.type_text("database");
    // While ranking: the words' own rows stand in, and the choice may rest on one.
    finder.opened.runtime.run();
    assert!(finder.row("Start a task").is_some() || finder.row("database").is_some());
    finder.settle();
    let top = finder.selected().expect("a row");
    assert!(top.label.contains("Compact the database"));
    assert!(top.top);
    finder.model.right(true);
    finder.settle();
    assert!(finder.row("Copy").is_some());
}

#[test]
fn lists_the_top_hits_actions_when_the_right_arrow_is_pressed_while_ranking_once_it_settles() {
    let finder = open();
    finder.settle();
    finder.model.type_text("database");
    // The words are not ranked yet: → waits for them.
    finder.model.right(true);
    assert!(!finder.shown().acting);
    finder.settle();
    assert!(finder.shown().acting);
    assert!(finder.row("Copy").is_some());
}

#[test]
fn is_chosen_by_a_pointer_that_moves_not_by_one_at_rest_under_a_list_that_redraws() {
    let finder = open();
    finder.settle();
    finder.type_text("database");
    let top = finder.selected().expect("a row");
    assert!(top.label.contains("Compact the database"));
    let rows = finder.rows();
    let ask = rows
        .iter()
        .position(|row| row.label.contains("Ask the coordinator"))
        .expect("an ask row");
    // A pointer at rest tells nothing; the view tells only a pointer that moved.
    assert!(
        finder
            .selected()
            .expect("a row")
            .label
            .contains("Compact the database")
    );
    finder.model.hover(ask);
    assert_eq!(finder.selected().expect("a row").key, rows[ask].key);
}

#[test]
fn keeps_results_visible_and_ignores_late_replies_to_older_words() {
    let finder = open();
    finder.settle();
    finder.type_text("retry");
    assert!(finder.row("Retry checkout deliveries").is_some());
    // Cleared and typed over, not yet ranked: what shows stays.
    finder.model.type_text("");
    finder.model.type_text("database");
    assert!(finder.row("Retry checkout deliveries").is_some());
    finder.settle();
    assert!(finder.row("Compact the database").is_some());
    assert!(finder.row("Retry checkout deliveries").is_none());
}

/// The words go on narrowing what was read last while the workspace reads for them, so the list never empties between one
/// letter and the next, and nothing old is opened.
#[test]
fn what_was_read_last_is_searched_until_what_is_for_the_words_is_read() {
    let finder = open();
    finder.settle();
    finder.type_text("retr");
    finder.opened.calls.hold("GetSearchDocuments");
    finder.type_text("retry");
    assert!(finder.row("Retry checkout deliveries").is_some());
    finder.model.enter();
    finder.settle();
    assert!(finder.model.take_opens().is_empty());
    finder.type_text("database");
    assert!(finder.row("Compact the database").is_some());
    assert!(finder.row("Retry checkout deliveries").is_none());
    while finder.opened.calls.let_go("GetSearchDocuments") {}
    finder.settle();
    assert!(finder.row("Compact the database").is_some());
}

/// The palette in a thread, its row `retry checkout` chosen, and its actions listed.
fn actions() -> Open {
    actions_with(|_| {})
}

/// [`actions`], on a workspace `setup` says more of.
fn actions_with(setup: impl FnOnce(&Opened)) -> Open {
    let finder = open_with(Some("p1"), Some("th1"), |opened| {
        setup(opened);
        opened.calls.accept("Answer");
        opened.calls.accept("Merge");
        opened.calls.accept("StopTask");
        opened.calls.accept("ResumeTask");
    });
    finder.settle();
    finder.type_text("retry checkout");
    assert!(finder.row("Retry checkout deliveries").is_some());
    finder.model.right(true);
    finder.settle();
    finder
}

#[test]
fn offers_the_task_actions_of_the_selected_task() {
    let finder = actions();
    for name in [
        "Allow Read project logs",
        "Merge #12",
        "Stop task",
        "Resume task",
    ] {
        assert!(finder.row(name).is_some(), "{name}");
    }
}

/// A paired window's connection to a workspace that has every call and lets it make `calls`.
fn paired(calls: &[&str]) -> althar_contract::ConnectionInfo {
    let every: Vec<&str> = (althar_contract::generated::calls::CALLS.iter())
        .map(|rules| rules.tag)
        .collect();
    serde_json::from_value(json!({
        "apiVersion": 2,
        "appVersion": "1.0.0",
        "calls": calls,
        "has": every,
        "hostDeviceId": format!("dev_{}", "2".repeat(32)),
        "identity": {
            "actorId": "person_1",
            "deviceId": format!("dev_{}", "3".repeat(32)),
            "role": "paired_device",
            "workspaceId": format!("home_{}", "1".repeat(32)),
        },
        "positions": { "logs": [], "workspaceId": format!("home_{}", "1".repeat(32)) },
    }))
    .expect("a connection's information")
}

#[test]
fn offers_a_paired_window_only_what_its_connection_may_do_and_allow_by_a_security_key() {
    let calls = [
        "ListProjects",
        "GetSearchDocuments",
        "GetSearchFiles",
        "GetThread",
        "StopTask",
    ];
    let offered = |finder: &Open| {
        [
            "Allow Read project logs",
            "Merge #12",
            "Stop task",
            "Resume task",
        ]
        .map(|name| finder.row(name).is_some())
    };
    let less = actions_with(|opened| opened.calls.connected(paired(&calls)));
    // Stop and Resume are offered whatever it may do, as in Electron's.
    assert_eq!(offered(&less), [false, false, true, true]);
    // One paired over HTTPS takes a permission's answer once the person confirms it, though its calls don't list it.
    let keyed = actions_with(|opened| {
        opened.calls.connected(paired(&calls));
        (opened.calls).answered_by(Rc::new(|_| Box::pin(async { Ok(()) })));
    });
    assert_eq!(offered(&keyed), [true, false, true, true]);
}

#[test]
fn runs_the_chosen_local_task_action_for_the_selected_task() {
    for (name, call, payload) in [
        (
            "Allow Read project logs",
            "Answer",
            json!({ "attentionId": "a1", "decision": "allow" }),
        ),
        (
            "Merge #12",
            "Merge",
            json!({ "taskId": "t1", "head": "abc123", "url": "https://github.com/kestrel/api/pull/12" }),
        ),
        ("Stop task", "StopTask", json!({ "taskId": "t1" })),
        ("Resume task", "ResumeTask", json!({ "taskId": "t1" })),
    ] {
        let finder = actions();
        let at = finder
            .rows()
            .iter()
            .position(|row| row.label.contains(name))
            .expect(name);
        finder.pick(at);
        finder.settle();
        let made = finder.opened.calls.made_of(call);
        assert_eq!(made.len(), 1, "{name}");
        for (key, value) in payload.as_object().expect("an object") {
            assert_eq!(&made[0][key], value, "{name}");
        }
    }
}

#[test]
fn keeps_a_failed_action_visible_after_search_closes_and_retries_on_request() {
    let finder = actions();
    finder.opened.calls.refuse(
        "StopTask",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let at = finder
        .rows()
        .iter()
        .position(|row| row.label.contains("Stop task"))
        .expect("an action");
    finder.pick(at);
    finder.settle();
    assert!(finder.model.closed());
    let notice = finder.model.notice().expect("a notice");
    assert!(!notice.is_empty());
    assert_eq!(finder.opened.calls.made_of("StopTask").len(), 1);
    finder.opened.calls.accept("StopTask");
    finder.model.retry_notice();
    finder.settle();
    assert_eq!(finder.opened.calls.made_of("StopTask").len(), 2);
    assert_eq!(finder.model.notice(), None);
}

/// Its Try again runs what failed, whatever was chosen from the finder since (`retry: () => run(go, entry)`).
#[test]
fn retries_the_action_that_failed_not_the_last_one_chosen() {
    let finder = actions();
    let pick = |name: &str| {
        let at = (finder.rows().iter())
            .position(|row| row.label.contains(name))
            .expect(name);
        finder.pick(at);
        finder.settle();
    };
    finder.opened.calls.hold("StopTask");
    pick("Stop task");
    // Opened again before the workspace has answered, and something else chosen.
    finder.model.reopen(from(Some("p1"), Some("th1")));
    finder.settle();
    finder.type_text("retry checkout");
    finder.model.right(true);
    finder.settle();
    pick("Resume task");
    assert!(finder.opened.calls.lose("StopTask"));
    finder.settle();
    assert!(finder.model.notice().is_some());
    finder.opened.calls.accept("StopTask");
    finder.model.retry_notice();
    finder.settle();
    assert_eq!(finder.opened.calls.made_of("StopTask").len(), 2);
    assert_eq!(finder.opened.calls.made_of("ResumeTask").len(), 1);
}

#[test]
fn opens_a_matching_local_file() {
    let finder = open_with(Some("p1"), None, |opened| {
        opened.calls.answer("GetSearchFiles", |_| {
            Ok(json!({ "files": ["src/worker-example.ts"] }))
        });
    });
    finder.settle();
    finder.type_text("worker-example");
    let at = finder
        .rows()
        .iter()
        .position(|row| row.label.contains("worker-example.ts"))
        .expect("a file");
    finder.pick(at);
    assert_eq!(
        finder.model.take_opens(),
        [Opens::File {
            thread_id: "co1".to_owned(),
            path: "src/worker-example.ts".to_owned()
        }]
    );
}

#[test]
fn recovers_retrieved_file_names_after_a_failed_read_and_allows_dismissing_an_editor_refusal() {
    let finder = open_with(Some("p1"), None, |opened| {
        opened.calls.refuse(
            "GetSearchFiles",
            ErrorCode::NotFound(ErrorCodeNotFound::default()),
        );
    });
    finder.settle();
    let status = finder.shown().status.expect("a status");
    assert!(status.retry);
    assert!(status.text.contains("File names could not be read"));
    finder.opened.calls.answer("GetSearchFiles", |_| {
        Ok(json!({ "files": ["src/worker-example.ts"] }))
    });
    finder.model.read_again();
    finder.settle();
    finder.type_text("worker-example");
    let at = finder
        .rows()
        .iter()
        .position(|row| row.label.contains("worker-example.ts"))
        .expect("a file");
    finder.pick(at);
    assert_eq!(finder.model.take_opens().len(), 1);
    // The window could not open it in an editor.
    let chosen = finder.model.chosen();
    finder.model.fail(chosen, "The file could not be opened.");
    assert_eq!(
        finder.model.notice().as_deref(),
        Some("The file could not be opened.")
    );
    finder.model.dismiss_notice();
    assert_eq!(finder.model.notice(), None);
}

#[test]
fn navigates_to_a_saved_project_note_even_when_recent_search_storage_contains_old_entries() {
    let finder = open();
    finder.saved.set(
        "althar.search.uses",
        json!({
            "note:n1": { "n": 2, "at": 1 }, "oldNull": null, "oldString": "note",
            "oldCount": { "n": "two", "at": 1 }, "oldNegative": { "n": -1, "at": 1 },
            "oldDate": { "n": 1, "at": "yesterday" },
        })
        .to_string(),
    );
    finder.settle();
    finder.type_text("!rebase");
    let at = finder
        .rows()
        .iter()
        .position(|row| row.label.contains("Always merge main"))
        .expect("a note");
    finder.pick(at);
    assert!(finder.model.closed());
    assert!(matches!(
        finder.model.take_opens().as_slice(),
        [Opens::Project { project_id, .. }] if project_id == "p1"
    ));
    let used: Value = finder.saved.get_json("althar.search.uses").expect("kept");
    assert_eq!(used["note:n1"]["n"], json!(3.0));
    assert!(used.as_object().expect("an object").len() == 1);
}

#[test]
fn refreshes_an_older_workspaces_catalog_after_a_failed_read() {
    let pages = documents();
    let finder = open_with(Some("p1"), None, |opened| {
        let (first, rest) = (pages[0].clone(), pages[1..].to_vec());
        opened.calls.answer(
            "GetSearchDocuments",
            move |payload| match payload["after"].as_str() {
                None => Ok(json!({ "documents": [first.clone()], "next": "second" })),
                Some(_) => Ok(json!({ "documents": rest.clone(), "next": null })),
            },
        );
    });
    finder.settle();
    finder.type_text("compact");
    assert!(finder.row("Compact the database").is_some());
    let asked = finder.opened.calls.made_of("GetSearchDocuments");
    assert!(asked.iter().any(|one| one["after"] == json!("second")));
}

#[test]
fn finds_project_names_and_returns_all_home_search_results_from_home() {
    let finder = open_with(None, None, |_| {});
    finder.settle();
    finder.type_text(">kestrel");
    let at = finder
        .rows()
        .iter()
        .position(|row| row.label.to_lowercase().starts_with("kestrel"))
        .expect("a project");
    finder.pick(at);
    assert!(matches!(
        finder.model.take_opens().as_slice(),
        [Opens::Project { project_id, .. }] if project_id == "p1"
    ));
    finder.model.reopen(from(Some("p1"), None));
    finder.settle();
    finder.type_text(">home");
    let at = finder
        .rows()
        .iter()
        .position(|row| row.label.starts_with("Home"))
        .expect("home");
    finder.pick(at);
    assert_eq!(finder.model.take_opens(), [Opens::Home]);
}

/// A failed call, as the workspace answers it.
#[allow(dead_code)]
fn failed() -> Option<Failed> {
    None
}

#[test]
fn opens_again_where_the_person_is_now() {
    let finder = open_with(Some("p1"), None, |opened| {
        opened.calls.answer("ListProjects", |_| {
            let mut other = project();
            other["id"] = json!("p2");
            other["name"] = json!("heron");
            Ok(json!({ "cursor": 0, "projects": [project(), other] }))
        });
    });
    finder.settle();
    finder.model.escape();
    finder.model.reopen(from(Some("p2"), None));
    finder.settle();
    finder.type_text("why is it slow?");
    finder.model.tab();
    finder.settle();
    finder.model.enter();
    assert_eq!(finder.drafts.text(&draft_key::coordinator("p1")), "");
    assert_eq!(
        finder.drafts.text(&draft_key::coordinator("p2")),
        "why is it slow?"
    );
}

#[test]
fn a_page_opens_on_the_room_and_section_it_names_and_shows_the_item_found() {
    let project = Opens::Project {
        project_id: "p1".into(),
        room: Some("settings".into()),
        section: Some("rules".into()),
        reveal: Some(("co1".into(), "i7".into())),
    };
    let Some(At::Project { project_id, search }) = project.place().map(|place| place.at) else {
        panic!("a project's page");
    };
    assert_eq!(project_id, "p1");
    assert_eq!(search.room.as_deref(), Some("settings"));
    assert_eq!(search.section.as_deref(), Some("rules"));
    assert_eq!(project.reveals(), Some(("co1", "i7")));
    let task = Opens::Task {
        thread_id: "th1".into(),
        reveal: Some("i3".into()),
    };
    assert_eq!(task.place(), Some(Place::thread("th1")));
    assert_eq!(task.reveals(), Some(("th1", "i3")));
    // Kept until its own thread shows, and shown once.
    reveal_search("th1", "i3");
    assert_eq!(take_for("th2"), None);
    assert_eq!(take_for("th1").as_deref(), Some("i3"));
    assert_eq!(take_for("th1"), None);
}

#[test]
fn reads_what_it_finds_again_a_second_after_the_work_changes_while_it_is_open() {
    let finder = open_with(Some("p1"), None, |_| {});
    finder.settle();
    let asked = || finder.opened.calls.made_of("GetSearchDocuments").len();
    let heard = |kind: &str| {
        let touching = Touching::new(kind, "t1", Some("th1"), Some("p1"));
        (finder.opened.workspace.feed()).heard(&Heard::changed(touching));
    };
    let first = asked();
    // Several at once are one read, a second after the first; what nothing is found by, none.
    heard("node");
    heard("task");
    heard("thread_item");
    finder.opened.runtime.adjust(900);
    finder.settle();
    assert_eq!(asked(), first);
    finder.opened.runtime.adjust(200);
    finder.settle();
    assert_eq!(asked(), first + 1);
    // Closed, it reads nothing.
    finder.model.escape();
    heard("task");
    finder.opened.runtime.adjust(1_500);
    finder.settle();
    assert_eq!(asked(), first + 1);
}
