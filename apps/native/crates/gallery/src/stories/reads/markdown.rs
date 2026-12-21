//! `thread/Markdown`: `<Markdown source from? to? size? headingLevel? streaming? />`.

use althar_kit_reads::markdown::{Markdown, MarkdownProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Markdown/Markdown.tsx", "Markdown", markdown);
}

fn markdown(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Markdown::from_props(props.id(), props.de::<MarkdownProps>()).into_any_element()
}
