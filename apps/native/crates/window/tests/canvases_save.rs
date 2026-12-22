//! Saving an artifact to a repository, and what it downloads as (the renderer's `saveCanvas.test.tsx` and
//! `downloadCanvas.test.tsx`): Save to repo opens on the project's place for artifacts, saves there at once, stops, and
//! reads the canvas again where a save is refused. Skipped: the project's settings (`project_settings/artifacts`' own),
//! and the buttons, which are the view's.
mod support;

use std::rc::Rc;

use althar_client::reads::Watch;
use althar_contract::{
    ArtifactsHow, CanvasDetail, CanvasKind, CanvasSavedState, CanvasSummary, ErrorCode,
    ErrorCodeNotFound,
};
use althar_window::features::canvases::actions::{DownloadFormat, format_words, formats_of};
use althar_window::features::canvases::model::canvas;
use althar_window::features::canvases::save::{SaveAt, SaveModel, rule_of};
use serde_json::{Value, json};
use support::{Opened, opened};

const CANVAS: &str = "cnv_c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3";
const PROJECT: &str = "proj_b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

fn saved(state: &str) -> Value {
    json!({
        "repositoryId": "repo_api", "repository": "kestrel-api", "path": "design/gift-a-class/", "how": "pr",
        "follow": true, "version": 3, "commit": "abc1234def", "pullRequest": null, "state": state,
        "problem": if state == "failed" { json!("Couldn’t push.") } else { Value::Null },
    })
}

fn detail(saved: Value) -> Value {
    let version = json!({
        "number": 3, "base": 2, "title": "Gift a class", "kind": "markdown", "entry": "README.md",
        "manifest": "3".repeat(64), "entrySha256": "e".repeat(64), "note": null, "files": 1, "bytes": 10,
        "by": { "role": "lead", "taskId": "task_1", "taskTitle": "Gift a class" }, "at": "2026-11-21T12:00:00.000Z",
    });
    json!({
        "summary": {
            "id": CANVAS, "projectId": PROJECT, "name": "gift-a-class", "group": null, "latest": version,
            "versions": 3, "openComments": 0, "archived": false, "saved": saved,
        },
        "versions": [version], "comments": [],
    })
}

fn summary(saved: Value) -> CanvasSummary {
    let detail: CanvasDetail = serde_json::from_value(detail(saved)).unwrap();
    detail.summary
}

fn at(make_home: bool) -> SaveAt {
    SaveAt {
        repository_id: "repo_api".into(),
        path: "design/gift-a-class/".into(),
        make_home,
    }
}

struct Saving {
    window: Opened,
    model: SaveModel,
    canvas: Watch<CanvasDetail>,
}

/// A canvas as it is held, in a project whose place for artifacts is `place`, its Save to repo open.
fn saving(held: Value, place: Value) -> Saving {
    let window = opened();
    let read = detail(held.clone());
    window.calls.answer("GetCanvas", move |_| Ok(read.clone()));
    (window.calls).answer("GetArtifactsPlace", move |_| Ok(place.clone()));
    window.calls.answer("GetRepositories", |_| {
        let one = |id: &str, name: &str| {
            json!({ "id": id, "name": name, "path": format!("/{name}"), "branch": "main", "role": "service", "tasks": 0 })
        };
        Ok(json!([one("repo_web", "kestrel-web"), one("repo_api", "kestrel-api")]))
    });
    window.calls.answer("ListRepositoryFolders", |asked| {
        let folder = format!("{}/", asked["repositoryId"].as_str().unwrap());
        Ok(json!({ "folders": [folder], "truncated": false }))
    });
    let reads = window.workspace.reads();
    let canvas = reads.watch(&canvas(CANVAS), true, || {});
    let model = SaveModel::new(
        window.workspace.clone(),
        &summary(held),
        true,
        &window.scope,
    );
    window.runtime.run();
    Saving {
        window,
        model,
        canvas,
    }
}

fn home() -> Value {
    json!({
        "home": { "repositoryId": "repo_api", "repository": "kestrel-api", "folder": "design/", "how": "pr", "follow": true },
        "guess": null,
    })
}

impl Saving {
    fn now(&self) -> CanvasSummary {
        self.canvas.data().unwrap().summary.clone()
    }
}

#[test]
fn opens_on_the_projects_place_and_saves_there_at_once() {
    let one = saving(Value::Null, home());
    one.window.calls.accept("SaveCanvas");
    let shown = one.model.shown(&one.now()).unwrap();
    assert!(!shown.first);
    let place = shown.home.unwrap();
    assert_eq!(
        (&*place.repository, &*place.folder),
        ("kestrel-api", "design/")
    );
    assert_eq!(place.why, None);
    one.window.runtime.run();
    // The folders of the place's own repository, and of no other.
    let folders = one.model.shown(&one.now()).unwrap().folders.unwrap();
    assert_eq!(folders.folders, ["repo_api/"]);
    assert_eq!(one.window.calls.made_of("ListRepositoryFolders").len(), 1);

    one.model.save(&at(false));
    // It says it is saving before the runtime has read the press.
    let now = one.now().saved.unwrap();
    assert_eq!(now.state, CanvasSavedState::Saving);
    assert_eq!(
        (&*now.repository, &*now.path),
        ("kestrel-api", "design/gift-a-class/")
    );
    assert!(!one.model.is_open());
    one.window.runtime.run();
    let made = &one.window.calls.made_of("SaveCanvas")[0];
    assert_eq!(made["canvasId"], CANVAS);
    assert_eq!(made["repositoryId"], "repo_api");
    assert_eq!(
        (&made["how"], &made["follow"]),
        (&json!("pr"), &json!(true))
    );
    assert_eq!(made.get("makeHome"), None);
}

#[test]
fn opens_on_althars_pick_before_the_first_save_and_on_another_tree_as_it_is_picked() {
    let guess = json!({
        "repositoryId": "repo_web", "repository": "kestrel-web", "folder": "docs/", "how": "main", "follow": false,
        "why": "Where kestrel-web keeps its designs",
    });
    let one = saving(Value::Null, json!({ "home": null, "guess": guess }));
    one.window.calls.accept("SaveCanvas");
    let shown = one.model.shown(&one.now()).unwrap();
    assert!(shown.first);
    assert_eq!(
        shown.home.unwrap().why.as_deref(),
        Some("Where kestrel-web keeps its designs")
    );
    one.model.show_tree("repo_api");
    assert!(one.model.shown(&one.now()).unwrap().folders.is_none());
    one.window.runtime.run();
    let folders = one.model.shown(&one.now()).unwrap().folders.unwrap();
    assert_eq!(folders.folders, ["repo_api/"]);
    one.model.save(&at(true));
    one.window.runtime.run();
    // Where it is asked to go, how and when as picked for the project.
    let made = &one.window.calls.made_of("SaveCanvas")[0];
    assert_eq!(made["repositoryId"], "repo_api");
    assert_eq!(
        (&made["how"], &made["follow"]),
        (&json!("main"), &json!(false))
    );
    assert_eq!(made["makeHome"], true);
}

#[test]
fn stops_saving_it_at_once() {
    let one = saving(saved("saved"), home());
    one.window.calls.accept("StopSavingCanvas");
    assert_eq!(one.now().saved.unwrap().state, CanvasSavedState::Saved);
    one.model.stop();
    assert!(one.now().saved.is_none());
    one.window.runtime.run();
    assert_eq!(
        one.window.calls.made_of("StopSavingCanvas")[0]["canvasId"],
        CANVAS
    );
}

#[test]
fn reads_the_canvas_again_where_a_save_is_refused() {
    let one = saving(Value::Null, home());
    let refusal = ErrorCode::NotFound(ErrorCodeNotFound::default());
    one.window.calls.refuse("SaveCanvas", refusal);
    let failed = Rc::new(detail(saved("failed")));
    (one.window.calls).answer("GetCanvas", move |_| Ok((*failed).clone()));
    one.model.save(&at(false));
    assert_eq!(one.now().saved.unwrap().state, CanvasSavedState::Saving);
    one.window.runtime.run();
    let now = one.now().saved.unwrap();
    assert_eq!(now.state, CanvasSavedState::Failed);
    assert_eq!(now.problem.as_deref(), Some("Couldn’t push."));
}

#[test]
fn says_the_projects_rule_in_a_few_words() {
    for (how, follow, rule) in [
        (
            ArtifactsHow::Pr,
            true,
            "A pull request of its own, a commit each version",
        ),
        (
            ArtifactsHow::Main,
            false,
            "Straight to its default branch, committed when you save",
        ),
    ] {
        assert_eq!(rule_of(how, follow), rule);
    }
}

#[test]
fn names_each_format_for_what_it_saves() {
    use DownloadFormat::{Files, Pdf, Png, Source, Svg};
    for (kind, format, words) in [
        (CanvasKind::Markdown, Source, ["Markdown", ".md"]),
        (CanvasKind::Picture, Source, ["The picture", ""]),
        (CanvasKind::Html, Png, ["PNG", ".png"]),
        (CanvasKind::Boards, Png, ["PNG, a board each", "a folder"]),
        (CanvasKind::Svg, Png, ["PNG", ".png"]),
    ] {
        assert_eq!(format_words(kind, format), words);
    }
    // The one most wanted first.
    assert_eq!(formats_of(CanvasKind::Mermaid), [Svg, Png, Source]);
    assert_eq!(formats_of(CanvasKind::Boards), [Png, Pdf, Files]);
    assert_eq!(formats_of(CanvasKind::Markdown), [Source]);
}
