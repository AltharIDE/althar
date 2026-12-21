//! `thread/Reviewer/Reviewer`: `<Reviewer verdict findings onOpen? said? />`.

use althar_kit_thread::reviewer::{Reviewer, ReviewerProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Reviewer/Reviewer.tsx", "Reviewer", reviewer);
}

fn reviewer(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut reviewer = Reviewer::new(props.id(), props.de::<ReviewerProps>());
    if let Some(open) = props.handler("onOpen") {
        reviewer = reviewer.on_open(move |at, _, _| open.call((at,)));
    }
    reviewer.into_any_element()
}
