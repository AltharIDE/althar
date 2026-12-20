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

fn ink_swatches(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let value = props.get::<ProjectInk>("value").unwrap_or(ProjectInk::Rose);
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
        swatches = swatches.on_change(move |ink, _, _| on_change.call(ink.as_str()));
    }
    swatches.into_any_element()
}
