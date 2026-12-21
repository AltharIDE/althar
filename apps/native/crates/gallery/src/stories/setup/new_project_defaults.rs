//! `setup/NewProjectDefaults`: `<NewProjectDefaults value onChange differs? />`, and its stories' `Rows`, which keeps
//! the choices as Settings keeps them.

use althar_kit_setup::new_project_defaults::{
    NEW_PROJECT_DEFAULT, NewProjectDefaults, NewProjectDefaultsValue,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::{
    data::Value,
    tree::{Props, Registry},
};

const MODULE: &str = "src/setup/NewProjectDefaults/NewProjectDefaults.tsx";
const STORIES: &str = "src/setup/NewProjectDefaults/NewProjectDefaults.stories.tsx";

/// The rows a `differs` prop can name.
const KEYS: [&str; 9] = [
    "end",
    "pushCommits",
    "postScreenshots",
    "resolveConflicts",
    "moveIssues",
    "usageLimit",
    "rotateAccounts",
    "accountStrategy",
    "afterMergeReview",
];

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "NewProjectDefaults", new_project_defaults);
    registry.local(STORIES, "Rows", rows);
}

fn new_project_defaults(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let value = props
        .get::<NewProjectDefaultsValue>("value")
        .unwrap_or_default();
    let mut rows = NewProjectDefaults::new(props.id(), value);
    if let Some(on) = props.handler("onChange") {
        rows = rows.on_change(move |change, _, _| on.call(change));
    }
    if let Some(differs) = props.at("differs") {
        for key in KEYS {
            if let Some(said) = differs.node(key) {
                rows = rows.differs(key, said);
                if let Some(value) = differs.raw(key) {
                    rows = rows.differs_said(key, words_of(value).trim().to_string());
                }
            }
        }
    }
    rows.into_any_element()
}

/// All a node says, as a browser reads its text: its words, and those of what it holds, in order.
fn words_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.to_string(),
        Value::Number(number) => number.to_string(),
        Value::Array(values) => values.iter().map(words_of).collect(),
        Value::Element(element) => element
            .props
            .get("children")
            .map(words_of)
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// `Rows`: one choice shows at once, and the story hears of it.
fn rows(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let start = props
        .get::<NewProjectDefaultsValue>("start")
        .unwrap_or(NEW_PROJECT_DEFAULT);
    let value = window.use_keyed_state((props.id(), "kept"), cx, |_, _| start);
    let now = *value.read(cx);
    let on = props.handler("onChange");
    NewProjectDefaults::new(props.id(), now)
        .on_change(move |change, _, cx| {
            if let Some(on) = &on {
                on.call(change);
            }
            value.update(cx, |value, cx| {
                *value = value.with(change);
                cx.notify();
            });
        })
        .into_any_element()
}
