//! The home's view model (`features/home/useHome.ts`; the renderer's `home.test.tsx` and `homeReturn.test.tsx`, their
//! cases of what the model reads, holds and tells the runtime).

mod support;

use althar_contract::{ErrorCode, ErrorCodeNotFound};
use althar_store::sync::GATHER;
use althar_store::testing::ChangeOptions;
use althar_store::wire::CollectionKey;
use althar_window::data::merges::Merges;
use althar_window::features::home::model::HomeModel;
use serde_json::{Value, json};
use support::{Opened, opened};

fn none() -> ChangeOptions {
    ChangeOptions::default()
}

/// Runs the store and the reads until nothing is read and the fake has nothing more to send.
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

fn project(id: &str, name: &str) -> Value {
    json!({
        "id": id, "name": name, "slug": name, "ink": "teal", "lastWorkAt": null, "repository": null,
        "repositories": [], "worktrees": null, "tasks": 1, "running": 1, "yours": 0, "working": 1,
        "usageLimit": "move", "rotateAccounts": true, "onlyAccounts": null,
    })
}

/// The home as the runtime reads it, from `since`.
fn home_read(projects: &[Value], since: &str) -> Value {
    json!({
        "cursor": 1, "since": since, "looked": null, "events": [], "projects": projects, "tasks": [], "calls": [],
    })
}

struct View {
    opened: Opened,
    model: HomeModel,
    project: String,
    task: String,
}

/// A workspace with a project and a task under way, and its home as the runtime reads it.
fn view() -> View {
    let opened = opened();
    let project_id = opened.fake.add_project("kestrel", none());
    let task = opened.fake.add_task(&project_id, "Add a retry", none());
    opened.fake.deliver();
    let listed = vec![project(&project_id, "kestrel")];
    let projects = listed.clone();
    opened.calls.answer("GetHome", move |asked| {
        let since = asked["since"]
            .as_str()
            .unwrap_or("2026-10-07T09:00:00.000Z");
        Ok(home_read(&projects, since))
    });
    opened.calls.answer("ListProjects", move |_| {
        Ok(json!({ "cursor": 1, "projects": listed }))
    });
    opened.calls.accept("LeftHome");
    let merges = Merges::new(&opened.scope);
    let model = HomeModel::new(opened.workspace.clone(), merges, &opened.scope);
    View {
        opened,
        model,
        project: project_id,
        task,
    }
}

impl View {
    /// What a screen does as the store or a read moves: the model follows, then the screen draws.
    fn settle(&mut self) {
        idle(&self.opened);
        self.model.refresh();
        idle(&self.opened);
        self.model.refresh();
    }
}

#[test]
fn shows_nothing_before_it_is_read_then_the_projects_and_the_stores_cards_across_them() {
    let mut view = view();
    // Unread is not empty: nothing shows until the home is read.
    assert!(view.model.home().is_none());
    view.model.set_shown(true);
    assert!(view.model.home().is_none());
    view.settle();
    let home = view
        .model
        .home()
        .unwrap_or_else(|| panic!("the home, read"));
    let names: Vec<&str> = home
        .cards
        .projects
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["kestrel"]);
    // Its tasks are the store's cards, each in its project, not the read's.
    let tasks: Vec<(&str, &str)> = home
        .cards
        .tasks
        .iter()
        .map(|work| (work.project_id.as_str(), work.task.task_id.as_str()))
        .collect();
    assert_eq!(tasks, [(view.project.as_str(), view.task.as_str())]);
    assert_eq!(view.model.error(), None);
}

/// A launch whose projects land after everything the store had said: nothing but the read itself says to look again.
#[test]
fn shows_once_its_projects_are_read_though_the_store_says_nothing_more_first() {
    let mut view = view();
    view.model.set_shown(true);
    idle(&view.opened);
    assert!(view.model.home().is_none());
    view.model.read_moved();
    idle(&view.opened);
    assert!(view.model.home().is_some());
}

#[test]
fn holds_every_projects_open_cards_while_it_shows_and_lets_them_go_as_it_hides() {
    let mut view = view();
    view.model.set_shown(true);
    view.settle();
    let open = CollectionKey::open(view.project.clone());
    let asked = view.opened.fake.asked();
    assert!(
        asked.iter().flatten().any(|ask| ask.key == open),
        "the project's open cards are read: {asked:?}"
    );
    // A task made while it shows is on the home as the store hears of it.
    let later = view
        .opened
        .fake
        .add_task(&view.project, "Fix the limit", none());
    view.opened.fake.deliver();
    view.settle();
    view.opened.runtime.adjust(5_000);
    view.settle();
    let home = view.model.home().unwrap_or_else(|| panic!("the home"));
    assert!(
        home.cards
            .tasks
            .iter()
            .any(|work| work.task.task_id == later)
    );
    view.model.set_shown(false);
    view.settle();
}

#[test]
fn reads_what_the_loop_did_from_one_moment_while_it_is_open_and_from_when_the_person_left_after() {
    let mut view = view();
    view.model.set_shown(true);
    view.settle();
    // The first read names no moment: the runtime says where it starts.
    assert_eq!(view.opened.calls.made_of("GetHome")[0].get("since"), None);
    // Read again while it is open, as a change touches it: from where the first read started.
    view.opened.workspace.reads().invalidate(
        &althar_client::reads::keys::home(&Default::default()).key,
        althar_client::reads::Again::All,
        althar_contract::Lane::Immediate,
    );
    view.settle();
    let made = view.opened.calls.made_of("GetHome");
    assert_eq!(
        made.last().and_then(|asked| asked.get("since")),
        Some(&json!("2026-10-07T09:00:00.000Z"))
    );
    // Leaving the home is when the person last looked: the runtime is told, and the home is read again from then.
    let before = made.len();
    assert!(view.opened.calls.made_of("LeftHome").is_empty());
    view.model.set_shown(false);
    view.settle();
    assert_eq!(view.opened.calls.made_of("LeftHome").len(), 1);
    let made = view.opened.calls.made_of("GetHome");
    assert!(
        made.len() > before,
        "read again once the runtime has it left"
    );
    assert_eq!(made.last().and_then(|asked| asked.get("since")), None);
}

#[test]
fn says_why_it_couldnt_be_read() {
    let opened = opened();
    opened
        .calls
        .refuse("GetHome", ErrorCode::NotFound(ErrorCodeNotFound::default()));
    opened.calls.answer("ListProjects", |_| {
        Ok(json!({ "cursor": 1, "projects": [] }))
    });
    let merges = Merges::new(&opened.scope);
    let mut model = HomeModel::new(opened.workspace.clone(), merges, &opened.scope);
    model.set_shown(true);
    idle(&opened);
    model.refresh();
    assert!(model.home().is_none());
    assert!(model.error().is_some_and(|why| !why.is_empty()));
}
