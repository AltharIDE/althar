//! `setup/ProjectPulse`: `<ProjectPulse name seed ink taken? onRename onInk days since? today? defaultPointed? error? />`,
//! and its stories' `Kept`, which shows a new name or ink at once as a consumer does, and `Page`, a settings page's
//! width.

use althar_kit_setup::project_pulse::{ProjectPulse, ProjectPulseProps};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/ProjectPulse/ProjectPulse.tsx";
const STORIES: &str = "src/setup/ProjectPulse/ProjectPulse.stories.tsx";

pub fn register(registry: &mut Registry) {
    // "Surprise me" lands where the web's capture has it land.
    althar_kit_setup::project_pulse::ink_strip::pin_rolls();
    registry.component(MODULE, "ProjectPulse", project_pulse);
    registry.local(STORIES, "Kept", kept);
    registry.local(STORIES, "Page", page);
}

fn project_pulse(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let given = props.de::<ProjectPulseProps>();
    let mut pulse = ProjectPulse::new(props.id(), given);
    if let Some(on_rename) = props.handler("onRename") {
        pulse = pulse.on_rename(move |name, _, _| on_rename.call((name.to_string(),)));
    }
    if let Some(on_ink) = props.handler("onInk") {
        pulse = pulse.on_ink(move |ink, _, _| on_ink.call((ink.as_str(),)));
    }
    pulse.into_any_element()
}

/// `Kept`: a new name or ink is shown at once, and the story hears of it.
fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let given = props.de::<ProjectPulseProps>();
    let name = window.use_keyed_state((props.id(), "name"), cx, |_, _| given.name.clone());
    let ink = window.use_keyed_state((props.id(), "ink"), cx, |_, _| given.ink);
    let now = ProjectPulseProps {
        name: name.read(cx).clone(),
        ink: *ink.read(cx),
        ..given
    };
    let (on_rename, on_ink) = (props.handler("onRename"), props.handler("onInk"));
    ProjectPulse::new(props.id(), now)
        .on_rename(move |next, window, cx| {
            let next = next.clone();
            if let Some(on_rename) = &on_rename {
                on_rename.call((next.to_string(),));
            }
            name.update(cx, |name, cx| {
                *name = next;
                cx.notify();
            });
            window.refresh();
        })
        .on_ink(move |next, window, cx| {
            if let Some(on_ink) = &on_ink {
                on_ink.call((next.as_str(),));
            }
            ink.update(cx, |ink, cx| {
                *ink = next;
                cx.notify();
            });
            window.refresh();
        })
        .into_any_element()
}

/// `Page`: at a settings page's width.
fn page(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(px(720.))
        .max_w_full()
        .children(props.children())
        .into_any_element()
}
