//! `foundations/Tokens`: the stories' own swatches, type and materials, drawn from their first render, with the two
//! rules their module sets on what is inside a class (`.type p`, `.material code`).

use gpui_kit::{AnyElement, App, Window};

use super::{local_rewritten, local_with, rest_boxed};
use crate::tree::{Props, Registry};

const STORIES: &str = "src/foundations/Tokens/Tokens.stories.tsx";

const CSS: [(&str, &str); 10] = [
    (
        "src/foundations/Tokens/Tokens.stories.module.css#groups",
        "display: grid; gap: 24px",
    ),
    (
        "src/foundations/Tokens/Tokens.stories.module.css#title",
        "margin: 0 0 10px; font: 500 10.5px/1 var(--mono); letter-spacing: 0.06em; text-transform: uppercase; \
         color: var(--t-3)",
    ),
    (
        "src/foundations/Tokens/Tokens.stories.module.css#swatches",
        // `repeat(auto-fill, minmax(200px, 1fr))`, which the gallery's grid doesn't read: four tracks, as it makes in
        // the 868px the frame gives these swatches in every capture.
        "display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; margin: 0; padding: 0; \
         list-style: none",
    ),
    (
        "src/foundations/Tokens/Tokens.stories.module.css#swatch",
        // Its chip spans both rows, which the gallery's grid can't: the name and its note are one cell, a column
        // with the rows' gap (`Colours`).
        "display: grid; grid-template-columns: 32px minmax(0, 1fr); gap: 2px 10px; align-items: center; \
         align-content: center; padding: 10px; border-radius: var(--r-lg); background: var(--n-1); \
         box-shadow: inset 0 0 0 1px var(--line)",
    ),
    (
        "src/foundations/Tokens/Tokens.stories.module.css#chip",
        "width: 32px; height: 32px; border-radius: 8px; box-shadow: inset 0 0 0 1px var(--line-2)",
    ),
    (
        "src/foundations/Tokens/Tokens.stories.module.css#name",
        "font: 12px var(--mono); color: var(--t-1)",
    ),
    (
        "src/foundations/Tokens/Tokens.stories.module.css#note",
        "font-size: 11.5px; color: var(--t-3)",
    ),
    (
        "src/foundations/Tokens/Tokens.stories.module.css#type",
        "display: flex; flex-direction: column; gap: 12px",
    ),
    (
        "src/foundations/Tokens/Tokens.stories.module.css#materials",
        "display: flex; flex-wrap: wrap; gap: 16px; margin: 0; padding: 0; list-style: none",
    ),
    (
        "src/foundations/Tokens/Tokens.stories.module.css#material",
        "display: grid; place-items: center; width: 120px; height: 72px; border-radius: var(--r-lg); \
         background: var(--n-1); font-size: 11px; color: var(--t-3)",
    ),
];

pub fn register(registry: &mut Registry) {
    for (class, css) in CSS {
        registry.class(class, css);
    }
    registry.local(STORIES, "Colours", colours);
    registry.local(STORIES, "Type", type_);
    registry.local(STORIES, "Materials", materials);
}

/// Each swatch's name and note beside its chip, which spans their two rows.
fn colours(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    local_rewritten(props, "Colours", |renders| {
        rest_boxed(
            renders,
            "src/foundations/Tokens/Tokens.stories.module.css#swatch",
            &[
                ("display", "flex"),
                ("flexDirection", "column"),
                ("rowGap", "2px"),
                ("minWidth", "0"),
            ],
        )
    })
}

/// `.type p { margin: 0 }`.
fn type_(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    local_with(
        props,
        "Type",
        "src/foundations/Tokens/Tokens.stories.module.css#type",
        "p",
        &[("margin", "0")],
    )
}

/// `.material code { font-family: var(--mono) }`.
fn materials(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    local_with(
        props,
        "Materials",
        "src/foundations/Tokens/Tokens.stories.module.css#material",
        "code",
        &[("fontFamily", "var(--mono)")],
    )
}
