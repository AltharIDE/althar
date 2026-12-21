//! `dock/WorkPeek`: `<WorkPeek title note? status? steps? waiting? lead? />`, and `<SettledPeek title meta? />`.

use althar_kit_dock::{SettledPeek, WorkPeek, WorkPeekProps};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/dock/WorkPeek/WorkPeek.tsx", "WorkPeek", work_peek);
    registry.component(
        "src/dock/WorkPeek/WorkPeek.tsx",
        "SettledPeek",
        settled_peek,
    );
}

fn work_peek(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    WorkPeek::new(props.id(), props.de::<WorkPeekProps>()).into_any_element()
}

fn settled_peek(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let meta = props
        .str("meta")
        .map(|meta| SharedString::from(meta.to_owned()));
    SettledPeek::new(props.id(), props.text("title"), meta).into_any_element()
}
