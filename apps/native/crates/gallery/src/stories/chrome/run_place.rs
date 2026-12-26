//! `chrome/RunPlace`: `<RunPlacePicker current places remote note? problem? onCreate? createFrom? repositories? hosts?
//! onConnect? searching? query? defaultQuery? onQueryChange? onPick open? defaultOpen? onOpenChange?>`.

use althar_kit_chrome::run_place::{RunPlacePicker, RunPlaceProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/RunPlace/RunPlace.tsx",
        "RunPlacePicker",
        run_place,
    );
}

fn run_place(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut picker = RunPlacePicker::new(props.id(), props.de::<RunPlaceProps>());
    if let Some(on) = props.handler("onPick") {
        picker = picker.on_pick(move |place, _, _| on.call([place]));
    }
    if let Some(on) = props.handler("onCreate") {
        picker = picker.on_create(move |branch, repository, _, _| on.call((branch, repository)));
    }
    if let Some(on) = props.handler("onConnect") {
        picker = picker.on_connect(move |host, _, _| on.call([host]));
    }
    if let Some(on) = props.handler("onQueryChange") {
        picker = picker.on_query_change(move |query, _, _| on.call([query]));
    }
    if let Some(on) = props.handler("onOpenChange") {
        picker = picker.on_open_change(move |open, _, _| on.call([open]));
    }
    picker.into_any_element()
}
