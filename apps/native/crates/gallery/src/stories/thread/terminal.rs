//! `thread/Terminal`: `<Terminal command? printedBy? lines earlier? omitted? exit? live? loading? error? failure?
//! flush?>`.

use althar_kit::css::El;
use althar_kit_thread::{part::IntoEl as _, terminal::Terminal};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

const TERMINAL: &str = "src/thread/Terminal/Terminal.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(TERMINAL, "Terminal", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut terminal = Terminal::new(props.id(), props.get("lines").unwrap_or_default())
        .earlier(props.get("earlier").unwrap_or_default())
        .loading(props.bool("loading"))
        .flush(props.bool("flush"));
    if let Some(command) = props.str("command") {
        terminal = terminal.command(command.to_owned());
    }
    if let Some(command) = props.str("printedBy") {
        terminal = terminal.printed_by(command.to_owned());
    }
    if let Some(omitted) = props.get::<f64>("omitted") {
        terminal = terminal.omitted(omitted);
    }
    if let Some(exit) = props.get::<f64>("exit") {
        terminal = terminal.exit(exit);
    }
    if let Some(live) = props.str("live") {
        terminal = terminal.live(live.to_owned());
    }
    if let Some(error) = props.str("error") {
        terminal = terminal.error(error.to_owned());
    }
    if let Some(failure) = props.str("failure") {
        terminal = terminal.failure(failure.to_owned());
    }
    let terminal = terminal.into_el(window, cx);
    // The frame's `data-term`, which the terminal's dark finish reads from above it (`[data-term='dark'] .term`).
    match props.attr("data-term") {
        Some(term) => El::new()
            .style("display", "contents")
            .attr("data-term", term.to_string())
            .child(terminal),
        None => terminal,
    }
}
