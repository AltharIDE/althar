//! `primitives/StepTrack`: `<StepTrack steps status? labels? fresh? />`, and `FinishingAStep`'s render, which keeps
//! the step the task is on in `useState` as its button finishes it.

use althar_kit::{
    foundations::TaskStatus,
    primitives::{Button, StepTrack, TrackItem, track_of},
};
use gpui_kit::{AnyElement, App, Entity, IntoElement, ParentElement, Styled, Window, div, px};

use crate::tree::{Props, Registry};

/// The stories' steps (`STEPS`).
const STEPS: [&str; 5] = ["Triage", "Implement", "Review", "Verify", "Draft PR"];

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/StepTrack/StepTrack.tsx",
        "StepTrack",
        step_track,
    );
    registry.story("primitives-steptrack--finishing-a-step", finishing);
}

fn step_track(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let steps = props.get::<Vec<TrackItem>>("steps").unwrap_or_default();
    let mut track = StepTrack::new(props.id(), steps)
        .labels(props.bool("labels"))
        .fresh(props.bool("fresh"));
    if let Some(status) = props.get::<TaskStatus>("status") {
        track = track.status(status);
    }
    track.into_any_element()
}

/// `FinishingAStep`: a labelled track on the step its `useState` keeps, from the second, over a button that
/// finishes it and goes on to the next, round to the first; in a grid whose items start where it does
/// (`display: grid; gap: 16px; justify-items: start`), each as wide as what it holds.
fn finishing(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let at: Entity<usize> = window.use_keyed_state((id.clone(), "at"), cx, |_, _| 1);
    let now = *at.read(cx);
    let mut track =
        StepTrack::new((id.clone(), "track"), track_of(&STEPS, now, now, false)).labels(true);
    if let Some(status) = props.get::<TaskStatus>("status") {
        track = track.status(status);
    }
    let finish = Button::new((id, "finish"), "Finish the step").on_click(move |_, window, cx| {
        at.update(cx, |at, _| *at = (*at + 1) % STEPS.len());
        window.refresh();
    });
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(div().flex().child(track))
        .child(div().flex().child(finish))
        .into_any_element()
}
