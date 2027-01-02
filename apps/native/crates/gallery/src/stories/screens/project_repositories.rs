//! `screens/ProjectRepositories`: `<ProjectRepositories … />`, and its stories' `Live`, as it starts.

use std::path::PathBuf;

use althar_kit::primitives::HeadingLevel;
use althar_kit_screens::ProjectRepositories;
use althar_kit_setup::repository_map::RepositoryMapProps;
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};
use serde_json::{Value, json};

use crate::tree::{Node, Props, Registry};

const MODULE: &str = "src/screens/ProjectRepositories/ProjectRepositories.tsx";
const STORIES: &str = "src/screens/ProjectRepositories/ProjectRepositories.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "ProjectRepositories", |props, _, _| {
        drawn(
            props,
            props.de::<RepositoryMapProps>(),
            props.nodes("cloning").pop(),
        )
        .into_any_element()
    });
    registry.local(STORIES, "Live", live);
}

/// The component with the story's words and handlers.
fn drawn(props: &Props, map: RepositoryMapProps, cloning: Option<Node>) -> ProjectRepositories {
    let mut screen = ProjectRepositories::new(props.id(), map)
        .adding(props.bool("adding"))
        .error(props.str("error").map(SharedString::from))
        .cloning(
            cloning.map(|part| move |_: &mut Window, _: &mut App| part.clone().into_any_element()),
        );
    if let Some(note) = props.str("note") {
        screen = screen.note(SharedString::from(note.to_string()));
    }
    if let Some(level) = props.get("headingLevel") {
        screen = screen.heading_level(heading(level));
    }
    if let Some(on) = props.handler("onAdd") {
        screen = screen.on_add(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onDrop") {
        screen = screen.on_drop(move |paths, _, _| on.call((files(paths),)));
    }
    if let Some(on) = props.handler("onClone") {
        screen = screen.on_clone(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpen") {
        screen = screen.on_open(move |id, _, _| on.call([id.to_string()]));
    }
    if let Some(on) = props.handler("onConnect") {
        screen = screen.on_connect(move |host, _, _| on.call([host.to_string()]));
    }
    screen
}

/// The files dropped, as a web `File` is said by its name.
pub(super) fn files(paths: &[PathBuf]) -> Vec<Value> {
    (paths.iter())
        .map(|path| json!({ "name": path.file_name().and_then(|name| name.to_str()) }))
        .collect()
}

fn heading(level: u8) -> HeadingLevel {
    match level {
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        _ => HeadingLevel::H2,
    }
}

/// `Live` before anything is pressed: two of the three, none being read. It has no play, so what it does after (chooses
/// one to clone, which waits a moment then joins them) is never drawn.
fn live(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut repositories: Vec<Value> = props.get("repositories").unwrap_or_default();
    repositories.truncate(2);
    let map = serde_json::from_value(json!({
        "repositories": repositories,
        "hosts": props.get::<Value>("hosts"),
        "reading": [],
        "focused": null,
    }))
    .expect("the map's props");
    drawn(props, map, None).into_any_element()
}
