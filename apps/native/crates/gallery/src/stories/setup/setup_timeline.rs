//! `setup/SetupTimeline`: `<SetupTimeline setup onChange onClear error? />`, and its stories' `Kept`, which keeps what
//! the person changes as the settings do once the runtime says so: theirs from then on.

use althar_kit_setup::setup_timeline::{
    FolderSetup, SetupBy, SetupLines, SetupTimeline, SetupTimelineProps,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde_json::json;

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/SetupTimeline/SetupTimeline.tsx";
const STORIES: &str = "src/setup/SetupTimeline/SetupTimeline.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "SetupTimeline", setup_timeline);
    registry.local(STORIES, "Kept", kept);
    registry.local(STORIES, "Pressed", pressed);
}

/// The setup as `onChange` is given it.
fn said(lines: &SetupLines) -> serde_json::Value {
    let list = |lines: &[gpui_kit::SharedString]| -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    };
    json!({ "copy": list(&lines.copy), "commands": list(&lines.commands), "teardown": list(&lines.teardown) })
}

fn setup_timeline(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let given = props.de::<SetupTimelineProps>();
    let mut timeline = SetupTimeline::new(props.id(), None).props(given);
    if let Some(on_change) = props.handler("onChange") {
        timeline = timeline.on_change(move |lines, _, _| on_change.call((said(lines),)));
    }
    if let Some(on_clear) = props.handler("onClear") {
        timeline = timeline.on_clear(move |_, _| on_clear.call(()));
    }
    timeline.into_any_element()
}

/// `Pressed`: its fourth line pressed, and held open.
fn pressed(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let given = props.de::<SetupTimelineProps>();
    SetupTimeline::new(props.id(), None)
        .props(given)
        .open_line(3)
        .on_change(|_, _, _| {})
        .on_clear(|_, _| {})
        .into_any_element()
}

fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let given = props.de::<SetupTimelineProps>();
    let setup = window.use_keyed_state((props.id(), "kept"), cx, |_, _| given.setup.clone());
    let now = setup.read(cx).clone();
    let (on_change, on_clear) = (props.handler("onChange"), props.handler("onClear"));
    let (changed, cleared) = (setup.clone(), setup);
    SetupTimeline::new(props.id(), None)
        .props(SetupTimelineProps {
            setup: now,
            ..given
        })
        .on_change(move |lines, window, cx| {
            if let Some(on_change) = &on_change {
                on_change.call((said(lines),));
            }
            let next = FolderSetup {
                copy: lines.copy.clone(),
                commands: lines.commands.clone(),
                teardown: Some(lines.teardown.clone()),
                by: Some(SetupBy::Person),
            };
            changed.update(cx, |setup, cx| {
                *setup = Some(next);
                cx.notify();
            });
            window.refresh();
        })
        .on_clear(move |window, cx| {
            if let Some(on_clear) = &on_clear {
                on_clear.call(());
            }
            cleared.update(cx, |setup, cx| {
                *setup = None;
                cx.notify();
            });
            window.refresh();
        })
        .into_any_element()
}
