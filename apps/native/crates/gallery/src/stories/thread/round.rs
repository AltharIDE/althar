//! `thread/Round`: `<Round model signed? at? part? copy?>{children}</Round>`.

use althar_kit::{css::El, primitives::ModelInfo};
use althar_kit_thread::{part::IntoEl as _, round::Round};
use gpui_kit::{App, IntoElement, Window};

use super::flow::held;
use crate::tree::{Props, Registry};

const ROUND: &str = "src/thread/Round/Round.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(ROUND, "Round", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let model = props.get::<ModelInfo>("model").unwrap_or_default();
    let mut round = Round::new(props.id(), model).held(held(props.nodes("children"), window, cx));
    if let Some(signed) = props.at("signed") {
        if let Some(mark) = signed.node("mark") {
            round = round.signed(signed.text("voice"), mark);
        }
    }
    if let Some(at) = props.str("at") {
        round = round.at(at.to_owned());
    }
    if let Some(part) = props.str("part") {
        round = round.part(part.to_owned());
    }
    if let Some(copy) = props.str("copy") {
        round = round.copy(copy.to_owned());
    }
    round.into_el(window, cx)
}
