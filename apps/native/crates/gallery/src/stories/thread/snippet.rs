//! `thread/Snippet`: `<Snippet cmd>`.

use althar_kit::css::El;
use althar_kit_thread::{part::IntoEl as _, snippet::Snippet};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

const SNIPPET: &str = "src/thread/Snippet/Snippet.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(SNIPPET, "Snippet", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let snippet = Snippet::new(props.id(), props.text("cmd")).into_el(window, cx);
    // The frame's `data-term`, which the dark finish reads from above (`[data-term='dark'] .snippet`).
    match props.attr("data-term") {
        Some(term) => El::new()
            .style("display", "contents")
            .attr("data-term", term.to_string())
            .child(snippet),
        None => snippet,
    }
}
