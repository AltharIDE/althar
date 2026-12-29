//! A line of wiki markup, as Markdown.

use althar_kit::js::{Pattern, is_space, trim};

use super::written::code_span;

althar_kit::js::patterns! {
    /// A letter or a number.
    WORD = new(r"^[\p{L}\p{N}]$");
    /// The editor's braced marks: `{*}x{*}` is `*x*`.
    BRACED = new(r"\{([*_\-+^~?])\}");
    /// A character escaped.
    ESCAPED = new(r"\\([^\s\w])");
    /// A macro. Neither its parameters nor a link's parts run past the next brace or bracket.
    MACRO = new(r"\{\w+(?::([^{}]*))?\}");
    /// A macro's title.
    TITLE = new(r"(?:^|\|)title=([^|]*)");
    /// Someone mentioned.
    MENTION = new(r"\[~([^[\]\s]+)\]");
    /// A link with a label.
    LABELLED = new(r"\[([^[\]|\n]*)\|([^[\]\n]+)\]");
    /// A link on its own.
    LINK = any_case(r"\[((?:https?|mailto|ftp):[^[\]\s|]+)\]");
    /// An attached image.
    IMAGE = any_case(r"!([^!\s|]+\.[a-z0-9]+)(?:\|[^!\n]*)?!");
    /// An address.
    BARE = new(r#"https?:\/\/[^\s\]|<>"]+"#);
    /// An address on the web, or a person's.
    WEB = any_case(r"^(?:https?|mailto|ftp):");
    /// Where something was set aside.
    KEPT = new(r"\u{E000}(\d+)\u{E001}");
    /// A line that is only that.
    KEPT_ALONE = new(r"^\u{E000}\d+\u{E001}$");
}

/// Whether a character is a letter or a number.
pub(super) fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || (!c.is_ascii() && WORD.test(c.encode_utf8(&mut [0; 4])))
}

/// `text.replace(/…/g, made)`, given the match's first groups.
pub(super) fn replaced<const N: usize>(
    pattern: &Pattern,
    text: &str,
    mut made: impl FnMut([&str; N]) -> String,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let (Some((start, end)), Some(groups)) = (pattern.find(rest), pattern.exec::<N>(rest)) {
        out.push_str(rest.get(..start).unwrap_or_default());
        out.push_str(&made(groups.map(Option::unwrap_or_default)));
        rest = rest.get(end..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// Text set aside while the rest of a line is converted, so nothing converts it twice: code, links, escaped characters. Each
/// leaves a mark of two private-use characters around its number; the text itself has none of these (`markdown_of_wiki`).
#[derive(Default)]
pub(super) struct Stash(Vec<String>);

impl Stash {
    pub(super) fn keep(&mut self, text: impl Into<String>) -> String {
        self.0.push(text.into());
        format!("\u{E000}{}\u{E001}", self.0.len() - 1)
    }

    /// Text with all that was set aside in it back.
    pub(super) fn restore(&self, text: &str) -> String {
        replaced(&KEPT, text, |[_, at]| {
            let kept = at.parse().ok().and_then(|at: usize| self.0.get(at));
            kept.map(|kept| self.restore(kept)).unwrap_or_default()
        })
    }
}

/// Whether a line is something set aside, and nothing else.
pub(super) fn is_kept(line: &str) -> bool {
    KEPT_ALONE.test(line)
}

/// Each stretch between two of a mark, close around it and with no word against it, between two of `made`.
fn between(text: &str, mark: char, made: &str) -> String {
    let text: Vec<char> = text.chars().collect();
    let at = |index: usize| text.get(index).copied();
    let apart = |c: Option<char>| c.is_none_or(|c| c != mark && !is_word(c));
    let mut out = String::new();
    let mut from = 0;
    let mut open = 0;
    while let Some(c) = at(open) {
        // What comes before it is no part of the stretch before.
        let lead = open.checked_sub(1);
        let free = lead.is_none_or(|lead| lead >= from && apart(at(lead)));
        let holds = at(open + 1).is_some_and(|c| c != mark && !is_space(c));
        if c == mark && free && holds {
            let rest = text.get(open + 1..).unwrap_or_default();
            let end = rest.iter().position(|c| *c == mark || *c == '\n');
            let close = end.map(|end| open + 1 + end).filter(|close| {
                at(*close) == Some(mark)
                    && !at(close - 1).is_some_and(is_space)
                    && apart(at(close + 1))
            });
            if let Some(close) = close {
                out.extend(text.get(from..open).into_iter().flatten());
                out.push_str(made);
                out.extend(text.get(open + 1..close).into_iter().flatten());
                out.push_str(made);
                from = close + 1;
                open = close;
            }
        }
        open += 1;
    }
    out.extend(text.get(from..).into_iter().flatten());
    out
}

/// Wiki markup's bold and strikethrough, as Markdown has them; its italic is Markdown's already. Each try stops at the next
/// mark or line's end, so a line full of marks costs no more than its length.
fn emphasis(text: &str) -> String {
    between(&between(text, '*', "**"), '-', "~~")
}

/// Each `{{ … }}` in a line, set aside as code; the first that nothing closes ends the search, since nothing closes any after
/// it either.
fn without_monospace(line: &str, stash: &mut Stash) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, inner)) = rest.split_once("{{") {
        // One character within, at least.
        let first = inner.chars().next().map_or(0, char::len_utf8);
        let Some(end) = inner.get(first..).and_then(|inner| inner.find("}}")) else {
            break;
        };
        let end = end + first;
        out.push_str(before);
        out.push_str(&stash.keep(code_span(inner.get(..end).unwrap_or_default())));
        rest = inner.get(end + 2..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// A line of wiki markup as Markdown.
pub(super) fn wiki_line(line: &str, stash: &mut Stash) -> String {
    // The editor's empty braces and braced marks: {{{}Login{}}} is {{Login}}.
    let line = replaced(&BRACED, &line.replace("{}", ""), |[_, mark]| {
        mark.to_owned()
    });
    let line = without_monospace(&line, stash);
    let line = replaced(&ESCAPED, &line, |[_, c]| {
        let special = c.contains(['*', '_', '`', '~', '\\', '[', ']']);
        stash.keep(if special {
            format!("\\{c}")
        } else {
            c.to_owned()
        })
    });
    // A macro left in a line (a colour, a panel's edges) says nothing itself; a title it has is kept.
    let line = replaced(&MACRO, &line, |[_, said]| {
        let title = TITLE.exec::<2>(said).and_then(|[_, title]| title).map(trim);
        let title = title.filter(|title| !title.is_empty());
        title
            .map(|title| stash.keep(format!("**{title}**")))
            .unwrap_or_default()
    });
    let line = replaced(&MENTION, &line, |[_, user]| stash.keep(format!("@{user}")));
    let line = replaced(&LABELLED, &line, |[_, label, target]| {
        let target = trim(target);
        if !WEB.test(target) {
            return label.to_owned();
        }
        let shown = if trim(label).is_empty() {
            target.to_owned()
        } else {
            emphasis(label)
        };
        stash.keep(format!("[{shown}]({target})"))
    });
    let line = replaced(&LINK, &line, |[_, url]| stash.keep(format!("<{url}>")));
    // An attached image is its file's name: it can't be shown from here.
    let line = replaced(&IMAGE, &line, |[_, name]| stash.keep(name));
    let line = replaced(&BARE, &line, |[url]| stash.keep(url));
    emphasis(&line)
}
