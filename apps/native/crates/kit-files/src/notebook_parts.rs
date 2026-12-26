//! A notebook's code as numbered lines, which the web draws with the thread's `CodeLines`.

use althar_kit::ActiveTheme as _;
use althar_kit::css::{El, Module, el};
use gpui_kit::{App, ElementId, SharedString, Window};

static CODE: Module = Module::new("thread/Code/Code.module.css");

/// A colour as CSS writes it.
fn css(colour: gpui_kit::Hsla) -> String {
    let rgba: gpui_kit::Rgba = colour.into();
    format!(
        "rgba({}, {}, {}, {})",
        (rgba.r * 255.).round(),
        (rgba.g * 255.).round(),
        (rgba.b * 255.).round(),
        rgba.a
    )
}

/// Code as numbered lines, in the colours of the language its path says.
pub fn code_lines(id: &ElementId, text: &str, path: &str, window: &mut Window, cx: &mut App) -> El {
    let shared: SharedString = text.to_owned().into();
    let tokens =
        althar_kit::code::syntax::tokens((id.clone(), "tokens"), Some(&shared), path, window, cx);
    let palette = althar_kit::code::Palette::of(cx.theme().tokens);
    let mut lines = el(&CODE, "lines").tag("pre");
    let mut chunk = el(&CODE, "chunk").tag("span");
    for (at, line) in text.split('\n').enumerate() {
        let mut words = el(&CODE, "text").tag("span");
        match tokens.as_ref().and_then(|tokens| tokens.get(at)) {
            Some(runs) => {
                for (piece, style) in althar_kit::code::stretches(line, runs) {
                    let mut one = El::new().tag("span");
                    if let Some(ink) = style.ink {
                        one = one.style("color", css(palette.colour(ink)));
                    }
                    if style.italic {
                        one = one.style("font-style", "italic");
                    }
                    if style.bold {
                        one = one.style("font-weight", "650");
                    }
                    words = words.child(one.text(piece.to_owned()));
                }
            }
            None => words = words.text(line.to_owned()),
        }
        chunk = chunk.child(
            el(&CODE, "line")
                .tag("span")
                .child(
                    el(&CODE, "n")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .text((at + 1).to_string()),
                )
                .child(words),
        );
    }
    lines = lines.child(chunk);
    lines
}
