//! Code as the kit shows it (`packages/ui/src/lib/code`): its colours, and the commands, paths and long runs of lines
//! a part reads it in.
//!
//! - [`shiki`]: a text coloured as Shiki colours it, with the kit's theme, a slice at a time; [`syntax`]: that work off
//!   the thread that answers the person, each text once however many places show it, the last few kept.
//! - [`chunks`]: a long run of lines drawn in chunks, each only once it comes near the screen.
//! - [`command_glance`]: a command as a card shows it at a glance; [`run_command`]: a run's command read for a person.
//! - [`short_path`]: where a path gives way in a narrow room.
//!
//! A coloured line is its runs ([`Run`]): where each stretch of one ink ends, in bytes of the line, and its [`Style`].
//! The colours themselves are the theme's, through a [`Palette`], so they follow the appearance; a place that draws
//! code on a colour of its own (a diff's green and red) tints its palette, as the web sets `--code-<ink>`.

pub mod chunks;
pub mod command_glance;
// Written by scripts/syntax.ts, which `--check`s it as written.
#[rustfmt::skip]
mod generated;
pub(crate) mod js;
pub mod run_command;
pub mod shiki;
pub mod short_path;
pub mod syntax;

use althar_tokens as tokens;
use gpui_kit::{FontStyle, FontWeight, HighlightStyle, Hsla};

pub use generated::SHIKI;

use crate::theme::colour;

/// What kind of thing a stretch of code is, by the ink the kit's theme gives it (`--syn-<ink>`, or `--code-<ink>`
/// where a place tints it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ink {
    /// A comment (`--syn-comment`).
    Comment,
    /// Punctuation and operators (`--syn-punct`).
    Punct,
    /// What the language says: a keyword, a tag (`--syn-keyword`).
    Keyword,
    /// What is written out: a string, a number, a constant (`--syn-string`).
    String,
    /// What is called: a function, a property, a link (`--syn-fn`).
    Fn,
    /// A type, a class, a namespace (`--syn-type`).
    Type,
    /// A diff's line taken away (`--del-ink-2`).
    Deleted,
    /// A diff's line added (`--add-ink-2`).
    Inserted,
}

impl Ink {
    /// Its name, as the web's `--code-<name>` and the golden write it.
    pub fn name(self) -> &'static str {
        match self {
            Ink::Comment => "comment",
            Ink::Punct => "punct",
            Ink::Keyword => "keyword",
            Ink::String => "string",
            Ink::Fn => "fn",
            Ink::Type => "type",
            Ink::Deleted => "del-ink-2",
            Ink::Inserted => "add-ink-2",
        }
    }
}

/// How a stretch of code is drawn: its ink, or the text's own colour, and whether it's italic (a comment) or bold (a
/// heading, at 650).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub ink: Option<Ink>,
    pub italic: bool,
    pub bold: bool,
}

impl Style {
    /// In the text's own colour and face.
    pub const PLAIN: Style = Style {
        ink: None,
        italic: false,
        bold: false,
    };

    pub fn is_plain(&self) -> bool {
        *self == Style::PLAIN
    }

    /// As GPUI highlights a stretch of text: its ink in `palette`, italic, and bold at 650, the kit's weight for it.
    pub fn highlight(&self, palette: &Palette) -> HighlightStyle {
        HighlightStyle {
            color: self.ink.map(|ink| palette.colour(ink)),
            font_style: self.italic.then_some(FontStyle::Italic),
            font_weight: self.bold.then_some(FontWeight(650.)),
            ..HighlightStyle::default()
        }
    }
}

/// A stretch of a line in one style: where it ends, in bytes from the line's start (it starts where the one before it
/// ends), and its style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub end: usize,
    pub style: Style,
}

/// A line's runs as its stretches of text: each with its style.
pub fn stretches<'a>(
    line: &'a str,
    runs: &'a [Run],
) -> impl Iterator<Item = (&'a str, Style)> + 'a {
    let mut from = 0;
    runs.iter().map(move |run| {
        let end = run.end.min(line.len());
        let text = line.get(from..end).unwrap_or_default();
        from = end;
        (text, run.style)
    })
}

/// A line's runs as GPUI highlights text (`StyledText::with_highlights`): each styled one's range and look, the plain
/// ones left out.
pub fn highlights(
    runs: &[Run],
    palette: &Palette,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut from = 0;
    let mut out = Vec::new();
    for run in runs {
        if !run.style.is_plain() {
            out.push((from..run.end, run.style.highlight(palette)));
        }
        from = run.end;
    }
    out
}

/// The colour of each ink, from the theme: `--syn-<ink>` for code's own, `--del-ink-2` and `--add-ink-2` for a
/// diff's. A place drawing code on a colour of its own tints it with [`Palette::tint`], as the web sets `--code-<ink>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub comment: Hsla,
    pub punct: Hsla,
    pub keyword: Hsla,
    pub string: Hsla,
    pub function: Hsla,
    pub kind: Hsla,
    pub deleted: Hsla,
    pub inserted: Hsla,
}

impl Palette {
    /// The theme's inks.
    pub fn of(theme: &tokens::Theme) -> Palette {
        Palette {
            comment: colour(theme.syn_comment),
            punct: colour(theme.syn_punct),
            keyword: colour(theme.syn_keyword),
            string: colour(theme.syn_string),
            function: colour(theme.syn_fn),
            kind: colour(theme.syn_type),
            deleted: colour(theme.del_ink_2),
            inserted: colour(theme.add_ink_2),
        }
    }

    pub fn colour(&self, ink: Ink) -> Hsla {
        match ink {
            Ink::Comment => self.comment,
            Ink::Punct => self.punct,
            Ink::Keyword => self.keyword,
            Ink::String => self.string,
            Ink::Fn => self.function,
            Ink::Type => self.kind,
            Ink::Deleted => self.deleted,
            Ink::Inserted => self.inserted,
        }
    }

    /// Code's own six inks (not a diff's two) each made by `tint` from the theme's: a diff's lines mix theirs into
    /// their green or red.
    pub fn tint(mut self, tint: impl Fn(Ink, Hsla) -> Hsla) -> Palette {
        self.comment = tint(Ink::Comment, self.comment);
        self.punct = tint(Ink::Punct, self.punct);
        self.keyword = tint(Ink::Keyword, self.keyword);
        self.string = tint(Ink::String, self.string);
        self.function = tint(Ink::Fn, self.function);
        self.kind = tint(Ink::Type, self.kind);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_as_its_stretches_and_highlights() {
        let keyword = Style {
            ink: Some(Ink::Keyword),
            ..Style::PLAIN
        };
        let runs = [
            Run {
                end: 5,
                style: keyword,
            },
            Run {
                end: 11,
                style: Style::PLAIN,
            },
        ];
        let line = "const a = 1";
        assert_eq!(
            stretches(line, &runs).collect::<Vec<_>>(),
            vec![("const", keyword), (" a = 1", Style::PLAIN)]
        );
        let palette = Palette::of(&tokens::Theme::LIGHT);
        let lit = highlights(&runs, &palette);
        assert_eq!(lit.len(), 1);
        assert_eq!(lit[0].0, 0..5);
        assert_eq!(
            lit[0].1.color,
            Some(colour(tokens::Theme::LIGHT.syn_keyword))
        );
        // At night the same ink is the night's.
        let dark = Palette::of(&tokens::Theme::DARK);
        assert_eq!(
            dark.colour(Ink::Keyword),
            colour(tokens::Theme::DARK.syn_keyword)
        );
        assert_ne!(dark.colour(Ink::Keyword), palette.colour(Ink::Keyword));
    }
}
