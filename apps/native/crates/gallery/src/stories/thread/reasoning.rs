//! `thread/Reasoning`: `<Reasoning took? source? summary? live? defaultOpen?>{words}</Reasoning>` and
//! `<Thinking took? slow?>{doing}</Thinking>`.

use althar_kit::css::El;
use althar_kit_thread::{
    part::IntoEl as _,
    reasoning::{Reasoning, thinking},
};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

const REASONING: &str = "src/thread/Reasoning/Reasoning.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(REASONING, "Reasoning", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component(REASONING, "Thinking", |props, window, cx| {
        thinking_part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut reasoning = Reasoning::new(props.id())
        .live(props.bool("live"))
        .default_open(props.bool("defaultOpen"));
    if let Some(took) = props.str("took") {
        reasoning = reasoning.took(took.to_owned());
    }
    if let Some(source) = props.str("source") {
        reasoning = reasoning.source(source.to_owned());
    }
    if let Some(summary) = props.str("summary") {
        reasoning = reasoning.summary(summary.to_owned());
    }
    for child in props.children() {
        reasoning = reasoning.child(child);
    }
    reasoning.into_el(window, cx)
}

pub fn thinking_part(props: &Props, _: &mut Window, _: &mut App) -> El {
    thinking(
        props.id(),
        props.str("children").map(|doing| doing.to_owned().into()),
        props.str("took").map(|took| took.to_owned().into()),
        props.bool("slow"),
    )
}
