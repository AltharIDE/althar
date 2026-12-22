//! The first project's view model (the renderer's `features/start/useFirstProject.ts`, as `start.test.tsx` and
//! `firstProject.test.tsx` test it through the screen): what is found and added, what is ticked, and making the project.

mod support;

use std::path::PathBuf;
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::{ApiError, ProjectSummary};
use althar_window::features::start::first_project::FirstProject;
use althar_window::host::{FakeHost, FoundRepositories, FoundRepository};
use jiff::Timestamp;
use serde_json::{Value, json};

use support::{Opened, opened};

const NOW: &str = "2026-12-10T12:00:00Z";

fn now() -> Timestamp {
    NOW.parse().unwrap()
}

fn found(id: &str, name: &str, place: &str, branch: Option<&str>, worked: i64) -> FoundRepository {
    FoundRepository {
        id: id.into(),
        name: name.into(),
        place: place.into(),
        branch: branch.map(str::to_owned),
        worked,
    }
}

fn host(repositories: Vec<FoundRepository>) -> FakeHost {
    FakeHost {
        found: Some(FoundRepositories {
            looked_in: vec!["~/Projects".into()],
            repositories,
        }),
        picks: Some("picked".into()),
        ..FakeHost::default()
    }
}

fn root(name: &str, at: &str) -> Value {
    json!({ "path": format!("{at}/{name}"), "folder": null, "name": name, "branch": "main", "remote": null })
}

fn reading(kind: &str, name: &str, repositories: Vec<Value>) -> Value {
    json!({ "kind": kind, "name": name, "repositories": repositories, "project": null })
}

fn summary(id: &str) -> Value {
    json!({
        "id": id, "ink": "clay", "lastWorkAt": null, "name": "kestrel", "onlyAccounts": null, "repositories": [],
        "repository": null, "rotateAccounts": false, "running": 0, "slug": "kestrel", "tasks": 0,
        "usageLimit": "wait", "working": 0, "worktrees": null, "yours": 0,
    })
}

fn failed(reason: &str, message: &str) -> Failed {
    Failed::of(ApiError::new(reason, message))
}

/// The model on `host`, its reads and OpenProject answered; the look for repositories done.
fn first(host: FakeHost) -> (Opened, Rc<FirstProject>) {
    let opened = opened();
    opened.calls.answer("ListProjects", |_| {
        Ok(json!({ "cursor": 0, "projects": [] }))
    });
    opened.calls.answer("OpenProject", |_| Ok(summary("p1")));
    let model = FirstProject::new(opened.workspace.clone(), Rc::new(host), &opened.scope);
    opened.runtime.run();
    (opened, model)
}

fn make(opened: &Opened, model: &FirstProject) -> Option<ProjectSummary> {
    opened.runtime.finish(model.make())
}

/// What OpenProject was asked, without its command's id.
fn asked(opened: &Opened) -> Vec<Value> {
    let mut made = opened.calls.made_of("OpenProject");
    for one in &mut made {
        assert!(one.as_object_mut().unwrap().remove("commandId").is_some());
    }
    made
}

#[test]
fn offers_the_repositories_found_and_makes_the_first_project_of_those_ticked() {
    let two_hours = now().as_millisecond() - 2 * 3_600_000;
    let (opened, model) = first(host(vec![
        found(
            "r1",
            "kestrel",
            "~/Projects/kestrel",
            Some("main"),
            two_hours,
        ),
        found("r2", "halyard", "~/code/halyard", None, 0),
    ]));
    opened.calls.answer("ReadFolder", |asked| {
        let grant = asked["grant"].as_str().unwrap();
        let name = if grant == "found:r1" {
            "kestrel"
        } else {
            "halyard"
        };
        Ok(reading("repository", name, vec![root(name, "/home/me")]))
    });
    let offered: Vec<_> = model
        .candidates_at(now())
        .unwrap()
        .into_iter()
        .map(|one| (one.name, one.place, one.facts))
        .collect();
    assert_eq!(
        offered,
        [
            (
                "kestrel".into(),
                "~/Projects/kestrel".into(),
                "main · 2h ago".into()
            ),
            ("halyard".into(), "~/code/halyard".into(), String::new()),
        ]
    );
    model.toggle("r2");
    model.toggle("r1");
    assert_eq!(model.name(), "halyard", "the first ticked one's");
    assert!(
        opened.calls.made_of("ReadFolder").is_empty(),
        "nothing is granted until the project is made"
    );
    model.rename("Halyard");
    let made = make(&opened, &model).expect("made");
    assert_eq!(made.id, "p1");
    assert_eq!(
        asked(&opened),
        [json!({
            "grant": "found:r2",
            "name": "Halyard",
            "repositories": [
                { "grant": "found:r2", "path": "/home/me/halyard" },
                { "grant": "found:r1", "path": "/home/me/kestrel" },
            ],
        })]
    );
}

#[test]
fn adds_a_folder_picked_or_dropped_each_repository_ticked_and_opens_one_alone_as_itself() {
    let (opened, model) = first(host(Vec::new()));
    opened.calls.answer("ReadFolder", |asked| {
        Ok(match asked["grant"].as_str().unwrap() {
            "picked" => reading("folder", "work", vec![root("api", "/w"), root("web", "/w")]),
            _ => reading(
                "inside",
                "docs",
                vec![json!({ "path": "/m/mono", "folder": "docs", "name": "mono", "branch": "main", "remote": null })],
            ),
        })
    });
    model.add();
    opened.runtime.run();
    assert_eq!(model.picked(), ["/w/api", "/w/web"]);
    assert_eq!(model.name(), "api");
    // Picked again, nothing new is listed twice.
    model.add();
    opened.runtime.run();
    assert_eq!(model.candidates().unwrap().len(), 2);
    // A folder inside a repository: with others, it isn't made a part of the project (ADR-025).
    model.add_dropped(&[PathBuf::from("/m/mono/docs")]);
    opened.runtime.run();
    assert_eq!(model.candidates().unwrap()[0].place, "/m/mono/docs");
    assert_eq!(make(&opened, &model), None);
    assert_eq!(
        model.error().as_deref(),
        Some("docs is inside mono. Add mono instead.")
    );
    assert!(asked(&opened).is_empty());
    // Alone, it opens as the folder it is.
    model.toggle("/w/api");
    model.toggle("/w/web");
    assert!(make(&opened, &model).is_some());
    assert_eq!(
        asked(&opened),
        [json!({ "grant": "dropped:docs", "name": "docs" })]
    );
}

#[test]
fn opens_one_repository_as_the_folder_it_is_under_its_own_name_where_its_name_is_cleared() {
    let (opened, model) = first(host(Vec::new()));
    opened.calls.answer("ReadFolder", |_| {
        Ok(reading(
            "repository",
            "kestrel",
            vec![root("kestrel", "/w")],
        ))
    });
    model.add();
    opened.runtime.run();
    model.rename("  ");
    assert!(make(&opened, &model).is_some());
    assert_eq!(asked(&opened), [json!({ "grant": "picked" })]);
}

#[test]
fn makes_the_first_project_once_however_often_it_is_pressed() {
    let (opened, model) = first(host(vec![found("r1", "kestrel", "~/kestrel", None, 0)]));
    opened.calls.answer("ReadFolder", |_| {
        Ok(reading(
            "repository",
            "kestrel",
            vec![root("kestrel", "/w")],
        ))
    });
    opened.calls.hold("OpenProject");
    model.toggle("r1");
    let making = model.make();
    assert!(model.making(), "said at once");
    assert_eq!(make(&opened, &model), None, "a second press makes nothing");
    let scope = opened.scope.clone();
    scope.detach(async move {
        making.await;
    });
    opened.runtime.run();
    assert_eq!(opened.calls.held("OpenProject"), 1);
    opened.calls.let_go("OpenProject");
    opened.runtime.run();
    assert!(!model.making());
    assert_eq!(make(&opened, &model), None, "made already");
    assert_eq!(asked(&opened).len(), 1);
}

#[test]
fn makes_ready_a_folder_with_no_git_as_the_project_is_made() {
    let (opened, model) = first(host(Vec::new()));
    opened.calls.answer("ReadFolder", |_| {
        let mut read = reading("folder", "notes", Vec::new());
        read["path"] = json!("/w/notes");
        Ok(read)
    });
    opened.calls.answer("PrepareFolder", |_| {
        Ok(json!({ "branch": "main", "did": "started", "files": 3, "path": "/real/notes" }))
    });
    model.add();
    opened.runtime.run();
    assert_eq!(model.picked(), ["/w/notes"]);
    assert!(make(&opened, &model).is_some());
    assert_eq!(opened.calls.made_of("PrepareFolder")[0]["path"], "/w/notes");
    assert_eq!(
        asked(&opened),
        [json!({ "grant": "picked", "name": "notes" })]
    );
}

#[test]
fn says_what_went_wrong_and_can_be_made_again() {
    let (opened, model) = first(host(vec![found("r1", "kestrel", "~/kestrel", None, 0)]));
    assert_eq!(make(&opened, &model), None);
    assert_eq!(
        model.error().as_deref(),
        Some(
            althar_words::words()
                .app
                .projects
                .first_project
                .nothing_ticked
        )
    );
    opened
        .calls
        .answer("ReadFolder", |_| Ok(reading("folder", "empty", Vec::new())));
    model.add();
    opened.runtime.run();
    assert_eq!(
        model.error().as_deref(),
        Some("There’s no git repository in empty.")
    );
    model.add_dropped(&[PathBuf::from("/w/notes.txt")]);
    opened.runtime.run();
    assert_eq!(
        model.error().as_deref(),
        Some("notes.txt isn’t a folder on this computer.")
    );
    // One found that is now a folder of others.
    model.toggle("r1");
    assert_eq!(make(&opened, &model), None);
    assert_eq!(
        model.error().as_deref(),
        Some("kestrel isn’t a git repository any more.")
    );
    // Refused by the runtime, in its words, and made again.
    opened.calls.answer("ReadFolder", |_| {
        Ok(reading(
            "repository",
            "kestrel",
            vec![root("kestrel", "/w")],
        ))
    });
    opened.calls.answer("OpenProject", |_| {
        Err(failed("GitFailed", "Git couldn’t read it."))
    });
    assert_eq!(make(&opened, &model), None);
    assert_eq!(model.error().as_deref(), Some("Git couldn’t read it."));
    assert!(!model.making());
    opened.calls.answer("OpenProject", |_| Ok(summary("p1")));
    assert!(make(&opened, &model).is_some());
    assert_eq!(model.error(), None);
}

#[test]
fn offers_no_repositories_but_still_a_folder_where_the_look_failed() {
    let (_, model) = first(FakeHost::default());
    assert_eq!(model.candidates(), Some(Vec::new()));
}
