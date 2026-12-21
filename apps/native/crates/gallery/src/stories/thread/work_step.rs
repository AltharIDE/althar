//! `thread/WorkStep`: `<WorkStep stamp tone? title? action?>{words}</WorkStep>`.

use althar_kit::css::El;
use althar_kit_thread::{
    part::IntoEl as _,
    work_step::{Tone, WorkStep},
};
use gpui_kit::{App, IntoElement, Window};

use super::flow::{Piece, pieces, put, says};
use crate::tree::{Props, Registry};

const STEP: &str = "src/thread/WorkStep/WorkStep.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(STEP, "WorkStep", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut step = WorkStep::new(props.id(), props.text("stamp"))
        .tone(props.get::<Tone>("tone").unwrap_or_default());
    if let Some(title) = props.str("title") {
        step = step.title(title.to_owned());
    }
    if let Some(action) = props.at("action") {
        let press = action.handler("onPress");
        step = step.action(action.text("label"), action.bool("busy"), move |_, _| {
            if let Some(press) = &press {
                press.call(());
            }
        });
    }
    // Its words as React renders them: `<strong>` and `<code>` are elements of the span's tree, which
    // `.words strong` and `.words code` read.
    let mut made: Vec<Piece> = Vec::new();
    for node in props.nodes("children") {
        let tag = node.element().and_then(|element| match &*element.name {
            "strong" => Some("strong"),
            "code" => Some("code"),
            "em" => Some("em"),
            "b" => Some("b"),
            _ => None,
        });
        match (node.text(), tag) {
            (Some(text), _) => made.push(Piece::Text(text)),
            (None, Some(tag)) => {
                made.push(Piece::Part(Box::new(El::new().tag(tag).text(says(&node)))))
            }
            _ => made.extend(pieces(vec![node], window, cx)),
        }
    }
    step.said_with(move |words| put(words, made))
        .into_el(window, cx)
}
