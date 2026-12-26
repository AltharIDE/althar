//! `thread/Terminal`: what a command printed, as a quiet block in the reading column: its end first, with what came
//! before behind a control over the block, not among its lines. Each line wraps under its own start. While it runs,
//! the line being written ends in a cursor; one that ended having printed nothing says so. Success says nothing more;
//! a failure's exit code ends the block, unless its host shows it already.
//!
//! The control's chevron turns over when it opens (`transform: rotate(180deg)`, which the engine doesn't draw): the
//! opened one is the glyph turned, drawn as itself.

pub mod exit_shown;

use std::{cell::RefCell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{IconName, Turning},
    primitives::{Pressable, Skeleton, Width},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    SharedString, Styled as _, Window, canvas, div, prelude::FluentBuilder as _,
};

use crate::{part::IntoEl, terminal::exit_shown::ExitShown};

static STYLES: Module = Module::new("thread/Terminal/Terminal.module.css");

/// A word boundary for `error`: neither side is a letter, a digit or an underscore.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The default for which lines read as errors: one whose text starts with a cross (test runners indent their
/// results), or that has the word error in any case, but not "errors" or "0 errors".
pub fn is_terminal_error(line: &str) -> bool {
    if line.trim_start().starts_with('✗') {
        return true;
    }
    let lower = line.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    let word: Vec<char> = "error".chars().collect();
    (0..chars.len().saturating_sub(word.len() - 1)).any(|at| {
        chars[at..at + word.len()] == word[..]
            && (at == 0 || !is_word(chars[at - 1]))
            && chars.get(at + word.len()).is_none_or(|c| !is_word(*c))
    })
}

/// A line without its terminal escape codes: colour and cursor codes, and title and link codes (ESC ]), which run to
/// their end without crossing another escape, so a log of unended ones is read once, not again from each.
pub fn plain_terminal_line(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    while at < chars.len() {
        if chars[at] == '\u{1b}' {
            match chars.get(at + 1) {
                // CSI: parameters 0-?, intermediates space-/, then a final @-~.
                Some('[') => {
                    let mut end = at + 2;
                    while chars.get(end).is_some_and(|c| ('0'..='?').contains(c)) {
                        end += 1;
                    }
                    while chars.get(end).is_some_and(|c| (' '..='/').contains(c)) {
                        end += 1;
                    }
                    if chars.get(end).is_some_and(|c| ('@'..='~').contains(c)) {
                        at = end + 1;
                        continue;
                    }
                }
                // OSC: up to BEL or ESC \, not crossing another escape.
                Some(']') => {
                    let mut end = at + 2;
                    while chars
                        .get(end)
                        .is_some_and(|c| *c != '\u{7}' && *c != '\u{1b}')
                    {
                        end += 1;
                    }
                    match (chars.get(end), chars.get(end + 1)) {
                        (Some('\u{7}'), _) => {
                            at = end + 1;
                            continue;
                        }
                        (Some('\u{1b}'), Some('\\')) => {
                            at = end + 2;
                            continue;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        out.push(chars[at]);
        at += 1;
    }
    out
}

fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').count()
}

/// The command's last step pipes into wc with only flags, so it ends by printing a lone, padded count.
fn ends_in_wc(command: &str) -> bool {
    let step = command
        .split(['\n', ';'])
        .flat_map(|part| part.split("&&"))
        .flat_map(|part| part.split("||"))
        .filter(|part| !part.trim().is_empty())
        .last()
        .unwrap_or("");
    let Some((_, after)) = step.rsplit_once('|') else {
        return false;
    };
    let mut words = after.split_whitespace();
    words.next() == Some("wc")
        && words.all(|flag| {
            flag.len() > 1
                && flag.starts_with('-')
                && flag[1..].chars().all(|c| c.is_ascii_alphabetic())
        })
}

fn is_count(line: &str) -> bool {
    let mut any = false;
    for part in line.split_whitespace() {
        if !part.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        any = true;
    }
    any
}

/// Lines as a reading column shows them: the indent they all share taken off. Where the command that printed them
/// ends by piping into wc, the padding wc sets its count in ("      95") comes off the last line too, so it doesn't
/// read as a stray, oddly placed number. Nothing else is judged by its shape: an indented number in YAML, a tree or a
/// log keeps its place.
pub fn tidy_terminal_lines<S: AsRef<str>>(lines: &[S], command: Option<&str>) -> Vec<String> {
    let shared = lines
        .iter()
        .map(AsRef::as_ref)
        .filter(|line| !line.trim().is_empty())
        .map(indent_of)
        .min()
        .unwrap_or(0);
    let mut out: Vec<String> = lines
        .iter()
        .map(|line| {
            let line = line.as_ref();
            let cut = shared.min(indent_of(line));
            line.chars().skip(cut).collect()
        })
        .collect();
    if command.is_some_and(ends_in_wc)
        && let Some(last) = out.iter().rposition(|line| !line.trim().is_empty())
        && is_count(&out[last])
    {
        out[last] = out[last].trim().to_owned();
    }
    out
}

type IsError = Rc<dyn Fn(&str) -> bool>;

/// Where each line was laid, from the window's top.
pub(crate) type Tops = Rc<RefCell<Vec<Pixels>>>;

/// What a command printed.
#[derive(IntoElement)]
pub struct Terminal {
    id: ElementId,
    command: Option<SharedString>,
    printed_by: Option<SharedString>,
    lines: Vec<String>,
    earlier: Vec<String>,
    omitted: f64,
    exit: Option<f64>,
    live: Option<String>,
    loading: bool,
    error: Option<SharedString>,
    failure: Option<SharedString>,
    is_error: IsError,
    flush: bool,
    tops: Option<Tops>,
}

impl Terminal {
    /// What it printed, line by line: the end of the output, which is where a run says how it went.
    pub fn new(id: impl Into<ElementId>, lines: Vec<String>) -> Terminal {
        Terminal {
            id: id.into(),
            command: None,
            printed_by: None,
            lines,
            earlier: Vec::new(),
            omitted: 0.,
            exit: None,
            live: None,
            loading: false,
            error: None,
            failure: None,
            is_error: Rc::new(is_terminal_error),
            flush: false,
            tops: None,
        }
    }

    /// The command that ran, as its first line. Leave it out where something above already shows it.
    pub fn command(mut self, command: impl Into<SharedString>) -> Terminal {
        self.command = Some(command.into());
        self
    }

    /// The command that printed this, where it isn't shown here: read only to lay its output out.
    pub fn printed_by(mut self, command: impl Into<SharedString>) -> Terminal {
        self.printed_by = Some(command.into());
        self
    }

    /// What it printed before the lines, held back until asked for.
    pub fn earlier(mut self, earlier: Vec<String>) -> Terminal {
        self.earlier = earlier;
        self
    }

    /// How many lines came before even those, and weren't kept.
    pub fn omitted(mut self, omitted: f64) -> Terminal {
        self.omitted = omitted;
        self
    }

    pub fn exit(mut self, exit: f64) -> Terminal {
        self.exit = Some(exit);
        self
    }

    /// A line still being written, while the command runs: the cursor shows after it, even when it is empty.
    pub fn live(mut self, live: impl Into<String>) -> Terminal {
        self.live = Some(live.into());
        self
    }

    /// What it printed is still being read: its lines' places show, without words.
    pub fn loading(mut self, loading: bool) -> Terminal {
        self.loading = loading;
        self
    }

    /// What it printed couldn't be read, in words: shown in its place.
    pub fn error(mut self, error: impl Into<SharedString>) -> Terminal {
        self.error = Some(error.into());
        self
    }

    /// What the tool said of how it ended, where it failed or was stopped.
    pub fn failure(mut self, failure: impl Into<SharedString>) -> Terminal {
        self.failure = Some(failure.into());
        self
    }

    /// Which lines read as errors. By default, [`is_terminal_error`].
    pub fn is_error(mut self, is_error: impl Fn(&str) -> bool + 'static) -> Terminal {
        self.is_error = Rc::new(is_error);
        self
    }

    /// Its host frames it already, as a run's console does: the lines alone, without a block of their own.
    pub fn flush(mut self, flush: bool) -> Terminal {
        self.flush = flush;
        self
    }

    /// Says where each of its lines is laid, for a host that keeps a reader's place as lines over it go.
    pub(crate) fn tops(mut self, tops: Tops) -> Terminal {
        self.tops = Some(tops);
        self
    }
}

impl RenderOnce for Terminal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// A line: its words, ended by the newline the web's carries, which is what gives an empty one its height.
fn line(class: &'static str, text: impl Into<SharedString>) -> El {
    el(&STYLES, class).tag("span").text(text).text("\n")
}

impl IntoEl for Terminal {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.terminal;
        let id = self.id.clone();
        let own = window.use_keyed_state((id.clone(), "terminal-open"), cx, |_, _| false);
        let open = *own.read(cx);
        let code = if ExitShown::get() { None } else { self.exit };
        // The line being written takes the same indent off as those before it, so it doesn't step out of line.
        let all: Vec<String> = self
            .earlier
            .iter()
            .chain(&self.lines)
            .chain(self.live.iter())
            .map(|l| plain_terminal_line(l))
            .collect();
        let printed_by = self.printed_by.as_ref().or(self.command.as_ref());
        let plain = tidy_terminal_lines(&all, printed_by.map(|c| &**c));
        let before = &plain[..self.earlier.len()];
        let last = &plain[self.earlier.len()..self.earlier.len() + self.lines.len()];
        let writing = self.live.as_ref().and_then(|_| plain.last().cloned());
        let quiet = self.lines.is_empty()
            && self.earlier.is_empty()
            && self.live.is_none()
            && !self.loading
            && self.error.is_none()
            && self.failure.is_none();
        let shows = |l: &String| -> El {
            match (self.is_error)(l) {
                true => line("line err", l.clone()),
                false => line("line", l.clone()),
            }
        };

        let mut out = el(&STYLES, "out").tag("pre");
        if let Some(command) = self.command.filter(|c| !c.is_empty()) {
            out = out.child(
                el(&STYLES, "line command")
                    .tag("span")
                    .child(
                        el(&STYLES, "prompt")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .text(format!("{} ", t.prompt)),
                    )
                    .text(command)
                    .text("\n"),
            );
        }
        if self.omitted > 0. {
            out = out.child(line("line said", t.omitted(self.omitted)));
        }
        if open {
            for l in before {
                out = out.child(shows(l));
            }
        }
        for (at, l) in last.iter().enumerate() {
            let shown = shows(l);
            out = out.child(match self.tops.clone() {
                None => shown,
                Some(tops) => shown
                    .on(div().id((id.clone(), SharedString::from(format!("line-{at}")))))
                    .finish(move |line| {
                        let place = canvas(
                            move |bounds, _, _| {
                                if let Some(top) = tops.borrow_mut().get_mut(at) {
                                    *top = bounds.top();
                                }
                            },
                            |_, _, _, _| {},
                        );
                        line.child(place.absolute().inset_0()).into_any_element()
                    }),
            });
        }
        if self.live.is_some() {
            out = out.child(
                el(&STYLES, "line live")
                    .tag("span")
                    .text(writing.unwrap_or_default())
                    .child(el(&STYLES, "cursor").tag("i").attr("aria-hidden", "true")),
            );
        }
        if self.loading {
            out = out.child(
                el(&STYLES, "reading")
                    .tag("span")
                    .element(Skeleton::new((id.clone(), "s1")).width(Width::Share(0.62)))
                    .element(Skeleton::new((id.clone(), "s2")).width(Width::Share(0.44)))
                    .element(Skeleton::new((id.clone(), "s3")).width(Width::Share(0.51))),
            );
        }
        if let Some(error) = self.error {
            out = out.child(line("line said", error));
        }
        if let Some(failure) = self.failure {
            out = out.child(line("line err", failure));
        }
        if quiet {
            out = out.child(line("line said", t.empty));
        }
        if let Some(code) = code.filter(|code| *code != 0.) {
            out = out.child(line("line exit", t.exit(code)));
        }

        let busy = self.loading || self.live.is_some();
        let mut term = el(&STYLES, if self.flush { "term flush" } else { "term" })
            .when(busy, |term| term.attr("aria-busy", "true"));
        if !self.earlier.is_empty() {
            let label: SharedString = if open {
                t.hide_earlier.into()
            } else {
                t.show_earlier(self.earlier.len() as f64).into()
            };
            term = term.element(Earlier {
                id: (id, "earlier").into(),
                label,
                open,
                toggle: Rc::new(move |_, cx| {
                    own.update(cx, |open, cx| {
                        *open = !*open;
                        cx.notify();
                    })
                }),
            });
        }
        term.child(out)
    }
}

type Toggle = Rc<dyn Fn(&mut Window, &mut App)>;

/// The way to what came before the tail: a control over the block, not one of its lines.
#[derive(IntoElement)]
struct Earlier {
    id: ElementId,
    label: SharedString,
    open: bool,
    toggle: Toggle,
}

impl RenderOnce for Earlier {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let forced = forced::take(Kind::new("button"));
        let mut pressable = Pressable::new(self.id.clone(), self.label.clone(), forced);
        pressable.expanded = Some(self.open);
        let toggle = self.toggle;
        pressable.on_click = Some(Rc::new(move |_, window, cx| toggle(window, cx)));
        let (root, pointer) = pressable.build(window, cx);
        el(&STYLES, "earlier")
            .tag("button")
            .id(self.id.clone())
            .attr("aria-expanded", if self.open { "true" } else { "false" })
            .pointer(pointer)
            .on(root)
            .observed()
            .child(
                el(&STYLES, "chevron").tag("svg").styling(
                    Turning::new(
                        (self.id, "turn"),
                        IconName::ChevronU,
                        IconName::ChevronD,
                        180.,
                        10.,
                    )
                    .turned(self.open),
                ),
            )
            .text(self.label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_line_takes_off_colour_title_and_link_codes() {
        assert_eq!(
            plain_terminal_line("\u{1b}[31mFAIL\u{1b}[0m a.test.ts"),
            "FAIL a.test.ts"
        );
        assert_eq!(plain_terminal_line("\u{1b}]0;bun test\u{7}done"), "done");
        assert_eq!(
            plain_terminal_line("see \u{1b}]8;;https://a.test\u{1b}\\a.test\u{1b}]8;;\u{1b}\\"),
            "see a.test"
        );
    }

    #[test]
    fn plain_line_keeps_a_log_of_unended_title_codes_as_text() {
        let line = "\u{1b}]".repeat(50_000);
        assert_eq!(plain_terminal_line(&line), line);
    }

    #[test]
    fn reads_errors_by_a_cross_or_the_word() {
        assert!(is_terminal_error("  ✗ renders the card"));
        assert!(is_terminal_error("Error: Port 5173 is already in use"));
        assert!(is_terminal_error("error when starting dev server:"));
        assert!(is_terminal_error("TS2322 [ERROR] no"));
        assert!(!is_terminal_error("0 errors"));
        assert!(!is_terminal_error(
            "    at Server.onError (file:///a.js:1:1)"
        ));
        assert!(!is_terminal_error("9:41:07 AM [vite] hmr update"));
    }

    #[test]
    fn takes_escape_codes_off_a_line() {
        assert_eq!(plain_terminal_line("\u{1b}[32m✓\u{1b}[0m built"), "✓ built");
        assert_eq!(
            plain_terminal_line("\u{1b}]8;;http://a\u{7}link\u{1b}]8;;\u{1b}\\"),
            "link"
        );
        assert_eq!(plain_terminal_line("\u{1b}]0;title"), "\u{1b}]0;title");
        assert_eq!(plain_terminal_line("plain"), "plain");
    }

    #[test]
    fn tidy_takes_off_the_indent_every_line_shares() {
        assert_eq!(
            tidy_terminal_lines(&["   ✓ a", "     ✓ a/b", "", "   ✗ c"], None),
            ["✓ a", "  ✓ a/b", "", "✗ c"]
        );
    }

    #[test]
    fn tidy_drops_the_padding_wc_sets_its_count_in() {
        assert_eq!(
            tidy_terminal_lines(
                &["docs/a.md", "      95"],
                Some("ls docs; ls docs/decisions | wc -l")
            ),
            ["docs/a.md", "95"]
        );
        assert_eq!(
            tidy_terminal_lines(&["      95"], Some("cat a | wc -l")),
            ["95"]
        );
        assert_eq!(
            tidy_terminal_lines(&["  12 docs/a.md", "   3 docs/b.md"], None),
            ["12 docs/a.md", " 3 docs/b.md"]
        );
    }

    #[test]
    fn tidy_leaves_lines_without_indent_as_they_are() {
        assert_eq!(tidy_terminal_lines(&["a", "  b"], None), ["a", "  b"]);
        assert!(tidy_terminal_lines::<&str>(&[], None).is_empty());
    }

    #[test]
    fn tidy_keeps_an_indented_number_where_it_sits() {
        assert_eq!(
            tidy_terminal_lines(&["values:", "  - 1", "    2"], None),
            ["values:", "  - 1", "    2"]
        );
        assert_eq!(
            tidy_terminal_lines(&["counts:", "  total:", "      95"], None),
            ["counts:", "  total:", "      95"]
        );
        assert_eq!(
            tidy_terminal_lines(&["retries", "  3", "  12"], None),
            ["retries", "  3", "  12"]
        );
        for command in [
            "cat config.yaml",
            "wc -l a | cat config.yaml",
            "cat a | wc -l; cat config.yaml",
        ] {
            assert_eq!(
                tidy_terminal_lines(&["value:", "      95"], Some(command)),
                ["value:", "      95"]
            );
        }
    }

    #[test]
    fn errors_are_crosses_and_the_word() {
        assert!(is_terminal_error("  ✗ refunds"));
        assert!(is_terminal_error("TypeError: error in x"));
        assert!(is_terminal_error("Error"));
        assert!(!is_terminal_error("0 errors"));
        assert!(!is_terminal_error("terrors"));
    }
}

#[cfg(test)]
mod window_tests {
    //! The web's `Terminal/terminal.test.ts` (8 cases: 7 are `tests` above, and "tidyTerminalLines on structured
    //! output" is `tidy_keeps_an_indented_number_where_it_sits`), `terminalClipboard.test.ts` (1 case) and
    //! `terminalSession.test.ts` (21 cases).
    //!
    //! Skipped, all of `terminalClipboard.test.ts` and `terminalSession.test.ts`: their subject is
    //! `chrome/TerminalView/session` (`TerminalSession`, which holds an xterm.js terminal in the DOM: OSC 52 and the
    //! navigator's clipboard, its keys, `document.fonts`, `clientWidth`, drag-and-drop of a `File`, `themeOf` of the
    //! page's CSS variables). It belongs to the `chrome` area, outside `kit-thread`, and has no counterpart here: the
    //! thread's `Terminal` draws what a command printed, as lines, and takes no keys, clipboard or drops.
}
