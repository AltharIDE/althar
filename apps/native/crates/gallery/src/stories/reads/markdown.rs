//! `thread/Markdown`: `<Markdown source from? to? size? headingLevel? streaming? />`, its diagrams as mermaid drew them
//! (`crates/gallery/data/diagrams.json`, by `bun run diagrams`).

use std::{collections::HashMap, path::Path, rc::Rc};

use althar_kit_reads::markdown::{Diagrams, DrawnDiagram, Markdown, MarkdownProps};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Task, Window};
use serde::Deserialize;

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Markdown/Markdown.tsx", "Markdown", markdown);
}

fn markdown(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Markdown::from_props(props.id(), props.de::<MarkdownProps>()).into_any_element()
}

/// As a part of what holds it, whose margins meet its blocks' own.
#[cfg(feature = "thread")]
pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> althar_kit::css::El {
    Markdown::from_props(props.id(), props.de::<MarkdownProps>()).into_el(window, cx)
}

/// One of the stories' diagrams in one theme: drawn, or mermaid's error.
#[derive(Deserialize)]
struct Entry {
    theme: SharedString,
    source: SharedString,
    error: Option<SharedString>,
    #[serde(flatten)]
    drawn: Option<DrawnDiagram>,
}

/// Draws the app's diagrams from what `bun run diagrams` drew; one it didn't draw says so, as one mermaid can't.
pub fn draw_diagrams(cx: &mut App) {
    let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/data/diagrams.json"));
    let read = std::fs::read(path).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
    let entries: Vec<Entry> =
        serde_json::from_slice(&read).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
    let drawn: Rc<HashMap<(bool, SharedString), Result<DrawnDiagram, SharedString>>> = Rc::new(
        entries
            .into_iter()
            .map(|entry| {
                let result = match (entry.error, entry.drawn) {
                    (Some(why), _) => Err(why),
                    (None, Some(drawn)) => Ok(drawn),
                    (None, None) => Err("Neither drawn nor refused".into()),
                };
                ((entry.theme == "dark", entry.source), result)
            })
            .collect(),
    );
    Diagrams::set(
        move |source, colours, _, _| {
            Task::ready(
                drawn
                    .get(&(colours.dark, source))
                    .cloned()
                    .unwrap_or_else(|| Err("Not drawn: run bun run diagrams".into())),
            )
        },
        cx,
    );
}
