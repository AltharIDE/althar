//! `thread/CheckoutAsk`: `<CheckoutAsk repository holdup files? untracked? midway? branch onAnswer />`.

use althar_kit_thread::checkout_ask::{CheckoutAnswer, CheckoutAsk, CheckoutAskProps};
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
    if let Some(on_answer) = props.handler("onAnswer") {
        ask = ask.on_answer(move |answer: CheckoutAnswer, _, _| on_answer.call(answer));
    }
    ask.into_any_element()
}
