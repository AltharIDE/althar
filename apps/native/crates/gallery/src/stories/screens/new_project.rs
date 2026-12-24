//! `screens/NewProject`: `<NewProject … />`, and its stories' `Forming`, which keeps the name, the colour and the folders
//! added from what was found, as a consumer does.

use std::rc::Rc;

use althar_kit::{css::El, foundations::CodeHost, foundations::ProjectInk};
use althar_kit_screens::new_project::{
    NewProject, NewProjectCloning, NewProjectFinding, NewProjectFolder, NewProjectFolders,
    NewProjectFound, NewProjectHosted, NewProjectHostedRepo, NewProjectProps, NewProjectSuggestion,
    OnWords, Then,
};
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};
use serde_json::{Value, json};

use crate::stories::screens::project_repositories::files;
use crate::tree::{Handler, Props, Registry};

const MODULE: &str = "src/screens/NewProject/NewProject.tsx";
const STORIES: &str = "src/screens/NewProject/NewProject.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "NewProject", |props, _, _| {
        let given = given(props);
        drawn(props, props, &given, Keep::default()).into_any_element()
    });
    registry.local(STORIES, "Forming", forming);
}

/// The props that are data, as one object; what is a handler or a node is read from the props.
fn given(props: &Props) -> Value {
    let mut all = serde_json::Map::new();
    for key in [
        "seed", "name", "ink", "taken", "folders", "found", "findings", "creating", "error",
        "footNote",
    ] {
        if let Some(value) = props.get::<Value>(key) {
            all.insert(key.to_owned(), value);
        }
    }
    Value::Object(all)
}

fn text(of: &Value, key: &str) -> SharedString {
    of[key].as_str().unwrap_or_default().to_owned().into()
}

fn host(of: &Value) -> Option<CodeHost> {
    (!of.is_null()).then(|| serde_json::from_value(of.clone()).expect("a code host"))
}

fn ink(said: &Value) -> ProjectInk {
    serde_json::from_value(said.clone()).expect("a project's ink")
}

fn folder(of: &Value) -> NewProjectFolder {
    let id = text(of, "id");
    if of["reading"] == true {
        let cloning = of["cloning"].as_object().map(|_| NewProjectCloning {
            host: host(&of["cloning"]["host"]).expect("a code host"),
            place: text(&of["cloning"], "where"),
        });
        return NewProjectFolder::Reading {
            id,
            name: of["name"].as_str().map(|name| name.to_owned().into()),
            cloning,
        };
    }
    if of["fresh"] == true {
        return NewProjectFolder::Fresh {
            id,
            name: text(of, "name"),
            place: text(of, "where"),
        };
    }
    NewProjectFolder::Read {
        id,
        name: text(of, "name"),
        place: text(of, "where"),
        host: host(&of["host"]),
        remote: of["remote"].as_str().map(|remote| remote.to_owned().into()),
    }
}

fn suggestion(of: &Value) -> NewProjectSuggestion {
    NewProjectSuggestion {
        id: text(of, "id"),
        name: text(of, "name"),
        place: text(of, "where"),
        project: of["in"].as_str().map(|project| project.to_owned().into()),
    }
}

fn all(of: &Value) -> impl Iterator<Item = &Value> {
    of.as_array().into_iter().flatten()
}

fn found(of: &Value) -> Option<NewProjectFound> {
    (!of.is_null()).then(|| NewProjectFound {
        like: of["like"].as_str().map(|like| like.to_owned().into()),
        first: all(&of["first"]).map(suggestion).collect(),
        more: all(&of["more"]).map(suggestion).collect(),
    })
}

fn finding(of: &Value) -> NewProjectFinding {
    let id = text(of, "id");
    match of["kind"].as_str() {
        Some("connected") => NewProjectFinding::Connected {
            id,
            host: host(&of["host"]).expect("a code host"),
            owners: all(&of["owners"])
                .filter_map(Value::as_str)
                .map(|owner| owner.to_owned().into())
                .collect(),
            account: text(of, "account"),
        },
        Some("unconnected") => NewProjectFinding::Unconnected {
            id,
            host: host(&of["host"]).expect("a code host"),
            remote: text(of, "remote"),
            changes: text(of, "changes"),
        },
        _ => NewProjectFinding::Shared {
            id,
            name: text(of, "name"),
            project: text(of, "project"),
        },
    }
}

fn hosted(of: &Value) -> NewProjectHosted {
    NewProjectHosted {
        like: text(of, "like"),
        repos: all(&of["repos"])
            .map(|repo| NewProjectHostedRepo {
                id: text(repo, "id"),
                host: host(&repo["host"]).expect("a code host"),
                remote: text(repo, "remote"),
                facts: repo["facts"].as_str().map(|facts| facts.to_owned().into()),
            })
            .collect(),
    }
}

type OnInk = Rc<dyn Fn(ProjectInk, &mut Window, &mut App)>;

/// What a story's own component keeps, in place of the handlers that would tell its consumer.
#[derive(Default)]
struct Keep {
    name: Option<OnWords>,
    ink: Option<OnInk>,
    add: Option<OnWords>,
    remove: Option<OnWords>,
    create: Option<Handler>,
    start_fresh: Option<Handler>,
    cancel: Option<Handler>,
}

/// The component, from the data `given` and the handlers of `props`, else of `page` (what `Forming` gives it).
fn drawn(page: &Props, props: &Props, given: &Value, keep: Keep) -> NewProject {
    let taken: Vec<(ProjectInk, SharedString)> = (given["taken"].as_object().into_iter().flatten())
        .map(|(key, name)| {
            (
                ink(&json!(key)),
                name.as_str().unwrap_or_default().to_owned().into(),
            )
        })
        .collect();
    let data = NewProjectProps {
        seed: text(given, "seed"),
        name: text(given, "name"),
        ink: ink(&given["ink"]),
        taken,
        made_of: Vec::new(),
        reading: false,
        found: found(&given["found"]),
        findings: all(&given["findings"]).map(finding).collect(),
        creating: given["creating"] == true,
        create: None,
        needs_folder: None,
    };
    let own = NewProjectFolders {
        folders: all(&given["folders"]).map(folder).collect(),
        hosted: (!given["hosted"].is_null()).then(|| hosted(&given["hosted"])),
        clone: page.node("clone"),
        on_remove: keep.remove.or_else(|| words(page, "onRemove")),
        on_choose: page.handler("onChoose").map(press),
        on_start_fresh: keep
            .start_fresh
            .or_else(|| page.handler("onStartFresh"))
            .map(press),
        on_clone: words(page, "onClone"),
    };
    let mut new = NewProject::new(props.id(), data, None::<El>)
        .folders(own)
        .foot_note(given["footNote"].as_str().map(str::to_owned))
        .error(
            given["error"]
                .as_str()
                .map(|error| El::new().tag("span").text(error.to_owned())),
        );
    if let Some(name) = keep.name {
        new = new.on_name_change(move |typed, window, cx| name(typed, window, cx));
    } else if let Some(on) = page.handler("onNameChange") {
        new = new.on_name_change(move |typed, _, _| on.call([typed.to_string()]));
    }
    if let Some(keep) = keep.ink {
        new = new.on_ink_change(move |ink, window, cx| keep(ink, window, cx));
    } else if let Some(on) = page.handler("onInkChange") {
        new = new.on_ink_change(move |ink, _, _| on.call([ink.as_str()]));
    }
    if page.function("onDrop").is_some() {
        let on = page.handler("onDrop").expect("a handler");
        new = new.on_drop(move |paths, _, _| on.call((files(paths),)));
    }
    if let Some(add) = keep.add.or_else(|| words(page, "onAdd")) {
        new = new.on_add(move |id, window, cx| add(id, window, cx));
    }
    if let Some(on) = page.handler("onConnect") {
        new = new.on_connect(move |id, _, _| on.call([id.to_string()]));
    }
    if let Some(on) = keep.create.or_else(|| page.handler("onCreate")) {
        new = new.on_create(move |_, _| on.call(()));
    }
    if let Some(on) = keep.cancel.or_else(|| page.handler("onCancel")) {
        new = new.on_cancel(move |_, _| on.call(()));
    }
    new
}

fn press(on: Handler) -> Then {
    Rc::new(move |_, _| on.call(()))
}

fn words(props: &Props, key: &str) -> Option<OnWords> {
    let on = props.handler(key)?;
    Some(Rc::new(
        move |id: &SharedString, _: &mut Window, _: &mut App| on.call([id.to_string()]),
    ))
}

#[derive(Clone)]
struct Kept {
    name: String,
    ink: Value,
    folders: Vec<Value>,
}

/// The folders `Forming` adds by their ids, as the story names them.
fn known(id: &str) -> Option<Value> {
    let (name, place, host, brand, remote) = match id {
        "app" => (
            "northwind-app",
            "app",
            "GitHub",
            "github",
            "northwind-co/app",
        ),
        "api" => (
            "northwind-api",
            "api",
            "GitHub",
            "github",
            "northwind-co/api",
        ),
        "ops" => ("northwind-ops", "ops", "GitLab", "gitlab", "northwind/ops"),
        _ => return None,
    };
    Some(json!({
        "id": id,
        "name": name,
        "where": format!("~/code/northwind/{place}"),
        "host": { "name": host, "brand": brand },
        "remote": remote,
    }))
}

fn forming(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let rendered = props
        .rendered_props(MODULE)
        .expect("Forming renders a NewProject");
    let first = Kept {
        name: props.str("name").unwrap_or_default().to_owned(),
        ink: props.get("ink").unwrap_or_else(|| json!("rose")),
        folders: props.get("folders").unwrap_or_default(),
    };
    let kept = window.use_keyed_state((props.id(), "forming"), cx, |_, _| first);
    let now = kept.read(cx).clone();
    let mut given = given(&rendered);
    let left = |list: &Value| -> Value {
        (all(list))
            .filter(|one| !now.folders.iter().any(|folder| folder["id"] == one["id"]))
            .cloned()
            .collect::<Vec<_>>()
            .into()
    };
    // `FOUND` is what was given before anything was added.
    let found = given["found"].clone();
    let trimmed = now.name.trim();
    given["name"] = json!(now.name);
    given["ink"] = now.ink.clone();
    given["folders"] = json!(now.folders);
    given["found"] = json!({
        "like": (!trimmed.is_empty()).then_some(trimmed),
        "first": left(&found["first"]),
        "more": left(&found["more"]),
    });
    let (named, inked, added, removed) = (kept.clone(), kept.clone(), kept.clone(), kept.clone());
    let keep = Keep {
        name: Some(Rc::new(
            move |typed: &SharedString, window: &mut Window, cx: &mut App| {
                named.update(cx, |kept, _| kept.name = typed.to_string());
                window.refresh();
            },
        )),
        ink: Some(Rc::new(
            move |ink: ProjectInk, window: &mut Window, cx: &mut App| {
                inked.update(cx, |kept, _| kept.ink = json!(ink.as_str()));
                window.refresh();
            },
        )),
        add: Some(Rc::new(
            move |id: &SharedString, window: &mut Window, cx: &mut App| {
                if let Some(folder) = known(id) {
                    added.update(cx, |kept, _| kept.folders.push(folder));
                    window.refresh();
                }
            },
        )),
        remove: Some(Rc::new(
            move |id: &SharedString, window: &mut Window, cx: &mut App| {
                removed.update(cx, |kept, _| {
                    kept.folders.retain(|folder| folder["id"] != id.as_ref());
                });
                window.refresh();
            },
        )),
        create: props.handler("onCreate"),
        start_fresh: props.handler("onStartFresh"),
        cancel: props.handler("onCancel"),
    };
    drawn(&rendered, props, &given, keep).into_any_element()
}
