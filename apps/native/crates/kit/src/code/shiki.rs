//! A file's colours, by Shiki (`lib/code/shiki.ts`): the grammars editors use, each language loaded the first time a
//! file of it shows, and the kit's own theme, whose colours are the kit's syntax inks ([`Ink`]). Not the product's
//! violet or cobalt, nor a change's green or red, and each readable on the yellow of the lines an agent named.
//!
//! The web runs Shiki in a worker, with its JavaScript regex engine; here the grammars are Shiki's own, exported by
//! `scripts/syntax.ts` (`assets/syntax`), run by [irosashi]'s port of vscode-textmate on ferroni, a Rust Oniguruma,
//! the engine the grammars are written for. Each line is tokenized as Shiki's `codeToTokens` tokenizes it, quirks
//! and all: an empty line is skipped without moving the grammar on, a line of 2000 or more UTF-16 units is left plain
//! and doesn't move it either, and a `\r` before a line's end is dropped. `tests/syntax.rs` holds the result to
//! Shiki's own colours for a snippet in every language, line by line.
//!
//! Colouring a long file takes seconds, so it runs off the thread that answers the person ([`super::syntax`]); this is
//! what that shares: [`slices`], a text's colouring a slice at a time, each taking up where the last left the grammar.
//!
//! [irosashi]: https://crates.io/crates/irosashi

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use gpui_kit::SharedString;
use irosashi::{
    FontStyle, Highlighter, HighlighterBuilder, Session, StateStack, Theme, TokenizeOptions,
};

use super::{
    Ink, Run, Style,
    generated::{GRAMMARS, INKS, LANGUAGES, THEME},
};

/// How many lines are coloured at a time.
pub const SLICE: usize = 25;

/// A line this long or longer, in UTF-16 units as JavaScript counts a string, is shown plain: Shiki's
/// `tokenizeMaxLineLength`, as the kit sets it.
pub const MOST_LINE: usize = 2000;

/// Its language has no grammar the kit loads: the text shows plain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoGrammar(pub SharedString);

impl std::fmt::Display for NoGrammar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "No grammar for {}", self.0)
    }
}

impl std::error::Error for NoGrammar {}

/// The kit's languages: whether `lang` is one, by the name shiki.ts's table gives it.
pub fn has_grammar(lang: &str) -> bool {
    LANGUAGES.iter().any(|(name, _, _)| *name == lang)
}

/// The highlighter, made the first time a text is coloured, with no language until one is asked for.
struct Shiki {
    highlighter: Highlighter,
    theme: Arc<Theme>,
    /// The grammars registered so far, by name: a language registers those it loads the first time it's asked for,
    /// as `loadLanguage` does on the web.
    loaded: Mutex<HashSet<&'static str>>,
    /// The ink each of the theme's colours draws with, by the colour as the theme interned it.
    inks: HashMap<String, Option<Ink>>,
}

static SHIKI: LazyLock<Shiki> = LazyLock::new(|| {
    let highlighter = HighlighterBuilder::without_bundled_assets()
        .max_line_length(None)
        .build()
        .expect("an empty highlighter builds");
    let theme = Arc::new(Theme::parse(THEME.as_bytes()).expect("the kit's theme reads"));
    let inks = INKS
        .iter()
        .map(|(hex, ink)| (hex.to_ascii_lowercase(), *ink))
        .collect();
    Shiki {
        highlighter,
        theme,
        loaded: Mutex::new(HashSet::new()),
        inks,
    }
});

impl Shiki {
    /// A session over `lang`'s grammar, its grammars registered first where they aren't yet.
    fn session(&self, lang: &str) -> Result<Session, NoGrammar> {
        let no_grammar = || NoGrammar(SharedString::from(lang.to_owned()));
        let (_, main, loads) = LANGUAGES
            .iter()
            .find(|(name, _, _)| *name == lang)
            .ok_or_else(no_grammar)?;
        {
            let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
            let new: Vec<&'static str> = loads
                .iter()
                .copied()
                .filter(|name| !loaded.contains(*name))
                .collect();
            for name in new {
                let (_, json) = GRAMMARS
                    .iter()
                    .find(|(grammar, _)| *grammar == name)
                    .ok_or_else(no_grammar)?;
                self.highlighter
                    .load_language(name, json.as_bytes())
                    .map_err(|_| no_grammar())?;
                loaded.insert(name);
            }
        }
        self.highlighter.session(main).map_err(|_| no_grammar())
    }

    /// A token's style as the kit draws it (`tokenOf`): its ink unless it's the text's own colour, italic, and bold
    /// at 650.
    fn style(&self, session: &mut Session, scopes: irosashi::ScopeListId) -> Style {
        let found = session.style(&self.theme, scopes);
        let ink = found.color.and_then(|id| {
            let hex = self.theme.color(id).to_ascii_lowercase();
            self.inks.get(&hex).copied().flatten()
        });
        Style {
            ink,
            italic: found.font_style.contains(FontStyle::ITALIC),
            bold: found.font_style.contains(FontStyle::BOLD),
        }
    }
}

/// A text's colouring, a slice at a time: each [`Slices::next`] colours the next [`SLICE`] of its lines, taking up
/// where the last left the grammar, and gives them as their runs; `None` once all are. Made by [`slices`]; it may be
/// moved to another thread and back between slices.
pub struct Slices {
    session: Session,
    text: SharedString,
    /// Where each of its lines ends in `text`, split at `\n` as the kit splits it.
    rows: Vec<(usize, usize)>,
    at: usize,
    state: StateStack,
    /// No line has moved the grammar on yet: the next is its first line, for `\A`.
    first: bool,
}

/// A text's colouring by the grammar of `lang`, a slice at a time. Fails where `lang` isn't one of the kit's languages:
/// a language comes from a message, so it is only ever a name to look up.
pub fn slices(text: impl Into<SharedString>, lang: &str) -> Result<Slices, NoGrammar> {
    let session = SHIKI.session(lang)?;
    let text = text.into();
    let mut rows = Vec::new();
    let mut from = 0;
    for (at, _) in text.match_indices('\n') {
        rows.push((from, at));
        from = at + 1;
    }
    rows.push((from, text.len()));
    let state = session.initial_state();
    Ok(Slices {
        session,
        text,
        rows,
        at: 0,
        state,
        first: true,
    })
}

impl Slices {
    /// How many lines the text has, coloured or not.
    pub fn lines(&self) -> usize {
        self.rows.len()
    }

    /// Whether every line has been coloured.
    pub fn done(&self) -> bool {
        self.at >= self.rows.len()
    }

    /// The next slice's lines, each as its runs of one ink; `None` once all are coloured.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<Vec<Vec<Run>>> {
        if self.done() {
            return None;
        }
        let end = (self.at + SLICE).min(self.rows.len());
        let mut out = Vec::with_capacity(end - self.at);
        let text = self.text.clone();
        for row in self.at..end {
            let (from, to) = self.rows[row];
            let mut line = &text[from..to];
            // The slice's lines are joined and split again at `\r?\n`, so a `\r` before a line that follows goes.
            if row + 1 < end {
                line = line.strip_suffix('\r').unwrap_or(line);
            }
            out.push(self.line(line));
        }
        self.at = end;
        Some(out)
    }

    fn line(&mut self, line: &str) -> Vec<Run> {
        if line.is_empty() {
            return Vec::new();
        }
        if line.len() >= MOST_LINE && line.encode_utf16().count() >= MOST_LINE {
            return vec![Run {
                end: line.len(),
                style: Style::PLAIN,
            }];
        }
        let tokenized = self.session.tokenize_line(
            line,
            &self.state,
            self.first,
            TokenizeOptions {
                max_line_length: None,
            },
        );
        self.state = tokenized.state;
        self.first = false;
        let mut runs: Vec<Run> = Vec::new();
        for token in tokenized
            .tokens
            .iter()
            .filter(|token| token.end > token.start)
        {
            let style = SHIKI.style(&mut self.session, token.scopes);
            match runs.last_mut() {
                Some(last) if last.style == style => last.end = token.end,
                _ => runs.push(Run {
                    end: token.end,
                    style,
                }),
            }
        }
        // What the grammar left untokenized at the line's end, as vscode-textmate gives it, takes the line's own.
        if runs.last().is_none_or(|last| last.end < line.len()) {
            match runs.last_mut() {
                Some(last) if last.style == Style::PLAIN => last.end = line.len(),
                _ => runs.push(Run {
                    end: line.len(),
                    style: Style::PLAIN,
                }),
            }
        }
        runs
    }
}

/// A text's lines coloured whole, here and now: for tests, and for a text short enough to colour where it's asked.
pub fn colour(text: impl Into<SharedString>, lang: &str) -> Result<Vec<Vec<Run>>, NoGrammar> {
    let mut slices = slices(text, lang)?;
    let mut lines = Vec::with_capacity(slices.lines());
    while let Some(slice) = slices.next() {
        lines.extend(slice);
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A language reaches the colouring in a message, so it is only ever a name to look up: one that isn't a grammar
    /// Althar has, even one every object answers to on the web, is refused.
    #[test]
    fn colours_only_a_language_of_its_own() {
        for lang in [
            "constructor",
            "toString",
            "__proto__",
            "hasOwnProperty",
            "nonsense",
        ] {
            let refused = slices("const a = 1", lang).err().expect("refused");
            assert_eq!(refused.to_string(), format!("No grammar for {lang}"));
        }
    }

    #[test]
    fn colours_a_language_it_has() {
        let mut next = slices("const a = 1", "typescript").expect("a grammar");
        let lines = next.next().expect("a slice");
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].last().map(|run| run.end),
            Some("const a = 1".len())
        );
        assert_eq!(lines[0][0].style.ink, Some(Ink::Keyword));
        assert!(next.next().is_none());
    }

    #[test]
    fn colours_a_slice_at_a_time() {
        let text = (0..60)
            .map(|n| format!("let a{n} = {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut next = slices(text, "javascript").expect("a grammar");
        assert_eq!(next.next().map(|lines| lines.len()), Some(SLICE));
        assert_eq!(next.next().map(|lines| lines.len()), Some(SLICE));
        assert_eq!(next.next().map(|lines| lines.len()), Some(10));
        assert!(next.next().is_none());
    }
}
