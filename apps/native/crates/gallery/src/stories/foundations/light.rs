//! `foundations/Light`: `<Light height? motion? sink? onSunk? />` on its stage, and the story that sinks it and raises
//! it again (`Sinking`).

use althar_kit::{
    foundations::{Light, LightProps},
    primitives::{Button, ButtonSize, ButtonVariant},
};
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement, Styled, Window, div, px};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/foundations/Light/Light.tsx", "Light", light);
    registry.class(
        "src/foundations/Light/Light.stories.module.css#stage",
        "position: relative; height: 520px; overflow: hidden; background: var(--n-2)",
    );
    registry.class(
        "src/foundations/Light/Light.stories.module.css#row",
        "display: flex; gap: 8px; padding: 10px",
    );
    registry.local(
        "src/foundations/Light/Light.stories.tsx",
        "Sinking",
        sinking,
    );
}

fn light(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let light = Light::from_props(props.id(), props.de::<LightProps>());
    match props.handler("onSunk") {
        Some(sunk) => light.on_sunk(move |_, _| sunk.call(())).into_any_element(),
        None => light.into_any_element(),
    }
}

/// Where the story's light is: told to sink, and how many times it was raised again (its `key`, so each rise is a new
/// light).
#[derive(Default)]
struct Sinking {
    sink: bool,
    round: u32,
}

/// `Sinking`: Sink lays it down from the edges in, from wherever it stood; Rise again raises a new one. Its two parts
/// are drawn in a box the size of the stage, which holds them as the stage does.
fn sinking(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let state = window.use_keyed_state((id.clone(), "sinking"), cx, |_, _| Sinking::default());
    let (sink, round) = {
        let state = state.read(cx);
        (state.sink, state.round)
    };
    let sink_state = state.clone();
    let rise_state = state;
    div()
        .relative()
        .size_full()
        .child(
            div()
                .flex()
                .gap(px(8.))
                .p(px(10.))
                .child(
                    Button::new((id.clone(), "sink"), "Sink")
                        .size(ButtonSize::Small)
                        .on_click(move |_, _, cx| {
                            sink_state.update(cx, |state, cx| {
                                state.sink = true;
                                cx.notify();
                            })
                        }),
                )
                .child(
                    Button::new((id.clone(), "rise"), "Rise again")
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, _, cx| {
                            rise_state.update(cx, |state, cx| {
                                state.sink = false;
                                state.round += 1;
                                cx.notify();
                            })
                        }),
                ),
        )
        .child(Light::new(ElementId::from((id, format!("light-{round}")))).sink(sink))
        .into_any_element()
}
