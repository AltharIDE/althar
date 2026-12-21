//! `thread/CheckoutAsk`: `<CheckoutAsk repository holdup files? untracked? midway? branch onAnswer text? />`.

use althar_kit_thread::checkout_ask::{CheckoutAsk, CheckoutAskProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/CheckoutAsk/CheckoutAsk.tsx",
        "CheckoutAsk",
        checkout_ask,
    );
}

fn checkout_ask(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut ask = CheckoutAsk::new(props.id(), props.de::<CheckoutAskProps>());
    if let Some(answer) = props.handler("onAnswer") {
        ask = ask.on_answer(move |choice, _, _| answer.call(choice.as_str()));
    }
    ask.into_any_element()
}
