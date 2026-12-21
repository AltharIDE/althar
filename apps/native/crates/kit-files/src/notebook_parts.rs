//! What a notebook's cells are drawn with: its words as Markdown and its code as numbered lines, which the web takes
//! from the thread's reading parts (`Markdown`, `CodeLines`). Until `althar-kit-reads` has them, a cell's words are
//! headings and paragraphs, and its code is plain numbered lines.

use althar_kit::ActiveTheme as _;
use althar_kit::css::{El, Module, el};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Window, div,
};

static MARKDOWN: Module = Module::new("thread/Markdown/Markdown.module.css");
static CODE: Module = Module::new("thread/Code/Code.module.css");

/// Words as Markdown: `#` headings and paragraphs.
pub fn markdown(id: &ElementId, source: &str) -> El {
    let mut md = el(&MARKDOWN, "md file");
    let mut paragraph: Vec<&str> = Vec::new();
    let flush = |md: El, paragraph: &mut Vec<&str>| -> El {
        if paragraph.is_empty() {
            return md;
        }
        let text = paragraph.join(" ");
        paragraph.clear();
        md.child(El::new().tag("p").text(text))
    };
    for line in source.lines() {
        let depth = line.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&depth) && line[depth..].starts_with(' ') {
            md = flush(md, &mut paragraph);
            let class = if depth == 1 { "title" } else { "heading" };
            let title = line[depth + 1..].trim().to_owned();
            md = md.child(
                el(&MARKDOWN, class)
                    .tag(["h3", "h3", "h4", "h5", "h6", "h6", "h6"][depth])
                    .on(div()
                        .id((id.clone(), format!("heading {}", title)))
                        .role(Role::Heading)
                        .aria_level((depth + 2).min(6))
                        .aria_label(title.clone()))
                    .observed()
                    .text(title),
            );
        } else if line.trim().is_empty() {
            md = flush(md, &mut paragraph);
        } else {
            paragraph.push(line.trim());
        }
    }
    flush(md, &mut paragraph)
}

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
