//! `lib/code/syntax.tsx`'s `inked`: a line's stretches as the web renders its tokens, plain words as words and each
//! inked stretch a `<span style>` with its colour and face, the colour through `--code-<ink>` so a part can tint it (a
//! diff's green and red) as the web's `var(--code-<ink>, var(--syn-<ink>))` lets it.

use althar_kit::{
    code::{Ink, Run, Style, stretches},
    css::El,
};

/// The colour a stretch in `ink` takes, as `lib/code/shiki.ts`'s theme writes it.
pub fn ink_colour(ink: Ink) -> &'static str {
    match ink {
        Ink::Comment => "var(--code-comment, var(--syn-comment))",
        Ink::Punct => "var(--code-punct, var(--syn-punct))",
        Ink::Keyword => "var(--code-keyword, var(--syn-keyword))",
        Ink::String => "var(--code-string, var(--syn-string))",
        Ink::Fn => "var(--code-fn, var(--syn-fn))",
        Ink::Type => "var(--code-type, var(--syn-type))",
        Ink::Deleted => "var(--del-ink-2)",
        Ink::Inserted => "var(--add-ink-2)",
    }
}

/// A stretch of a line: its words, and its style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stretch {
    pub text: String,
    pub style: Style,
}

/// A line's stretches, from its runs where it has them, else the whole line plain.
pub fn stretches_of(line: &str, runs: Option<&[Run]>) -> Vec<Stretch> {
    match runs {
        // runs that don't spell the line, as a side cut short would give, leave it plain
        Some(runs) if runs.last().is_some_and(|run| run.end == line.len()) => stretches(line, runs)
            .filter(|(text, _)| !text.is_empty())
            .map(|(text, style)| Stretch {
                text: text.to_owned(),
                style,
            })
            .collect(),
        _ if line.is_empty() => Vec::new(),
        _ => vec![Stretch {
            text: line.to_owned(),
            style: Style::PLAIN,
        }],
    }
}

/// Adds `stretches` to `parent`, as the web's `inked(tokens)` renders them: plain ones as words, the rest each a span
/// in its colour and face. While they are `coming` each says it has a style of its own, which a diff's
/// `.line span[style]` fades it in from the line's ink by.
pub fn inked(mut parent: El, stretches: &[Stretch], coming: bool) -> El {
    for stretch in stretches {
        if stretch.style.is_plain() {
            parent = parent.text(stretch.text.clone());
            continue;
        }
        let mut span = El::new().tag("span");
        if coming {
            span = span.attr("style", "");
        }
        if let Some(ink) = stretch.style.ink {
            span = span.style("color", ink_colour(ink));
        }
        if stretch.style.italic {
            span = span.style("font-style", "italic");
        }
        if stretch.style.bold {
            span = span.style("font-weight", "650");
        }
        parent = parent.child(span.text(stretch.text.clone()));
    }
    parent
}
