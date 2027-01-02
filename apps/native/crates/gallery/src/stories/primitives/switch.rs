//! `primitives/Switch`: `<Switch checked label? disabled? onChange>`.

use althar_kit::primitives::{Switch, SwitchProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/Switch/Switch.tsx", "Switch");
    registry.component("src/primitives/Switch/Switch.tsx", "Switch", switch);
    registry.inline(STORIES, "Kept");
    registry.local(STORIES, "Kept", kept);
}

const STORIES: &str = "src/primitives/Switch/Switch.stories.tsx";

/// `Kept`: a switch that keeps what it is turned to, as its `useState` does, and says each turn.
fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let switch_props = props.de::<SwitchProps>();
    let on = window.use_keyed_state((props.id(), "on"), cx, |_, _| switch_props.checked);
    let checked = *on.read(cx);
    let on_change = props.handler("onChange");
    Switch::new(props.id(), checked)
        .props(SwitchProps {
            checked,
            ..switch_props
        })
        .on_change(move |checked, window, cx| {
            on.update(cx, |on, _| *on = checked);
            window.refresh();
            if let Some(on_change) = &on_change {
                on_change.call(checked);
            }
        })
        .into_any_element()
}

fn switch(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let switch_props = props.de::<SwitchProps>();
    let mut switch = Switch::new(props.id(), switch_props.checked).props(switch_props);
    if let Some(on_change) = props.handler("onChange") {
        switch = switch.on_change(move |checked, _, _| on_change.call(checked));
    }
    switch.into_any_element()
}
