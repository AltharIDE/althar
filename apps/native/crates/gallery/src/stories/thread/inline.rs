//! `thread/Inline`: `<FileRef path line? onOpen?>` and `<Cite n>{where the claim comes from}</Cite>`: parts that sit
//! in a line of running text.

use althar_kit::css::El;
use althar_kit_thread::{
    inline::{Cite, FileRef},
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::tree::{Props, Registry};

const INLINE: &str = "src/thread/Inline/Inline.tsx";

pub fn register(registry: &mut Registry) {
    registry.inline(INLINE, "FileRef");
    registry.inline(INLINE, "Cite");
    registry.component(INLINE, "FileRef", |props, window, cx| {
        file_ref(props, window, cx).into_any_element()
    });
    registry.component(INLINE, "Cite", |props, window, cx| {
        cite(props, window, cx).into_any_element()
    });
}

pub fn file_ref(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut file = FileRef::new(props.id(), props.text("path"));
    if let Some(line) = props.get::<f64>("line") {
        file = file.line(line);
    }
    if let Some(open) = props.handler("onOpen") {
        file = file.on_open(move |_, _| open.call(()));
    }
    file.into_el(window, cx)
}

pub fn cite(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let says: String = props
        .nodes("children")
        .iter()
        .map(|node| super::flow::says(node).to_string())
        .collect();
    // Each stands in the card's own column, 6px apart, as the web's card holds its words and what is bold among them.
    let card = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .children(props.children());
    Cite::new(
        props.id(),
        props.get::<f64>("n").unwrap_or_default(),
        card,
        says,
    )
    .into_el(window, cx)
}
