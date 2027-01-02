//! `outputs/ChangeSet/ChangeTrack`: `<ChangeTrack stops review? actions? error? onReviewDiff? diffKey? onOpenFile?
//! folders? />`.

use althar_kit_outputs::{ChangeTrack, ChangeTrackProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::stories::primitives::problem::problem_words;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/outputs/ChangeSet/ChangeTrack.tsx",
        "ChangeTrack",
        change_track,
    );
}

fn change_track(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut track = props.placed(ChangeTrack::new(props.id(), props.de::<ChangeTrackProps>()));
    for (at, stop) in props.list("stops").iter().enumerate() {
        if let Some(parted) = stop.node("parted") {
            track = track.parted(at, parted);
        }
    }
    let actions = props.nodes("actions");
    if !actions.is_empty() {
        track = track.actions(actions.into_iter().map(IntoElement::into_any_element));
    }
    if let Some(error) = problem_words(props, "error") {
        track = track.error(error);
    }
    if let Some(on) = props.handler("onReviewDiff") {
        track = track.on_review_diff(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenFile") {
        track = track.on_open_file(move |path, _, _| on.call(path.to_owned()));
    }
    track.into_any_element()
}
