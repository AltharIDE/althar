//! Finished tasks' folders, as Settings keeps them (ADR-056, `taskFolders.test.tsx`): when they go, chosen at once;
//! Clean up and Remove, busy from the press, and what they freed; and what couldn't be done, in words. And where new ones
//! go (`useTaskFolderPlace.test.tsx`): an answer out of date by the time it comes never puts the old place back.

mod support;
#[path = "support/workers.rs"]
mod workers;

use std::rc::Rc;

use althar_contract::{ErrorCode, FolderWait};
use althar_window::features::settings::task_folder_place::TaskFolderPlaceModel;
use althar_window::features::settings::task_folders::{CLEAN, TaskFoldersModel};
use althar_window::host::{FakeHost, Hosted, PlacedBy, TaskFolderPlace, TaskFoldersHost};
use futures_lite::future::BoxedLocal;
use serde_json::{Value, json};

use support::{Opened, opened};
use workers::Asks;

fn folder(id: &str, held: Value) -> Value {
    json!({
        "taskId": id, "threadId": format!("thr_{id}"), "title": "Fix the header", "project": "Kestrel", "kind": "done",
        "settledAt": "2026-12-01T09:00:00Z", "bytes": 12_582_912, "held": held,
    })
}

fn answers(on: &Opened) {
    let folders = json!({
        "disk": { "total": 1000, "used": 400 }, "measuring": false,
        "folders": [folder("a", Value::Null), folder("b", json!({ "why": "uncommitted", "count": 2 }))],
    });
    on.calls
        .answer("GetTaskFolders", move |_| Ok(folders.clone()));
    let settings = settings();
    on.calls
        .answer("GetSettings", move |_| Ok(settings.clone()));
}

fn settings() -> Value {
    json!({
        "agentsAtOnce": { "count": 6, "own": null, "machine": { "count": 6, "memory": 32, "cores": 10 } },
        "automationsPaused": false, "coAuthor": { "on": true, "line": "Co-authored-by: Althar <ai@althar.ai>" },
        "folderWait": "smart",
        "newProjects": {
            "accountStrategy": "most_room", "afterMergeReview": "major", "end": "draft", "moveIssues": true,
            "postScreenshots": false, "pushCommits": true, "resolveConflicts": true, "rotateAccounts": true,
            "usageLimit": "move",
        },
        "plansAndReviews": { "countdown": 25, "rounds": 3, "roundsOut": "settled" }, "postTeamReviews": false,
        "reviewSeal": { "on": true, "style": "ring" },
    })
}

#[test]
fn takes_another_choice_of_when_they_go_at_once_and_says_so_where_it_wasnt_kept() {
    let on = opened();
    answers(&on);
    let model = TaskFoldersModel::new(on.workspace.clone(), &on.scope);
    assert_eq!(model.wait(), None);
    on.runtime.run();
    assert_eq!(model.wait(), Some(FolderWait::Smart));
    on.calls
        .refuse("SetFolderWait", ErrorCode::NotFound(Default::default()));
    model.set_wait(FolderWait::Never);
    assert_eq!(model.wait(), Some(FolderWait::Never));
    on.runtime.run();
    assert_eq!(model.wait(), Some(FolderWait::Smart));
    assert!(model.error().is_some());
    on.calls.accept("SetFolderWait");
    model.set_wait(FolderWait::Week);
    assert_eq!(
        (model.wait(), model.error()),
        (Some(FolderWait::Week), None)
    );
}

#[test]
fn reads_the_folders_again_until_they_are_measured() {
    let on = opened();
    answers(&on);
    let measuring = Rc::new(std::cell::Cell::new(true));
    let still = measuring.clone();
    on.calls.answer("GetTaskFolders", move |_| {
        Ok(json!({ "disk": null, "measuring": still.get(), "folders": [folder("a", Value::Null)] }))
    });
    let model = TaskFoldersModel::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    model.look();
    let read = || on.calls.made_of("GetTaskFolders").len();
    let before = read();
    measuring.set(false);
    on.runtime.adjust(1_600);
    assert_eq!(read(), before + 1);
    assert!(!model.folders().unwrap().measuring);
    model.look();
    on.runtime.adjust(5_000);
    assert_eq!(read(), before + 1);
}

#[test]
fn cleans_up_says_what_it_freed_and_removes_one_held_back_as_the_person_was_told_it_is() {
    let on = opened();
    answers(&on);
    let model = TaskFoldersModel::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    assert!(model.removes());
    let freed = |freed: i64, failed: i64| json!({ "freed": freed, "failed": failed });
    on.calls
        .answer("CleanUpFolders", move |_| Ok(freed(100, 0)));
    model.clean_up();
    assert_eq!(model.busy().as_deref(), Some(CLEAN));
    on.runtime.run();
    assert_eq!((model.busy(), model.freed()), (None, Some(100.)));
    assert_eq!(on.calls.made_of("GetTaskFolders").len(), 2);
    on.calls
        .answer("RemoveTaskFolder", move |_| Ok(freed(20, 1)));
    model.remove("b");
    assert_eq!(model.busy().as_deref(), Some("b"));
    on.runtime.run();
    assert_eq!(model.freed(), Some(120.));
    // Something kept one open: it says how many.
    assert!(model.error().is_some());
    let sent = &on.calls.made_of("RemoveTaskFolder")[0];
    assert_eq!(sent["seen"], json!({ "why": "uncommitted", "count": 2 }));
    assert_eq!(model.thread_of("b").as_deref(), Some("thr_b"));
}

#[test]
fn says_why_a_removal_failed_outright_and_reads_the_folders_again() {
    let on = opened();
    answers(&on);
    let model = TaskFoldersModel::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    on.calls
        .refuse("CleanUpFolders", ErrorCode::NotFound(Default::default()));
    model.clean_up();
    on.runtime.run();
    let failed = althar_words::words().app.settings.task_folders.failed;
    assert_eq!(model.error().as_deref(), Some(failed));
    assert_eq!((model.busy(), model.freed()), (None, None));
    assert_eq!(on.calls.made_of("GetTaskFolders").len(), 2);
}

/* ---- where new ones go ---- */

#[derive(Default)]
struct FakePlace {
    read: Asks<Result<TaskFolderPlace, String>>,
    choose: Asks<Result<Option<TaskFolderPlace>, String>>,
    reset: Asks<Result<TaskFolderPlace, String>>,
    show: Asks<Result<(), String>>,
}

impl TaskFoldersHost for FakePlace {
    fn read(&self) -> BoxedLocal<Result<TaskFolderPlace, String>> {
        self.read.wait()
    }

    fn choose(&self) -> BoxedLocal<Result<Option<TaskFolderPlace>, String>> {
        self.choose.wait()
    }

    fn use_default(&self) -> BoxedLocal<Result<TaskFolderPlace, String>> {
        self.reset.wait()
    }

    fn show(&self) -> BoxedLocal<Result<(), String>> {
        self.show.wait()
    }
}

fn chosen() -> TaskFolderPlace {
    TaskFolderPlace {
        shown: "/Volumes/SSD/Althar".into(),
        crumbs: ("SSD".into(), "Althar".into()),
        in_use: "/Volumes/SSD/Althar".into(),
        default_folder: "~/Althar".into(),
        default_crumbs: ("Home".into(), "Althar".into()),
        from: PlacedBy::Setting,
        free: Some(600),
        ..TaskFolderPlace::default()
    }
}

/// Its model, once the place chosen was read.
fn placed(on: &Opened) -> (Rc<FakePlace>, Rc<TaskFolderPlaceModel>) {
    let app: Rc<FakePlace> = Rc::default();
    let host: Hosted = Rc::new(FakeHost {
        task_folders: Some(app.clone()),
        ..FakeHost::default()
    });
    let model = TaskFolderPlaceModel::new(&host, &on.scope).unwrap();
    assert_eq!(model.now(), None);
    app.read.give(Ok(chosen()));
    on.runtime.run();
    assert_eq!(model.now(), Some(chosen()));
    (app, model)
}

#[test]
fn shows_the_default_at_once_and_a_read_begun_before_it_doesnt_put_the_old_place_back() {
    let on = opened();
    let (app, model) = placed(&on);
    // The window comes back to the front: a read begins, and the app is slow to answer it.
    model.read();
    model.use_default();
    let shown = model.now().unwrap();
    assert_eq!((shown.from, shown.free), (PlacedBy::Default, None));
    assert_eq!(shown.crumbs.0, "Home");
    app.reset.give(Ok(TaskFolderPlace {
        free: Some(500),
        ..shown
    }));
    on.runtime.run();
    app.read.give(Ok(chosen()));
    on.runtime.run();
    let shown = model.now().unwrap();
    assert_eq!((shown.from, shown.free), (PlacedBy::Default, Some(500)));
}

#[test]
fn puts_the_place_back_with_a_line_where_going_back_to_the_default_fails() {
    let on = opened();
    let (app, model) = placed(&on);
    model.use_default();
    app.reset.give(Err("The disk is read-only.".into()));
    on.runtime.run();
    assert_eq!(
        model.error().as_deref(),
        Some("Couldn’t go back to ~/Althar: The disk is read-only.")
    );
    assert_eq!(model.now(), Some(chosen()));
}

#[test]
fn says_why_a_pick_was_refused_keeps_the_place_as_it_was_and_changes_nothing_on_a_cancel() {
    let on = opened();
    let (app, model) = placed(&on);
    model.choose();
    app.choose
        .give(Err("That folder is in a git repository.".into()));
    on.runtime.run();
    assert!(model.error().unwrap().contains("git repository"));
    assert_eq!(model.now(), Some(chosen()));
    model.choose();
    assert_eq!(model.error(), None);
    app.choose.give(Ok(None));
    on.runtime.run();
    assert_eq!((model.now(), model.error()), (Some(chosen()), None));
}

#[test]
fn says_why_the_folder_couldnt_be_shown_until_it_is() {
    let on = opened();
    let (app, model) = placed(&on);
    model.show();
    app.show.give(Err("No file manager answered.".into()));
    on.runtime.run();
    assert_eq!(model.error().as_deref(), Some("No file manager answered."));
    model.show();
    app.show.give(Ok(()));
    on.runtime.run();
    assert_eq!(model.error(), None);
}
