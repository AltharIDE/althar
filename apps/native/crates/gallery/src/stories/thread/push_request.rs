//! `thread/PushRequest`: `<PushRequest where by? commits count? state? moved? blocked? at? onPush? pushing? onOpen? />`.

use althar_kit_thread::push_request::{PushRequest, PushRequestProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/PushRequest/PushRequest.tsx",
        "PushRequest",
        push_request,
    );
}

fn push_request(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut request = PushRequest::new(props.id(), props.de::<PushRequestProps>());
    if let Some(push) = props.handler("onPush") {
        request = request.on_push(move |_, _| push.call(()));
    }
    if let Some(open) = props.handler("onOpen") {
        request = request.on_open(move |_, _| open.call(()));
    }
    request.into_any_element()
}
