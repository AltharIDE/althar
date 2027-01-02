//! `dock/AcceptPeek`: `<AcceptPeek title because? repo number host url lead reviewers? files checks onAccept
//! onBypassQueue? onSendBack unpushed? onPush? going? pushing? held? onShip? shipping? onOpenFile? accepting?
//! standing? sendingBack? error? />`.

use althar_kit_dock::{AcceptPeek, AcceptPeekProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::stories::primitives::problem::problem_words;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/dock/AcceptPeek/AcceptPeek.tsx",
        "AcceptPeek",
        accept_peek,
    );
}

fn accept_peek(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut peek = AcceptPeek::new(props.id(), props.de::<AcceptPeekProps>());
    if let Some(on) = props.handler("onAccept") {
        peek = peek.on_accept(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onBypassQueue") {
        peek = peek.on_bypass_queue(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onPush") {
        peek = peek.on_push(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onShip") {
        peek = peek.on_ship(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onSendBack") {
        peek = peek.on_send_back(move |note, _, _| on.call(note.to_string()));
    }
    if let Some(on) = props.handler("onOpenFile") {
        peek = peek.on_open_file(move |path, _, _| on.call(path.to_string()));
    }
    if let Some(error) = problem_words(props, "error") {
        peek = peek.error(error);
    }
    peek.into_any_element()
}
