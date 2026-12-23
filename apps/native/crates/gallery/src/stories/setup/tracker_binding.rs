//! `setup/TrackerBinding`: the tracker a project's issues go to, and where on it, as two rows of a setting list.

use althar_kit::css::El;
use althar_kit_setup::{ContainerChoice, SettingList, SettingRows, TrackerBinding, TrackerChoice};
use gpui_kit::{App, IntoElement, SharedString, Window};

use crate::tree::{Node, Props, Registry};

const MODULE: &str = "src/setup/TrackerBinding/TrackerBinding.tsx";
const STORIES: &str = "src/setup/TrackerBinding/TrackerBinding.stories.tsx";

pub fn register(registry: &mut Registry) {
    // Drawn on its own, in no list, as a fragment: its rows are side by side in the cell that holds them, each the
    // stage's child, so centred in it and set apart by its gap.
    registry.component(MODULE, "TrackerBinding", |props, window, cx| {
        let rows = Box::new(binding(props, false, window, cx)).rows(false, window, cx);
        El::new()
            .style("display", "flex")
            .style("align-items", "center")
            .style("column-gap", "8px")
            .children(rows)
            .into_any_element()
    });
    registry.local(STORIES, "Chosen", |props, window, cx| {
        SettingList::new()
            .rows(binding(props, true, window, cx))
            .into_any_element()
    });
}

/// The binding a node of a list's children is, whether the component itself or the story's `Chosen`, as the rows of
/// that list.
pub(super) fn rows_of(
    node: &Node,
    props: &Props,
    window: &mut Window,
    cx: &mut App,
) -> Option<Box<dyn SettingRows>> {
    let chosen = node
        .element()
        .is_some_and(|element| element.module().is_none() && &*element.name == "Chosen");
    match node.is(MODULE, "TrackerBinding") || chosen {
        true => Some(Box::new(binding(props, chosen, window, cx))),
        false => None,
    }
}

/// `Chosen` keeps the tracker and where on it as the person changes them: a tracker chosen clears where on it.
fn binding(props: &Props, keeps: bool, window: &mut Window, cx: &mut App) -> TrackerBinding {
    let given = props.get::<Option<SharedString>>("value").flatten();
    let given_container = props.get::<Option<ContainerChoice>>("container").flatten();
    let value = window.use_keyed_state((props.id(), "value"), cx, |_, _| given.clone());
    let container = window.use_keyed_state((props.id(), "container"), cx, |_, _| {
        given_container.clone()
    });
    let (now, now_container) = match keeps {
        true => (value.read(cx).clone(), container.read(cx).clone()),
        false => (given, given_container),
    };
    let mut binding = TrackerBinding::new(
        props.id(),
        props
            .get::<Vec<TrackerChoice>>("trackers")
            .unwrap_or_default(),
        now,
        now_container,
        props
            .get::<Option<Vec<ContainerChoice>>>("containers")
            .flatten(),
    )
    .gone(props.bool("gone"))
    .disabled(props.bool("disabled"));
    let heard = props.handler("onChange");
    let (kept, cleared) = (value, container.clone());
    binding = binding.on_change(move |tracker, _, cx| {
        if keeps {
            let tracker = tracker.clone();
            kept.update(cx, |value, cx| {
                *value = tracker;
                cx.notify();
            });
            cleared.update(cx, |container, cx| {
                *container = None;
                cx.notify();
            });
        }
        if let Some(heard) = &heard {
            heard.call(tracker.map(|tracker| tracker.to_string()));
        }
    });
    let heard = props.handler("onContainer");
    binding.on_container(move |picked, _, cx| {
        if keeps {
            let picked = picked.clone();
            container.update(cx, |container, cx| {
                *container = picked;
                cx.notify();
            });
        }
        if let Some(heard) = &heard {
            heard.call(picked.map(|one| serde_json::json!({ "id": one.id, "label": one.label })));
        }
    })
}
