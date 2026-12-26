//! `primitives/InkSwatches`: `<InkSwatches value onChange inks? taken? text? />`.

use std::collections::BTreeMap;

use althar_kit::{foundations::ProjectInk, primitives::InkSwatches};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};
use serde::Deserialize;

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/InkSwatches/InkSwatches.tsx",
        "InkSwatches",
        ink_swatches,
    );
}

/// `text`: the words it overrides.
#[derive(Deserialize, Default)]
struct Text {
    label: Option<String>,
}

fn ink_swatches(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    // Kept by the story's own component where it holds the choice.
    let held = props.held("value", "onChange", window, cx);
    let value = held
        .as_ref()
        .and_then(|held| held.read(cx).clone())
        .and_then(|ink| {
            ProjectInk::ALL
                .into_iter()
                .find(|each| each.as_str() == &*ink)
        })
        .or_else(|| props.get::<ProjectInk>("value"))
        .unwrap_or(ProjectInk::Rose);
    let mut swatches = InkSwatches::new(props.id(), value);
    // Given as the story says them; its default, every ink, is the component's own.
    let listed = props.raw("inks").is_some_and(|inks| inks.array().is_some());
    if let Some(inks) = listed
        .then(|| props.get::<Vec<ProjectInk>>("inks"))
        .flatten()
    {
        swatches = swatches.inks(inks);
    }
    if let Some(taken) = props.get::<BTreeMap<String, String>>("taken") {
        swatches = swatches.taken(taken.into_iter().filter_map(|(ink, whose)| {
            let ink = ProjectInk::ALL
                .into_iter()
                .find(|each| each.as_str() == ink)?;
            Some((ink, SharedString::from(whose)))
        }));
    }
    if let Some(label) = props.get::<Text>("text").and_then(|text| text.label) {
        swatches = swatches.label(label);
    }
    if let Some(on_change) = props.handler("onChange") {
        swatches = swatches.on_change(move |ink, window, cx| {
            on_change.call(ink.as_str());
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(ink.as_str().into()));
                window.refresh();
            }
        });
    }
    swatches.into_any_element()
}
