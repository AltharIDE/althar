//! `dock/CallPeek`: `<CallPeek title because? detail? options evidence? releases? onRecord choice? defaultChoice?
//! onChoiceChange? recording? error? />`.

use althar_kit_dock::{CallPeek, CallPeekProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::stories::primitives::problem::problem_words;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/dock/CallPeek/CallPeek.tsx", "CallPeek", call_peek);
}

fn call_peek(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut peek = CallPeek::new(props.id(), props.de::<CallPeekProps>());
    if let Some(on) = props.handler("onRecord") {
        peek = peek.on_record(move |choice, _, _| on.call(choice.to_string()));
    }
    if let Some(on) = props.handler("onChoiceChange") {
        peek = peek.on_choice_change(move |choice, _, _| on.call(choice.to_string()));
    }
    if let Some(error) = problem_words(props, "error") {
        peek = peek.error(error);
    }
    peek.into_any_element()
}
