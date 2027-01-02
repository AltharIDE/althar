//! `thread/Diff`: `<Diff lines label? path? oldNumbers? fold? picked? onPick? />`.

use althar_kit_reads::diff::{Diff, DiffProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Diff/Diff.tsx", "Diff", diff);
}

fn diff(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut diff = Diff::from_props(props.id(), props.de::<DiffProps>());
    if let Some(handler) = props.handler("onPick") {
        diff = diff.on_pick(move |at, extend, _, _| handler.call((at, extend)));
    }
    diff.into_any_element()
}
