//! `primitives/VisuallyHidden`: `<VisuallyHidden>{words}</VisuallyHidden>`, and its story's `Heard`, which shows a line
//! and, under it, the words a screen reader gets from it.

use althar_kit::{
    ActiveTheme, fonts::Family, primitives::VisuallyHidden, text::Typed as _, theme::colour,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use crate::{
    data::Value,
    tree::{Props, Registry},
};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/VisuallyHidden/VisuallyHidden.tsx",
        "VisuallyHidden",
        visually_hidden,
    );
    registry.local(
        "src/primitives/VisuallyHidden/VisuallyHidden.stories.tsx",
        "Heard",
        heard,
    );
}

fn visually_hidden(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    VisuallyHidden::new(props.text("children")).into_any_element()
}

/// `Heard`: a figure of the line as it shows (`font-size: 12.5px`), and its caption, the line's `textContent`, which
/// is what a screen reader gets: the words hidden from the eye too (`font: 11px var(--mono)`, the third ink).
fn heard(props: &Props, _: &mut Window, cx: &mut App) -> AnyElement {
    let theme = cx.theme().tokens;
    let mut read = String::new();
    if let Some(children) = props.raw("children") {
        text_content(children, &mut read);
    }
    div()
        .grid()
        .gap(px(6.))
        .mb(px(18.))
        .child(div().text_size(px(12.5)).children(props.children()))
        .child(
            div()
                .family(Family::Mono)
                .text_size(px(11.))
                // `font: 11px var(--mono)` sets the line back to `normal`: Chromium's line of JetBrains Mono at 11px is
                // 15px.
                .line_height(px(15.))
                .text_color(colour(theme.t_3))
                .child(format!("read as: “{}”", read.trim())),
        )
        .into_any_element()
}

/// What `textContent` reads of a node: its words, and those of everything in it, a component's `children` too.
fn text_content(value: &Value, words: &mut String) {
    match value {
        Value::String(text) => words.push_str(text),
        Value::Number(number) => words.push_str(&number.to_string()),
        Value::Array(items) => items.iter().for_each(|item| text_content(item, words)),
        Value::Element(element) => {
            if let Some(children) = element.props.get("children") {
                text_content(children, words);
            }
        }
        _ => {}
    }
}
