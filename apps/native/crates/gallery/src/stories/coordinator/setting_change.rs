//! `coordinator/SettingChange`: `<SettingChange section project moves state words? why? said? onAnswer? onUndo? busy? />`,
//! and the stories' own `Asking`, which keeps what was answered.

use althar_kit_coordinator::{SettingChange, SettingChangeProps, SettingChangeState};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/coordinator/SettingChange/SettingChange.tsx";
const STORIES: &str = "src/coordinator/SettingChange/SettingChange.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "SettingChange", setting_change);
    registry.local(STORIES, "Asking", asking);
}

fn built(props: &Props, change: SettingChange) -> SettingChange {
    let mut change = change;
    if let Some(on) = props.handler("onUndo") {
        change = change.on_undo(move |_, _| on.call(()));
    }
    change
}

fn setting_change(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut change = built(
        props,
        SettingChange::new(props.id(), props.de::<SettingChangeProps>()),
    );
    if let Some(on) = props.handler("onAnswer") {
        change = change.on_answer(move |yes, _, _| on.call(yes));
    }
    change.into_any_element()
}

fn asking(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let state =
        window.use_keyed_state((props.id(), "asking"), cx, |_, _| SettingChangeState::Asked);
    let mut data = props.de::<SettingChangeProps>();
    data.state = *state.read(cx);
    built(props, SettingChange::new(props.id(), data))
        .on_answer(move |yes, window, cx| {
            state.update(cx, |state, _| {
                *state = if yes {
                    SettingChangeState::Done
                } else {
                    SettingChangeState::Declined
                };
            });
            window.refresh();
        })
        .into_any_element()
}
