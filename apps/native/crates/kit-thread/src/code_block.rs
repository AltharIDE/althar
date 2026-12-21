//! `thread/CodeBlock`: code the agent showed: numbered, coloured, with its file and the lines that changed. Its
//! colours are `tokens.tsx`'s own small tokenizer for TypeScript and JavaScript ([`script_tokens`]), or the host's
//! highlighter, one line at a time.
//!
//! The head's file is a `Path`, whose folders take the module's `.dir` ink but not its lighter weight (`Path` sets an
//! ink alone).

use std::{collections::HashSet, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    foundations::{Icon, IconName},
    primitives::{ActionButton, CopyButton, Path, VisuallyHidden},
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};

use crate::part::{IntoEl, lazy};

static STYLES: Module = Module::new("thread/CodeBlock/CodeBlock.module.css");

/// What kind of piece a coloured line has, by the module's class for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyword,
    String,
    Number,
    Fn,
    Key,
    Comment,
    Punct,
}

impl Kind {
    fn class(self) -> &'static str {
        match self {
            Kind::Keyword => "keyword",
            Kind::String => "string",
            Kind::Number => "number",
            Kind::Fn => "fn",
            Kind::Key => "key",
            Kind::Comment => "comment",
            Kind::Punct => "punct",
        }
    }
}

const KEYWORDS: &[&str] = &[
    "import",
    "export",
    "from",
    "const",
    "let",
    "var",
    "function",
    "return",
    "if",
    "else",
    "for",
    "while",
    "await",
    "async",
    "new",
    "class",
    "extends",
    "type",
    "interface",
    "default",
    "of",
    "in",
    "as",
    "throw",
    "try",
    "catch",
];

const SCRIPT: &[&str] = &[
    "ts",
    "tsx",
    "typescript",
    "js",
    "jsx",
    "javascript",
    "mjs",
    "cjs",
];

/// Whether the built-in colouring knows the language.
pub fn script_like(lang: &str) -> bool {
    SCRIPT.contains(&lang.to_lowercase().as_str())
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Where the string opened at `at` (a quote) ends: at its closing quote, or where it stops, a quote not closed on its
/// line being a string to its end.
fn string_end(chars: &[char], at: usize) -> usize {
    let quote = chars[at];
    let mut end = at + 1;
    while let Some(&c) = chars.get(end) {
        if c == quote {
            return end + 1;
        }
        if c == '\\' {
            match chars.get(end + 1) {
                Some(next) if !is_line_end(*next) => end += 2,
                _ => return end,
            }
        } else {
            end += 1;
        }
    }
    end
}

/// Where the number at `at` ends, if one starts there: digits and a fraction, between word boundaries.
fn number_end(chars: &[char], at: usize) -> Option<usize> {
    if at > 0 && is_word(chars[at - 1]) {
        return None;
    }
    let digits = |from: usize| {
        let mut end = from;
        while chars.get(end).is_some_and(char::is_ascii_digit) {
            end += 1;
        }
        end
    };
    let whole = digits(at);
    if whole == at {
        return None;
    }
    let bounded = |end: usize| chars.get(end).is_none_or(|c| !is_word(*c));
    if chars.get(whole) == Some(&'.') {
        let fraction = digits(whole + 1);
        if fraction > whole + 1 && bounded(fraction) {
            return Some(fraction);
        }
    }
    bounded(whole).then_some(whole)
}

fn starts_ident(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$'
}

fn in_ident(c: char) -> bool {
    is_word(c) || c == '$'
}

/// One line of TypeScript or JavaScript, as its pieces: each with its kind, or none where it is plain. As the web's
/// pattern reads it, a character no piece takes (a quote-less backtick, a digit run stuck to a letter) is left out.
pub fn script_tokens(line: &str) -> Vec<(Option<Kind>, String)> {
    let chars: Vec<char> = line.chars().collect();
    let text = |from: usize, to: usize| chars[from..to].iter().collect::<String>();
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let (end, kind) = if c == '/' && chars.get(at + 1) == Some(&'/') {
            (chars.len(), Some(Kind::Comment))
        } else if c == '\'' || c == '"' {
            (string_end(&chars, at), Some(Kind::String))
        } else if c == '`' {
            match chars[at + 1..].iter().position(|c| *c == '`') {
                Some(close) => (at + 1 + close + 1, Some(Kind::String)),
                None => {
                    at += 1;
                    continue;
                }
            }
        } else if let Some(end) = number_end(&chars, at) {
            (end, Some(Kind::Number))
        } else if starts_ident(c) {
            let mut end = at + 1;
            while chars.get(end).is_some_and(|c| in_ident(*c)) {
                end += 1;
            }
            let id = text(at, end);
            let rest = chars[end..].iter().skip_while(|c| c.is_whitespace());
            let next = rest.clone().next();
            let kind = if KEYWORDS.contains(&id.as_str()) {
                Some(Kind::Keyword)
            } else if next == Some(&'(') {
                Some(Kind::Fn)
            } else if next == Some(&':') {
                Some(Kind::Key)
            } else {
                None
            };
            (end, kind)
        } else if c.is_whitespace() {
            let mut end = at + 1;
            while chars.get(end).is_some_and(|c| c.is_whitespace()) {
                end += 1;
            }
            (end, None)
        } else if c.is_ascii_digit() {
            // A digit no number takes: the pattern has no piece for it.
            at += 1;
            continue;
        } else {
            let mut end = at + 1;
            while chars.get(end).is_some_and(|c| {
                !c.is_whitespace()
                    && !starts_ident(*c)
                    && !c.is_ascii_digit()
                    && !matches!(c, '\'' | '"' | '`')
            }) {
                end += 1;
            }
            (end, Some(Kind::Punct))
        };
        out.push((kind, text(at, end)));
        at = end;
    }
    out
}

/// Colours one line of code, as pieces of it: the line and its language.
pub type Highlighter = Rc<dyn Fn(&str, &str) -> Vec<El>>;
type OnOpen = Rc<dyn Fn(&mut Window, &mut App)>;

/// Code the agent showed.
#[derive(IntoElement)]
pub struct CodeBlock {
    id: ElementId,
    code: SharedString,
    lang: SharedString,
    file: Option<SharedString>,
    line: f64,
    changed: Vec<f64>,
    highlight: Option<Highlighter>,
    on_open: Option<OnOpen>,
    open_text: Option<SharedString>,
}

impl CodeBlock {
    /// `code` in `lang`: a name to show and a hint to the highlighter: "TypeScript", "ts", "Shell".
    pub fn new(
        id: impl Into<ElementId>,
        code: impl Into<SharedString>,
        lang: impl Into<SharedString>,
    ) -> CodeBlock {
        CodeBlock {
            id: id.into(),
            code: code.into(),
            lang: lang.into(),
            file: None,
            line: 1.,
            changed: Vec::new(),
            highlight: None,
            on_open: None,
            open_text: None,
        }
    }

    /// The open button's words, where the consumer names the editor.
    pub fn open_text(mut self, open: impl Into<SharedString>) -> CodeBlock {
        self.open_text = Some(open.into());
        self
    }

    /// Where it lives. Without a file it is a snippet with only its language.
    pub fn file(mut self, file: impl Into<SharedString>) -> CodeBlock {
        self.file = Some(file.into());
        self
    }

    /// The first line's number.
    pub fn line(mut self, line: f64) -> CodeBlock {
        self.line = line;
        self
    }

    /// Lines that changed, by their position in the block, from 1.
    pub fn changed(mut self, changed: Vec<f64>) -> CodeBlock {
        self.changed = changed;
        self
    }

    /// Colours each line. By default TypeScript and JavaScript are coloured and other languages are plain.
    pub fn highlight(mut self, highlight: impl Fn(&str, &str) -> Vec<El> + 'static) -> CodeBlock {
        self.highlight = Some(Rc::new(highlight));
        self
    }

    /// Open the file in the editor. Without it, or without a file, there is no such button.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CodeBlock {
        self.on_open = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for CodeBlock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// The built-in colouring: a script's tokens, any other language plain.
fn built_in(line: &str, lang: &str) -> Vec<El> {
    if !script_like(lang) {
        return vec![El::new().tag("span").text(line.to_owned())];
    }
    script_tokens(line)
        .into_iter()
        .map(|(kind, text)| match kind {
            Some(kind) => el(&STYLES, kind.class()).tag("span").text(text),
            None => El::new().tag("span").text(text),
        })
        .collect()
}

fn whole(n: f64) -> String {
    format!("{}", n as i64)
}

impl IntoEl for CodeBlock {
    fn into_el(self, _: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.code_block;
        let theme = cx.theme().tokens;
        let lines: Vec<&str> = self.code.split('\n').collect();
        let name = self.file.as_ref().and_then(|file| file.rsplit('/').next());
        let marked: HashSet<i64> = self.changed.iter().map(|n| *n as i64).collect();
        let label: SharedString = match &self.file {
            Some(file) => file.clone(),
            None => t.label(&self.lang).into(),
        };

        let mut head = el(&STYLES, "head").tag("figcaption");
        match (&self.file, name) {
            (Some(file), Some(_)) => {
                let mut said = format!(
                    "{} · {}",
                    self.lang,
                    t.lines(self.line, self.line + lines.len() as f64 - 1.)
                );
                let mut lang = el(&STYLES, "lang").tag("span");
                if !marked.is_empty() {
                    said.push_str(" · ");
                    lang = lang.text(said).child(
                        el(&STYLES, "changed")
                            .tag("span")
                            .text(t.changed(marked.len() as f64)),
                    );
                } else {
                    lang = lang.text(said);
                }
                head = head
                    .child(
                        el(&STYLES, "icon")
                            .tag("svg")
                            .styling(Icon::new(IconName::File).size(12.)),
                    )
                    .child(
                        el(&STYLES, "file").tag("span").element(
                            Path::new((self.id.clone(), "path"), file.clone())
                                .dir_color(colour(theme.t_3)),
                        ),
                    )
                    .child(lang);
            }
            _ => {
                head = head.child(el(&STYLES, "lang").tag("span").text(self.lang.clone()));
            }
        }
        let (id, code) = (self.id.clone(), self.code.clone());
        let mut actions = el(&STYLES, "actions")
            .tag("span")
            .element(lazy(move |_, _| CopyButton::new((id, "copy"), code)));
        // The copy button's live region, which the web draws after it as a flex item of its own.
        actions = actions.child(El::new().tag("span"));
        if let (Some(_), Some(on_open)) = (&self.file, self.on_open.clone()) {
            let open_id: ElementId = (self.id.clone(), "open").into();
            let open_text = self.open_text.clone().unwrap_or_else(|| t.open.into());
            actions = actions.element(lazy(move |_, _| {
                ActionButton::new(open_id, open_text)
                    .icon(IconName::External)
                    .on_click(move |_, window, cx| on_open(window, cx))
            }));
        }
        head = head.child(actions);

        let highlight: Highlighter = self.highlight.unwrap_or_else(|| Rc::new(built_in));
        let mut code = el(&STYLES, "code").tag("pre");
        for (at, line) in lines.iter().enumerate() {
            let changed = marked.contains(&(at as i64 + 1));
            let mut words = El::new().tag("span");
            if changed {
                words = words.element(VisuallyHidden::new(format!("{} ", t.changed_line)));
            }
            if line.is_empty() {
                words = words.text(" ");
            } else {
                for piece in highlight(line, &self.lang) {
                    words = words.child(piece);
                }
            }
            code = code.child(
                el(&STYLES, if changed { "line hl" } else { "line" })
                    .tag("span")
                    .child(
                        el(&STYLES, "n")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .text(whole(at as f64 + self.line)),
                    )
                    .child(words)
                    .text("\n"),
            );
        }

        el(&STYLES, "block")
            .tag("figure")
            .attr("aria-label", label.clone())
            .on(div().id(self.id).role(Role::Figure).aria_label(label))
            .observed()
            .child(head)
            .child(code)
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind::*, script_tokens};

    /// Each piece of a coloured line, with its kind, or none where it is plain.
    fn pieces(line: &str) -> Vec<(Option<super::Kind>, std::string::String)> {
        script_tokens(line)
    }

    fn p(kind: Option<super::Kind>, text: &str) -> (Option<super::Kind>, std::string::String) {
        (kind, text.to_owned())
    }

    #[test]
    fn it_colours_keywords_strings_numbers_calls_keys_and_comments() {
        assert_eq!(
            pieces("const a = { b: f('c', 1) } // d"),
            vec![
                p(Some(Keyword), "const"),
                p(None, " "),
                p(None, "a"),
                p(None, " "),
                p(Some(Punct), "="),
                p(None, " "),
                p(Some(Punct), "{"),
                p(None, " "),
                p(Some(Key), "b"),
                p(Some(Punct), ":"),
                p(None, " "),
                p(Some(Fn), "f"),
                p(Some(Punct), "("),
                p(Some(String), "'c'"),
                p(Some(Punct), ","),
                p(None, " "),
                p(Some(Number), "1"),
                p(Some(Punct), ")"),
                p(None, " "),
                p(Some(Punct), "}"),
                p(None, " "),
                p(Some(Comment), "// d"),
            ]
        );
    }

    #[test]
    fn it_keeps_a_quote_not_closed_on_its_line_as_a_string_to_the_end() {
        assert_eq!(
            pieces("<p>Don't stop"),
            vec![
                p(Some(Punct), "<"),
                p(None, "p"),
                p(Some(Punct), ">"),
                p(None, "Don"),
                p(Some(String), "'t stop"),
            ]
        );
        assert!(pieces("const s = \"one").contains(&p(Some(String), "\"one")));
        let texts: Vec<_> = pieces("a\\\"b").into_iter().map(|(_, text)| text).collect();
        assert_eq!(texts, ["a", "\\", "\"b"]);
    }

    #[test]
    fn it_takes_a_comment_to_the_lines_end_a_carriage_return_and_all() {
        assert_eq!(
            pieces("x // a comment\r"),
            vec![
                p(None, "x"),
                p(None, " "),
                p(Some(Comment), "// a comment\r")
            ]
        );
    }

    #[test]
    fn it_reads_a_long_run_of_quotes_or_slashes_that_never_close_at_once() {
        let quotes = format!("'{}", "\\'".repeat(25_000));
        assert_eq!(pieces(&quotes), vec![p(Some(String), &quotes)]);
        let slashes = format!("x{}\r", "//a".repeat(17_000));
        assert_eq!(
            pieces(&slashes),
            vec![p(None, "x"), p(Some(Comment), &slashes[1..])]
        );
    }
}
