//! What a task made, as its Outputs face reads it (`outputs.test.tsx`'s cases of what is read; its cards as they are drawn
//! are the view's): which pull requests show, whose files are whose, what merging here conflicts in, what Merge when
//! checks pass counts, and accepting several in turn.

mod support;

use std::rc::Rc;

use althar_client::reads::keys;
use althar_contract::{
    ChangeSummary, ChangedFile, ErrorCode, ErrorCodeNotFound, TaskRepositoryHere, ThreadSnapshot,
};
use althar_window::data::merges::MergeStanding;
use althar_window::features::task::outputs::{
    Accept, Outputs, called_off, conflicts_of, files_in, host_of_page, latest_of, route_of,
    waited_checks_of,
};
use althar_window::shared::conversation::{Conversation, ConversationOf};
use serde_json::{Value, json};
use support::{Opened, opened};

fn lay(mut base: Value, over: Value) -> Value {
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn change_json(number: u32, repository: &str, over: Value) -> Value {
    lay(
        json!({
            "additions": 1, "changedFiles": 1, "checks": null, "deletions": 0, "draft": false,
            "head": format!("h{number}"), "listening": true, "localHead": format!("h{number}"),
            "noun": "pull request", "number": number, "prefix": "#", "product": "github",
            "repository": repository, "short": "PR", "slug": null, "state": "open", "title": "Add a retry",
            "unpushed": 0, "url": format!("https://github.com/{repository}/pull/{number}"), "diverged": null,
        }),
        over,
    )
}

fn change(number: u32, repository: &str, over: Value) -> ChangeSummary {
    serde_json::from_value(change_json(number, repository, over))
        .unwrap_or_else(|failed| panic!("a pull request: {failed}"))
}

fn numbers(changes: &[&ChangeSummary]) -> Vec<f64> {
    changes.iter().map(|one| one.number.get()).collect()
}

#[test]
fn shows_each_repositorys_open_pull_request_else_its_newest_and_the_others_before_them() {
    let changes = [
        change(1, "kestrel/web", json!({ "state": "merged" })),
        change(2, "kestrel/api", json!({ "state": "closed" })),
        change(3, "kestrel/web", json!({})),
        change(4, "kestrel/api", json!({ "state": "merged" })),
    ];
    let (latest, earlier) = latest_of(&changes);
    assert_eq!(numbers(&latest), [3., 4.]);
    assert_eq!(numbers(&earlier), [2., 1.]);
}

#[test]
fn a_repositorys_files_are_those_in_its_folder_where_there_are_several() {
    let files: Vec<ChangedFile> = ["web/src/a.ts", "website/b.ts", "api/c.ts"]
        .into_iter()
        .map(|path| {
            serde_json::from_value(json!({
                "path": path, "add": 1, "del": 0, "binary": false, "status": "modified", "uncommitted": false,
            }))
            .unwrap()
        })
        .collect();
    let paths = |of: Vec<&ChangedFile>| of.iter().map(|one| one.path.clone()).collect::<Vec<_>>();
    assert_eq!(paths(files_in(&files, "web", true)), ["web/src/a.ts"]);
    assert_eq!(files_in(&files, "web", false).len(), 3);
}

#[test]
fn says_which_repository_a_merge_here_conflicts_in() {
    let here: Vec<TaskRepositoryHere> = serde_json::from_value(json!([
        { "branch": "main", "head": "a", "name": "web", "repository": "web" },
        { "branch": "trunk", "head": "b", "name": "api", "repository": "api" },
    ]))
    .unwrap();
    let both = conflicts_of("web: README.md; api: a.ts, b.ts", &here);
    assert_eq!(both[0].name.as_deref(), Some("web"));
    assert_eq!(both[1].branch, "trunk");
    assert_eq!(both[1].files, "a.ts, b.ts");
    let alone = conflicts_of("README.md", &here[..1]);
    assert_eq!(alone[0].name, None);
    assert_eq!(alone[0].branch, "main");
}

fn checks(list: Value, outcome: &str) -> Value {
    json!({
        "failed": 0, "failing": [], "list": list, "outcome": outcome, "passed": 0, "running": 0, "total": 2,
    })
}

#[test]
fn counts_the_checks_a_merge_waits_on_as_the_host_counts_them() {
    let list = json!([
        { "name": "build", "state": "passed" },
        { "name": "build", "state": "running" },
        { "name": "lint", "state": "failed" },
    ]);
    let need = |required: Value| {
        lay(
            json!({ "kind": "checks", "state": "waiting", "have": 0, "need": 3 }),
            required,
        )
    };
    let named = change(
        1,
        "kestrel/web",
        json!({
            "checks": checks(list.clone(), "running"),
            "needs": [need(json!({ "required": ["build", "lint", "deploy"] }))],
        }),
    );
    let waited = waited_checks_of(&named);
    assert_eq!(
        waited.checks,
        [
            ("build".to_owned(), "running"),
            ("lint".to_owned(), "failed"),
            ("deploy".to_owned(), "queued"),
        ]
    );
    assert_eq!(waited.need, Some(3.));
    // Not named, a tick for each run; not said at all, nothing counted.
    let runs = change(
        1,
        "kestrel/web",
        json!({ "checks": checks(list, "running"), "needs": [need(json!({}))] }),
    );
    assert_eq!(waited_checks_of(&runs).checks.len(), 3);
    assert_eq!(
        waited_checks_of(&change(1, "kestrel/web", json!({}))).need,
        None
    );
}

#[test]
fn names_the_host_of_a_new_pull_requests_page() {
    let ours = Some(("https://git.kestrel.dev", "Kestrel Git"));
    assert_eq!(
        host_of_page("https://git.kestrel.dev/a/b/compare", ours).as_deref(),
        Some("Kestrel Git")
    );
    assert_eq!(
        host_of_page("https://gitlab.kestrel.dev/a/b", None).as_deref(),
        Some("GitLab")
    );
    assert_eq!(
        host_of_page("https://github.com/a/b", None).as_deref(),
        Some("GitHub")
    );
    assert_eq!(host_of_page("https://notgithub.com/a/b", None), None);
}

fn snapshot(task: Value) -> ThreadSnapshot {
    let base = json!({
        "id": "t1", "title": "Add a retry", "description": "", "request": null,
        "slug": "add-a-retry", "state": "active", "branch": "althar/add-a-retry",
        "worktree": "/w/kestrel", "baseRef": "main", "phase": "ready", "waits": null,
        "queued": null, "steps": [], "lead": null, "step": null, "stepAt": null,
        "startedAt": null, "settledAt": null, "issue": null, "changes": [], "files": [],
        "commits": 0, "here": [], "merged": [], "actions": ["stop", "abandon"],
        "planId": null, "runnables": [], "launches": [],
        "resolveConflicts": { "task": null, "project": false },
        "allowEverything": { "task": false, "project": false },
    });
    serde_json::from_value(json!({
        "threadId": "th1", "cursor": 10,
        "project": { "id": "p1", "name": "kestrel" },
        "host": { "product": "github", "name": "GitHub", "webUrl": "https://github.com", "connected": true },
        "task": lay(base, task),
        "session": null, "attention": [], "items": [], "earlier": false, "reports": [],
    }))
    .unwrap_or_else(|failed| panic!("a thread: {failed}"))
}

#[test]
fn a_ship_called_off_at_its_merge_shows_no_more_and_its_route_falls_back_on_its_ending() {
    let ship = |far: &str| {
        Some(
            serde_json::from_value(
                json!({ "at": "merge", "route": { "review": true, "far": far } }),
            )
            .unwrap(),
        )
    };
    assert!(called_off(ship("ready").as_ref()));
    assert!(!called_off(ship("merge").as_ref()));
    let own = route_of(&snapshot(json!({ "end": "ready" })).task);
    assert_eq!(own.route.far.as_str(), "ready");
    assert!(!own.reviewable);
}

struct View {
    opened: Opened,
    outputs: Outputs,
    conversation: Conversation<ThreadSnapshot>,
}

/// A task of two repositories, a pull request in each, its head `both`.
fn view() -> (View, ThreadSnapshot) {
    let both = snapshot(json!({
        "changes": [change_json(1, "kestrel/web", json!({})), change_json(2, "kestrel/api", json!({}))],
    }));
    let opened = opened();
    let conversation = Conversation::new(
        opened.workspace.clone(),
        ConversationOf {
            head: keys::thread("th1"),
            thread_id: Some("th1".to_owned()),
            pick_starts: true,
        },
        &opened.scope,
        false,
    );
    let outputs = Outputs::new(
        opened.workspace.clone(),
        "th1",
        conversation.clone(),
        &opened.scope,
    );
    let view = View {
        opened,
        outputs,
        conversation,
    };
    view.head_is(both.clone());
    (view, both)
}

impl View {
    fn head_is(&self, head: ThreadSnapshot) {
        self.opened
            .workspace
            .reads()
            .set::<ThreadSnapshot>(&keys::thread("th1").key, move |_| Some(head));
    }

    fn accept(&self, head: &ThreadSnapshot) {
        self.outputs.accept(
            head.task
                .changes
                .iter()
                .map(|one| Accept {
                    head: one.head.clone().unwrap(),
                    url: one.url.clone(),
                    bypass_queue: false,
                })
                .collect(),
        );
    }

    fn standing(&self, head: &ThreadSnapshot, at: usize) -> Option<MergeStanding> {
        self.outputs
            .standing(&head.task, &head.task.changes[at].url)
    }

    fn merged(&self) -> Vec<Value> {
        self.opened.calls.made_of("Merge")
    }
}

#[test]
fn accepts_several_in_turn_the_next_once_the_one_before_has_landed() {
    let (view, both) = view();
    let mut landed = both.clone();
    landed.task.changes[0].state = althar_contract::ChangeSummaryState::Merged;
    let answered = Rc::new(serde_json::to_value(&landed).unwrap());
    view.opened.calls.accept("Merge");
    view.opened
        .calls
        .answer("GetThread", move |_| Ok((*answered).clone()));
    view.accept(&both);
    // From the press: the first merging, and the one after it waiting for it, not the person's to merge meanwhile.
    assert_eq!(view.standing(&both, 0), Some(MergeStanding::Merging));
    assert_eq!(view.standing(&both, 1), None);
    assert!(view.outputs.awaits(&both.task, &both.task.changes[1].url));
    view.opened.runtime.run();
    let made = view.merged();
    assert_eq!(made.len(), 2);
    assert_eq!(made[0]["head"], "h1");
    assert_eq!(made[1]["head"], "h2");
    assert!(!view.outputs.awaits(&both.task, &both.task.changes[1].url));
}

#[test]
fn a_merge_refused_says_whose_it_was_and_leaves_the_rest() {
    let (view, both) = view();
    view.opened
        .calls
        .refuse("Merge", ErrorCode::NotFound(ErrorCodeNotFound::default()));
    view.accept(&both);
    view.opened.runtime.run();
    assert_eq!(view.merged().len(), 1);
    assert_eq!(
        view.outputs.merge_refused().as_deref(),
        Some(both.task.changes[0].url.as_str())
    );
    assert!(view.conversation.error().is_some());
    assert_eq!(view.outputs.merging(&both.task.changes), None);
    assert!(!view.outputs.awaits(&both.task, &both.task.changes[1].url));
}

/// Ship's Make this my default: said of the route chosen, once the settings that keep it are read.
#[test]
fn makes_the_route_chosen_the_one_the_persons_ships_go() {
    let (view, _) = view();
    let merged = json!({ "far": "merge", "review": true });
    let route: althar_contract::ShipRoute = serde_json::from_value(merged.clone()).unwrap();
    assert_eq!(view.outputs.default_route(), None, "not read yet");
    let settings = serde_json::from_value(json!({
        "agentsAtOnce": { "count": 6, "own": null, "machine": { "count": 6, "memory": 32, "cores": 10 } },
        "automationsPaused": false,
        "coAuthor": { "on": true, "line": "Co-authored-by: Althar <ai@althar.ai>" },
        "folderWait": "week",
        "newProjects": {
            "accountStrategy": "most_room", "afterMergeReview": "major", "end": "draft", "moveIssues": true,
            "postScreenshots": false, "pushCommits": true, "resolveConflicts": true, "rotateAccounts": true,
            "usageLimit": "move",
        },
        "plansAndReviews": { "countdown": 25, "rounds": 3, "roundsOut": "settled" },
        "postTeamReviews": false,
        "reviewSeal": { "on": true, "style": "ring" },
    }))
    .unwrap();
    view.opened
        .workspace
        .reads()
        .set::<althar_contract::AppSettings>(&keys::settings().key, move |_| Some(settings));
    assert_eq!(view.outputs.default_route(), Some(None), "each task's own");
    view.opened.calls.accept("SetShipRoute");
    view.outputs.make_default_route(route.clone());
    assert_eq!(
        view.outputs.default_route(),
        Some(Some(route)),
        "at once, from the press"
    );
    view.opened.runtime.run();
    assert_eq!(
        view.opened.calls.made_of("SetShipRoute")[0]["route"],
        merged
    );
}

/// Whether the first landed couldn't be read: the rest wait, and nothing goes on saying it merges.
#[test]
fn a_merge_whose_landing_couldnt_be_read_is_no_longer_under_way() {
    let (view, both) = view();
    view.opened.calls.accept("Merge");
    view.opened.calls.refuse(
        "GetThread",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    view.accept(&both);
    view.opened.runtime.run();
    assert_eq!(view.merged().len(), 1);
    assert_eq!(view.outputs.merging(&both.task.changes), None);
    assert!(!view.outputs.awaits(&both.task, &both.task.changes[1].url));
}

#[test]
fn a_merge_its_queue_took_out_is_the_persons_to_press_again_before_its_answer() {
    let (view, both) = view();
    let mut one = both.clone();
    one.task.changes.truncate(1);
    view.opened.calls.hold("Merge");
    view.accept(&one);
    view.opened.runtime.run();
    let busy = |head: &ThreadSnapshot| view.outputs.busy(&head.task.changes).contains("accept");
    assert!(busy(&one));
    let mut queued = one.clone();
    queued.task.changes[0].queued = Some(true);
    view.standing(&queued, 0);
    assert!(busy(&queued));
    // Out of it again.
    assert_eq!(view.standing(&one, 0), None);
    assert!(!busy(&one));
}
