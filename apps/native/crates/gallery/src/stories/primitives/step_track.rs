//! `primitives/StepTrack`: `<StepTrack steps status? labels? fresh? />`.

use althar_kit::{
    foundations::TaskStatus,
    primitives::{StepTrack, TrackItem},
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/StepTrack/StepTrack.tsx",
        "StepTrack",
        step_track,
    );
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
