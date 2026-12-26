//! `composer/PlacePick`: `<PlacePick value projects computer? onChange />` and `<Pickers>…</Pickers>`, and the home's
//! `ChatModel` beside it (`fixtures/home/HomeAsk.tsx`): who answers, as the window wires its pins.

use std::rc::Rc;

use althar_kit::primitives::ModelInfo;
use althar_kit_composer::{
    composer::{Composer, ComposerHandlers, ComposerProps},
    model_pick::{ModelPick, ModelPickProps, Opens},
    place_pick::{Pickers, PlacePick, PlacePickProps},
};
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Window};

use super::model_pick::{DEFAULT_PINS, effort_for, models};
use crate::tree::{Props, Registry};

const STORIES: &str = "src/composer/PlacePick/PlacePick.stories.tsx";
const PLACE_PICK: &str = "src/composer/PlacePick/PlacePick.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(PLACE_PICK, "PlacePick", place_pick);
    registry.inline(PLACE_PICK, "PlacePick");
    registry.component(PLACE_PICK, "Pickers", pickers);
    registry.component("src/fixtures/home/HomeAsk.tsx", "ChatModel", chat_model);
    registry.inline("src/fixtures/home/HomeAsk.tsx", "ChatModel");
    registry.local(STORIES, "InTheComposer", in_the_composer);
}

pub fn place_pick(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let place = PlacePick::new(props.id(), props.de::<PlacePickProps>());
    match props.handler("onChange") {
        Some(on) => place.on_change(move |next, _, _| on.call(next.map(|next| next.to_string()))),
        None => place,
    }
    .into_any_element()
}

pub fn pickers(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut row = Pickers::new();
    for picker in props.children() {
        row = row.child(picker);
    }
    row.into_any_element()
}

/// What `ChatModel` keeps: the model in use and the effort this chat moved to.
#[derive(Clone, Default)]
struct Kept {
    id: SharedString,
    effort: Option<SharedString>,
}

/// `ChatModel`: who answers, the person's pins.
fn chat_model(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    chat_pick(props.id(), Opens::default(), window, cx).into_any_element()
}

pub fn chat_pick(id: ElementId, placement: Opens, window: &mut Window, cx: &mut App) -> ModelPick {
    let kept = window.use_keyed_state(id.clone(), cx, |_, _| Kept {
        id: "claude-opus-5".into(),
        effort: None,
    });
    let now = kept.read(cx).clone();
    let list = models();
    let find = |id: &str| -> ModelInfo {
        list.iter()
            .find(|x| x.id.as_ref() == id)
            .cloned()
            .unwrap_or_default()
    };
    let current = find(&now.id);
    let default = effort_for(&current, &Default::default());
    let pinned: Vec<ModelInfo> = DEFAULT_PINS.iter().map(|id| find(id)).collect();
    let (change, effort) = (kept.clone(), kept);
    ModelPick::new(
        (id, "pick"),
        ModelPickProps {
            model: current,
            pinned,
            effort: now.effort.clone().or(default.clone()),
            default_effort: default,
            owner: "Chat".into(),
            count: Some(list.len() as f64),
            placement,
            ..ModelPickProps::default()
        },
    )
    .on_change(move |next, _, cx| {
        change.update(cx, |kept, _| {
            kept.id = next;
            kept.effort = None;
        })
    })
    .on_effort(move |level, _, cx| effort.update(cx, |kept, _| kept.effort = Some(level)))
}

/// `InTheComposer`: the place kept as the story's `useState` keeps it, and what is written.
fn in_the_composer(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let de = props.de::<PlacePickProps>();
    let value = window.use_keyed_state((id.clone(), "value"), cx, |_, _| de.value.clone());
    let draft = window.use_keyed_state((id.clone(), "draft"), cx, |_, _| SharedString::default());
    let story_change = props.handler("onChange");
    let place = PlacePick::new(
        (id.clone(), "place"),
        PlacePickProps {
            value: value.read(cx).clone(),
            ..de
        },
    )
    .on_change({
        let value = value.clone();
        move |next, window, cx| {
            value.update(cx, |value, _| *value = next.clone());
            if let Some(on) = &story_change {
                on.call(next.map(|next| next.to_string()));
            }
            window.refresh();
        }
    });
    let picker = Pickers::new().child(place).child(chat_pick(
        (id.clone(), "chat").into(),
        Opens::default(),
        window,
        cx,
    ));
    let (change, submit) = (draft.clone(), draft.clone());
    Composer::new(
        (id, "composer"),
        ComposerProps {
            value: draft.read(cx).clone(),
            placeholder: "Ask anything".into(),
            ..ComposerProps::default()
        },
    )
    .handlers(ComposerHandlers {
        on_change: Some(Rc::new(move |next, window, cx| {
            change.update(cx, |draft, _| *draft = next);
            window.refresh();
        })),
        on_submit: Some(Rc::new(move |_, window, cx| {
            submit.update(cx, |draft, _| *draft = SharedString::default());
            window.refresh();
        })),
        ..ComposerHandlers::default()
    })
    .picker(picker)
    .into_any_element()
}
