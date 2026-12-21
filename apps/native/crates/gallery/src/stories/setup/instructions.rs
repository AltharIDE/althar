//! `setup/Instructions`: `<Instructions value changed onChange onSave onCancel limit error? />`, `InstructionsShown`,
//! and the stories' own `Held`, which keeps what is kept and what is being written as a consumer does.

use althar_kit_setup::{InSettingsPage, Instructions, InstructionsShown};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window, div, prelude::*};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/Instructions/Instructions.tsx";
const STORIES: &str = "src/setup/Instructions/Instructions.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "Instructions", instructions);
    registry.component(MODULE, "InstructionsShown", shown);
    registry.component(
        "src/setup/SettingParts/inSettingsPage.ts",
        "InSettingsPage",
        in_settings_page,
    );
    registry.local(STORIES, "Held", held);
}

fn in_settings_page(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    match props.children().into_iter().next() {
        Some(child) => InSettingsPage::provide(child).into_any_element(),
        None => div().into_any_element(),
    }
}

fn shown(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    InstructionsShown::new(props.id(), props.text("body")).into_any_element()
}

fn instructions(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut instructions = Instructions::new(
        props.id(),
        props.text("value"),
        props.get::<usize>("limit").unwrap_or(4000),
    )
    .changed(props.bool("changed"));
    if let Some(error) = props.get::<SharedString>("error") {
        instructions = instructions.error(error);
    }
    instructions.into_any_element()
}

/// What a consumer holds: what is kept, and what is written until it is saved.
struct Draft {
    kept: SharedString,
    draft: Option<SharedString>,
}

/// `Held`: `Instructions` over what is kept and what is being written; a draft is there from the first frame where the
/// story says it `changed`.
fn held(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let value = props.text("value");
    let changed = props.bool("changed");
    let state = window.use_keyed_state((props.id(), "held"), cx, |_, _| Draft {
        kept: value.clone(),
        draft: changed.then(|| format!("{value}\nAnd one more.").into()),
    });
    let (on_change, on_save, on_cancel) = (
        props.handler("onChange"),
        props.handler("onSave"),
        props.handler("onCancel"),
    );
    let held = state.read(cx);
    let shown = held.draft.clone().unwrap_or_else(|| held.kept.clone());
    let differs = held.draft.as_ref().is_some_and(|draft| *draft != held.kept);
    let mut instructions = Instructions::new(
        props.id(),
        shown,
        props.get::<usize>("limit").unwrap_or(4000),
    )
    .changed(differs)
    .on_change({
        let state = state.clone();
        move |value, _, cx| {
            state.update(cx, |held, cx| {
                held.draft = Some(value.clone());
                cx.notify();
            });
            if let Some(on) = &on_change {
                on.call(value.to_string());
            }
        }
    })
    .on_save({
        let state = state.clone();
        move |_, cx| {
            state.update(cx, |held, cx| {
                if let Some(draft) = held.draft.take() {
                    held.kept = draft.trim().to_owned().into();
                }
                cx.notify();
            });
            if let Some(on) = &on_save {
                on.call(());
            }
        }
    })
    .on_cancel(move |_, cx| {
        state.update(cx, |held, cx| {
            held.draft = None;
            cx.notify();
        });
        if let Some(on) = &on_cancel {
            on.call(());
        }
    });
    if let Some(error) = props.get::<SharedString>("error") {
        instructions = instructions.error(error);
    }
    instructions.into_any_element()
}
