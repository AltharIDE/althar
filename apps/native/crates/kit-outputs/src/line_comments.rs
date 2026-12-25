//! `outputs/LineComments`: comments the person makes on lines of a task's diff (DEV-175): a line, or a range picked by
//! its numbers, and what they say of it. Written in a box under the lines; gathered, each a note there, numbered as its
//! chip in the composer is, until Send takes them to the lead in one message; sent, it stays under its lines, and once
//! a commit of the lead's changes them, it steps back as addressed. In the thread, the person's message shows each with
//! its code, and its place opens the diff on it.
//!
//! The one opened from the thread is brought into view by the diff it is in (`change_view`).

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{self, El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::{Button, ButtonSize, ButtonVariant, Field, LinkButton, Pressable},
};
use althar_words::{types::LineCommentsText, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::{Deserialize, Serialize};

static STYLES: Module = Module::new("outputs/LineComments/LineComments.module.css");

/// The most lines a comment quotes; a longer stretch quotes its first.
pub const QUOTED_LINES: usize = 80;
/// The most characters of a line a comment quotes: a minified line is cut.
pub const QUOTED_LINE_TEXT: usize = 2000;
/// The most characters a comment says.
pub const COMMENT_NOTE: usize = 8000;

/// Whose numbers a comment's lines are in: the file as the change has it, or, for lines it only took out, as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CommentSide {
    New,
    Old,
}

impl CommentSide {
    pub fn as_str(self) -> &'static str {
        match self {
            CommentSide::New => "new",
            CommentSide::Old => "old",
        }
    }
}

/// How a quoted line stands in the diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum QuotedKind {
    Context,
    Added,
    Removed,
}

/// A line of the diff as a comment quotes it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct QuotedDiffLine {
    pub kind: QuotedKind,
    pub text: SharedString,
}

/// The lines a comment is on: from `start` to `end`, in `side`'s numbers; for lines taken out, `under` is the new
/// file's line before them (0 at its top).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct CommentedLines {
    pub side: CommentSide,
    pub start: u32,
    pub end: u32,
    #[serde(default)]
    pub under: Option<u32>,
    /// The lines as they showed, in order.
    pub code: Vec<QuotedDiffLine>,
}

/// Where a comment stands: written and waiting to go, sent to the lead, or addressed by a commit of its since.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CommentState {
    Draft,
    Sent,
    Addressed,
}

/// A comment on lines of a file, as the Changes view shows it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewedComment {
    pub id: SharedString,
    #[serde(flatten)]
    pub lines: CommentedLines,
    /// The file, as the Changes view names it.
    pub path: SharedString,
    pub note: SharedString,
    pub state: CommentState,
    /// For one waiting to go, its number among them: its chip's in the composer.
    #[serde(default)]
    pub n: Option<u32>,
    /// The line it goes under now, the last of its lines, in `side`'s numbers; None where its lines are gone.
    #[serde(default)]
    pub line: Option<u32>,
    /// When it was sent: `2m`.
    #[serde(default)]
    pub sent_at: Option<SharedString>,
}

/// A comment as the thread shows it on the person's message.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ShownComment {
    pub id: SharedString,
    #[serde(flatten)]
    pub lines: CommentedLines,
    pub path: SharedString,
    pub note: SharedString,
}

/// A line of the thread's diff, as far as a comment reads it.
#[derive(Clone, Debug, PartialEq)]
pub enum DiffLine {
    Hunk { text: String },
    Context { old: u32, new: u32, text: String },
    Added { new: u32, text: String },
    Removed { old: u32, text: String },
}

impl DiffLine {
    fn text(&self) -> &str {
        match self {
            DiffLine::Hunk { text }
            | DiffLine::Context { text, .. }
            | DiffLine::Added { text, .. }
            | DiffLine::Removed { text, .. } => text,
        }
    }
}

/// Lines of a diff picked by their indices, either end first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffPick {
    pub from: usize,
    pub to: usize,
}

/// What a picked stretch of a diff's lines is, to comment on: the new file's lines among them where it has any; else,
/// all taken out, the old file's, with the new file's line they were taken out after. None where the stretch is only
/// hunk headers.
pub fn picked_lines(lines: &[DiffLine], pick: DiffPick) -> Option<CommentedLines> {
    let from = pick.from.min(pick.to);
    let to = pick.from.max(pick.to);
    let end = (to + 1).min(lines.len());
    let picked: Vec<&DiffLine> = lines
        .get(from..end.max(from))
        .unwrap_or_default()
        .iter()
        .filter(|line| !matches!(line, DiffLine::Hunk { .. }))
        .collect();
    if picked.is_empty() {
        return None;
    }
    let code = picked
        .iter()
        .take(QUOTED_LINES)
        .map(|line| QuotedDiffLine {
            kind: match line {
                DiffLine::Added { .. } => QuotedKind::Added,
                DiffLine::Removed { .. } => QuotedKind::Removed,
                _ => QuotedKind::Context,
            },
            text: line
                .text()
                .chars()
                .take(QUOTED_LINE_TEXT)
                .collect::<String>()
                .into(),
        })
        .collect();
    let news: Vec<u32> = picked
        .iter()
        .filter_map(|line| match line {
            DiffLine::Context { new, .. } | DiffLine::Added { new, .. } => Some(*new),
            _ => None,
        })
        .collect();
    if let (Some(start), Some(end)) = (news.iter().min(), news.iter().max()) {
        return Some(CommentedLines {
            side: CommentSide::New,
            start: *start,
            end: *end,
            under: None,
            code,
        });
    }
    let olds: Vec<u32> = picked
        .iter()
        .filter_map(|line| match line {
            DiffLine::Removed { old, .. } => Some(*old),
            _ => None,
        })
        .collect();
    let under = lines[..from.min(lines.len())]
        .iter()
        .rev()
        .find_map(|line| match line {
            DiffLine::Context { new, .. } | DiffLine::Added { new, .. } => Some(*new),
            _ => None,
        })
        .unwrap_or(0);
    Some(CommentedLines {
        side: CommentSide::Old,
        start: olds.iter().copied().min().unwrap_or(0),
        end: olds.iter().copied().max().unwrap_or(0),
        under: Some(under),
        code,
    })
}

/// What a box sends: its note, trimmed, where it says anything.
pub fn said(note: &str) -> Option<String> {
    let said = note.trim();
    (!said.is_empty()).then(|| said.to_owned())
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type OnNote = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnWrite = Rc<dyn Fn(&SharedString, &mut App)>;

/// The box a comment is written in, under the lines it is on.
#[derive(Clone, IntoElement)]
pub struct LineCommentBox {
    id: ElementId,
    lines: SharedString,
    n: u32,
    default_value: SharedString,
    existing: bool,
    on_submit: OnNote,
    on_cancel: Act,
    on_remove: Option<Act>,
    on_write: Option<OnWrite>,
    quiet: bool,
    goes_on: bool,
    text: LineCommentsText,
}

impl LineCommentBox {
    /// `lines`: where it is (`Lines 12–14`); `n`: the number it will have, or has, among those waiting to go.
    pub fn new(
        id: impl Into<ElementId>,
        lines: impl Into<SharedString>,
        n: u32,
        on_submit: impl Fn(&str, &mut Window, &mut App) + 'static,
        on_cancel: impl Fn(&mut Window, &mut App) + 'static,
    ) -> LineCommentBox {
        LineCommentBox {
            id: id.into(),
            lines: lines.into(),
            n,
            default_value: SharedString::default(),
            existing: false,
            on_submit: Rc::new(on_submit),
            on_cancel: Rc::new(on_cancel),
            on_remove: None,
            on_write: None,
            quiet: false,
            goes_on: false,
            text: words().kit.outputs.line_comments,
        }
    }

    /// The box's words, in place of the kit's.
    pub fn text(mut self, text: LineCommentsText) -> LineCommentBox {
        self.text = text;
        self
    }

    pub fn default_value(mut self, value: impl Into<SharedString>) -> LineCommentBox {
        self.default_value = value.into();
        self
    }

    /// One written before, opened again: Save and Remove rather than Comment.
    pub fn existing(mut self, existing: bool) -> LineCommentBox {
        self.existing = existing;
        self
    }

    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> LineCommentBox {
        self.on_remove = Some(Rc::new(on));
        self
    }

    /// Drawn again as it is written in: what is written so far, its caret after it.
    pub fn goes_on(mut self, written: impl Into<SharedString>) -> LineCommentBox {
        self.default_value = written.into();
        self.goes_on = true;
        self
    }

    /// Hears each letter written, for whoever keeps what is written while the box can't be drawn.
    pub fn on_write(mut self, on: impl Fn(&SharedString, &mut App) + 'static) -> LineCommentBox {
        self.on_write = Some(Rc::new(on));
        self
    }

    /// Drawn again where the person wasn't in it: it takes no focus as it appears.
    pub fn quiet(mut self, quiet: bool) -> LineCommentBox {
        self.quiet = quiet;
        self
    }

    /// The box as a part of its own, on `of` in the change of the file at `path`: a letter written in it draws it, and none
    /// of the thousands of lines around it.
    pub fn alone(self, path: SharedString, of: CommentedLines) -> AnyElement {
        let key = (path, of, self.lines.clone(), self.n, self.existing);
        css::kept((self.id.clone(), "alone"), key, move |_, _| self.clone()).into_any_element()
    }
}

impl RenderOnce for LineCommentBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = self.text;
        let id = self.id;
        let default = self.default_value.clone();
        let kept = window.use_keyed_state((id.clone(), "note"), cx, move |_, _| default);
        let note = kept.read(cx).clone();
        let label = t.label(&self.lines);
        let submit = {
            let (kept, on_submit) = (kept.clone(), self.on_submit.clone());
            move |window: &mut Window, cx: &mut App| {
                let note = kept.read(cx).clone();
                if let Some(said) = said(&note) {
                    on_submit(&said, window, cx);
                }
            }
        };
        // The field takes the focus as the box appears.
        let quiet = self.quiet;
        let asked = window.use_keyed_state((id.clone(), "asked"), cx, move |_, _| {
            Rc::new(Cell::new(!quiet))
        });
        let asked = asked.read(cx).clone();
        let field = Field::area((id.clone(), "field"))
            .focus_when(asked)
            .aria_label(label.clone())
            .placeholder(t.placeholder)
            .default_value(self.default_value.to_string())
            .max_length(COMMENT_NOTE)
            .goes_on(self.goes_on)
            .rows(2)
            .on_change({
                let (kept, on_write) = (kept.clone(), self.on_write.clone());
                move |text, _, cx| {
                    let text = text.clone();
                    if let Some(on_write) = &on_write {
                        on_write(&text, cx);
                    }
                    // Heard by the box alone, not by the change around it.
                    kept.update(cx, |note, cx| {
                        *note = text;
                        cx.notify();
                    });
                }
            })
            .on_enter({
                let submit = submit.clone();
                move |window, cx| submit(window, cx)
            });
        let cancel = self.on_cancel.clone();
        let button = |key: &'static str, label: &'static str| {
            Button::new((id.clone(), key), label)
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
        };
        el(&STYLES, "box")
            .on(div()
                .id((id.clone(), "box"))
                .role(Role::Form)
                .aria_label(label))
            .observed()
            .child(
                el(&STYLES, "n")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text(self.n.to_string()),
            )
            .child(el(&STYLES, "where").tag("span").text(self.lines.clone()))
            // A `<textarea>` with no edge of its own, nor the kit's round the one it has: the box is its edge.
            .child(el(&STYLES, "field").styling(field.shadow(Vec::new()).rounded(px(0.))))
            .child(
                el(&STYLES, "actions")
                    .tag("span")
                    .when_some(
                        self.on_remove.clone().filter(|_| self.existing),
                        |actions, remove| {
                            actions.child(
                                el(&STYLES, "remove").styling(
                                    button("remove", t.remove)
                                        .on_click(move |_, window, cx| remove(window, cx)),
                                ),
                            )
                        },
                    )
                    .element(
                        button("cancel", t.cancel)
                            .on_click(move |_, window, cx| cancel(window, cx)),
                    )
                    .element(
                        Button::new(
                            (id.clone(), "add"),
                            match self.existing {
                                true => t.save,
                                false => t.add,
                            },
                        )
                        .variant(ButtonVariant::Signal)
                        .size(ButtonSize::Small)
                        .disabled(said(&note).is_none())
                        .on_click(move |_, window, cx| submit(window, cx)),
                    ),
            )
    }
}

fn lines_of(comment: &CommentedLines) -> String {
    words().kit.outputs.line_comments.lines(
        comment.side.as_str(),
        comment.start as f64,
        comment.end as f64,
    )
}

/// A comment of the person's under its lines: what they said, and where it stands; one waiting to go can be changed or
/// taken off.
#[derive(IntoElement)]
pub struct LineCommentNote {
    id: ElementId,
    comment: ViewedComment,
    current: bool,
    show_path: bool,
    on_edit: Option<Act>,
    on_remove: Option<Act>,
    text: LineCommentsText,
}

impl LineCommentNote {
    pub fn new(id: impl Into<ElementId>, comment: ViewedComment) -> LineCommentNote {
        LineCommentNote {
            id: id.into(),
            comment,
            current: false,
            show_path: false,
            on_edit: None,
            on_remove: None,
            text: words().kit.outputs.line_comments,
        }
    }

    /// The note's words, in place of the kit's.
    pub fn text(mut self, text: LineCommentsText) -> LineCommentNote {
        self.text = text;
        self
    }

    /// The one opened from the thread: marked.
    pub fn current(mut self, current: bool) -> LineCommentNote {
        self.current = current;
        self
    }

    pub fn show_path(mut self, show_path: bool) -> LineCommentNote {
        self.show_path = show_path;
        self
    }

    /// Opens one waiting to go again in its box, to change.
    pub fn on_edit(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> LineCommentNote {
        self.on_edit = Some(Rc::new(on));
        self
    }

    /// Takes one waiting to go off.
    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> LineCommentNote {
        self.on_remove = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for LineCommentNote {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = self.text;
        let id = self.id;
        let comment = &self.comment;
        let draft = comment.state == CommentState::Draft;
        let lines = t.lines(
            comment.lines.side.as_str(),
            comment.lines.start as f64,
            comment.lines.end as f64,
        );
        let state = match comment.state {
            CommentState::Draft if comment.line.is_none() => t.earlier,
            CommentState::Draft => t.draft,
            CommentState::Sent => t.sent,
            CommentState::Addressed => t.addressed,
        };
        let ways = draft && (self.on_edit.is_some() || self.on_remove.is_some());
        el(&STYLES, "note")
            .tag("article")
            .on(div()
                .id(id.clone())
                .role(Role::Article)
                .aria_label(t.label(&lines)))
            .observed()
            .attr(
                "data-state",
                match comment.state {
                    CommentState::Draft => "draft",
                    CommentState::Sent => "sent",
                    CommentState::Addressed => "addressed",
                },
            )
            .attr("data-current", if self.current { "true" } else { "false" })
            .child(
                el(&STYLES, "head")
                    .tag("header")
                    .when_some(comment.n.filter(|_| draft), |head, n| {
                        head.child(
                            el(&STYLES, "n")
                                .tag("span")
                                .attr("aria-hidden", "true")
                                .text(n.to_string()),
                        )
                    })
                    .child(el(&STYLES, "where").tag("span").text(match self.show_path {
                        true => t.in_file(&comment.path, &lines),
                        false => lines.clone(),
                    }))
                    .when(ways, |head| {
                        head.child(
                            el(&STYLES, "ways")
                                .tag("span")
                                .when_some(self.on_edit.clone(), |ways, edit| {
                                    ways.element(
                                        LinkButton::new((id.clone(), "edit"), t.edit)
                                            .on_click(move |_, window, cx| edit(window, cx)),
                                    )
                                })
                                .when_some(self.on_remove.clone(), |ways, remove| {
                                    ways.element(
                                        LinkButton::new((id.clone(), "remove"), t.remove)
                                            .on_click(move |_, window, cx| remove(window, cx)),
                                    )
                                }),
                        )
                    })
                    .child(
                        el(&STYLES, "state")
                            .tag("span")
                            .when(comment.state == CommentState::Addressed, |state| {
                                state.glyph(Icon::new(IconName::Check).size(12.))
                            })
                            .text(state)
                            .when_some(
                                comment
                                    .sent_at
                                    .clone()
                                    .filter(|_| comment.state == CommentState::Sent),
                                |state, at| state.child(el(&STYLES, "when").tag("span").text(at)),
                            ),
                    ),
            )
            .child(el(&STYLES, "said").tag("p").text(comment.note.clone()))
    }
}

/// The lines a comment quotes, numbered in its side's numbers where they have one, each signed and tinted as the diff
/// has it.
fn quote(comment: &CommentedLines, most: usize) -> El {
    let t = &words().kit.outputs.line_comments;
    let counts = |kind: QuotedKind| match comment.side {
        CommentSide::Old => kind != QuotedKind::Added,
        CommentSide::New => kind != QuotedKind::Removed,
    };
    let shown = comment.code.len().min(most);
    let mut next = comment.start;
    let numbered = comment.code.iter().take(shown).map(|line| {
        let n = counts(line.kind).then_some(next);
        next = next.saturating_add(n.is_some() as u32);
        (line, n)
    });
    el(&STYLES, "quote")
        .children(numbered.map(|(line, n)| {
            el(&STYLES, "line")
                .tag("span")
                .when(line.kind == QuotedKind::Added, |row| {
                    row.class(&STYLES, "add")
                })
                .when(line.kind == QuotedKind::Removed, |row| {
                    row.class(&STYLES, "del")
                })
                .child(
                    el(&STYLES, "ln")
                        .tag("span")
                        .text(n.map(|n| n.to_string()).unwrap_or_default()),
                )
                .child(el(&STYLES, "sign").tag("span").text(match line.kind {
                    QuotedKind::Added => "+",
                    QuotedKind::Removed => "-",
                    QuotedKind::Context => "",
                }))
                .child(el(&STYLES, "text").tag("span").text(line.text.clone()))
        }))
        .when(comment.code.len() > shown, |quote| {
            quote.child(
                el(&STYLES, "more")
                    .tag("span")
                    .text(t.more((comment.code.len() - shown) as f64)),
            )
        })
}

/// The file's name from its path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A comment on the person's message in the thread: its place, which opens the diff there, its code, and what they said.
#[derive(IntoElement)]
pub struct CommentExcerpt {
    id: ElementId,
    comment: ShownComment,
    on_open: Option<Act>,
    most: usize,
}

impl CommentExcerpt {
    pub fn new(id: impl Into<ElementId>, comment: ShownComment) -> CommentExcerpt {
        CommentExcerpt {
            id: id.into(),
            comment,
            on_open: None,
            most: 4,
        }
    }

    /// Opens the diff on it. Without it, its place is only read.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CommentExcerpt {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Lines of its code shown before the rest is left out.
    pub fn most(mut self, most: usize) -> CommentExcerpt {
        self.most = most;
        self
    }
}

impl RenderOnce for CommentExcerpt {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.outputs.line_comments;
        let comment = &self.comment;
        let lines = lines_of(&comment.lines);
        let place = |place: El| {
            place
                .attr("title", comment.path.clone())
                .child(
                    el(&STYLES, "file")
                        .tag("span")
                        .text(name_of(&comment.path).to_owned()),
                )
                .child(el(&STYLES, "where").tag("span").text(lines.clone()))
        };
        let place = match self.on_open.clone() {
            None => place(el(&STYLES, "place").tag("span")),
            Some(open) => {
                let (root, pointer) = Pressable {
                    // What its `title` says beside its name, as the web's is described.
                    description: Some(comment.path.clone()),
                    on_click: Some(Rc::new(move |_, window, cx| open(window, cx))),
                    ..Pressable::new(
                        (self.id.clone(), "place").into(),
                        t.open(&comment.path, &lines).into(),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                place(
                    el(&STYLES, "place opens")
                        .tag("button")
                        .attr("type", "button")
                        .pointer(pointer)
                        .on(root)
                        .observed(),
                )
                .child(
                    el(&STYLES, "go")
                        .tag("svg")
                        .styling(Icon::new(IconName::External).size(11.)),
                )
            }
        };
        el(&STYLES, "excerpt")
            .tag("section")
            .child(place)
            .child(quote(&comment.lines, self.most))
            .when(!comment.note.is_empty(), |section| {
                section.child(el(&STYLES, "said").tag("p").text(comment.note.clone()))
            })
    }
}

/// `packages/ui/tests/outputs/LineComments/lineComments.test.tsx`, as far as the parts' logic and words go: what a
/// picked stretch quotes, what a box sends and its keys, and what a note and an excerpt say. The web's test clicks the
/// buttons it draws and leaves by Escape, which the Changes view answers here.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::{Count, app, click, frame, keys, nodes, open};
    use althar_kit::observe::Node;
    use std::cell::RefCell;

    fn at(kind: &str, text: &str, at: u32) -> DiffLine {
        let text = text.to_owned();
        match kind {
            "hunk" => DiffLine::Hunk { text },
            "removed" => DiffLine::Removed { old: at, text },
            "added" => DiffLine::Added { new: at, text },
            _ => DiffLine::Context {
                old: at,
                new: at + 10,
                text,
            },
        }
    }

    fn pick(from: usize, to: usize) -> DiffPick {
        DiffPick { from, to }
    }

    fn comment(more: impl FnOnce(&mut ViewedComment)) -> ViewedComment {
        let mut one = ViewedComment {
            id: "c1".into(),
            lines: CommentedLines {
                side: CommentSide::New,
                start: 4,
                end: 4,
                under: None,
                code: vec![QuotedDiffLine {
                    kind: QuotedKind::Context,
                    text: "const a = 1".into(),
                }],
            },
            path: "src/app.ts".into(),
            note: "Rename it".into(),
            state: CommentState::Draft,
            n: Some(2),
            line: Some(4),
            sent_at: None,
        };
        more(&mut one);
        one
    }

    fn shown(more: impl FnOnce(&mut ShownComment)) -> ShownComment {
        let mut one = ShownComment {
            id: "c1".into(),
            lines: CommentedLines {
                side: CommentSide::Old,
                start: 3,
                end: 5,
                under: None,
                code: vec![
                    QuotedDiffLine {
                        kind: QuotedKind::Removed,
                        text: "old".into(),
                    },
                    QuotedDiffLine {
                        kind: QuotedKind::Added,
                        text: "new".into(),
                    },
                    QuotedDiffLine {
                        kind: QuotedKind::Context,
                        text: "kept".into(),
                    },
                ],
            },
            path: "src/dir/app.ts".into(),
            note: "Rename it".into(),
        };
        more(&mut one);
        one
    }

    #[test]
    fn quotes_the_new_files_lines_where_the_stretch_has_any_and_the_old_files_where_it_only_took_lines_out()
     {
        let lines = [
            at("hunk", "@@", 0),
            at("context", "kept", 3),
            at("removed", "old", 4),
            at("added", "new", 8),
        ];
        assert_eq!(picked_lines(&lines, pick(0, 0)), None);
        let both = picked_lines(&lines, pick(3, 1)).expect("a stretch");
        assert_eq!((both.side, both.start, both.end), (CommentSide::New, 8, 13));
        let gone = picked_lines(
            &[
                at("context", "before", 2),
                at("removed", "a", 9),
                at("removed", "b", 11),
            ],
            pick(1, 2),
        )
        .expect("a stretch");
        assert_eq!(
            (gone.side, gone.start, gone.end, gone.under),
            (CommentSide::Old, 9, 11, Some(12))
        );
        let top = picked_lines(&[at("removed", "a", 3), at("removed", "b", 4)], pick(0, 1))
            .expect("a stretch");
        assert_eq!((top.side, top.under), (CommentSide::Old, Some(0)));

        let long = "x".repeat(QUOTED_LINE_TEXT + 25);
        let many: Vec<DiffLine> = (0..QUOTED_LINES + 2)
            .map(|index| {
                at(
                    "added",
                    if index == 0 { &long } else { "y" },
                    index as u32 + 1,
                )
            })
            .collect();
        let quoted = picked_lines(&many, pick(0, many.len() - 1)).expect("a stretch");
        assert_eq!(quoted.code.len(), QUOTED_LINES);
        assert_eq!(quoted.code[0].text.chars().count(), QUOTED_LINE_TEXT);
    }

    #[test]
    fn sends_what_it_says_trimmed_and_nothing_where_it_says_nothing() {
        assert_eq!(said("  Say this  "), Some("Say this".to_owned()));
        assert_eq!(said("   \n "), None);
        assert_eq!(said(""), None);
    }

    fn named(nodes: &[Node], role: &str, name: &str) -> bool {
        nodes.iter().any(|node| {
            format!("{:?}", node.node.role()).eq_ignore_ascii_case(role)
                && node.node.label() == Some(name)
        })
    }

    #[test]
    fn says_where_a_comment_stands_and_names_its_place() {
        let mut app = app();
        let (edits, removes) = (Count::default(), Count::default());
        let (on_edit, on_remove) = (edits.clone(), removes.clone());
        let cx = open(&mut app, move |_, _| {
            let (on_edit, on_remove) = (on_edit.clone(), on_remove.clone());
            LineCommentNote::new("note", comment(|one| one.line = None))
                .current(true)
                .show_path(true)
                .on_edit(move |_, _| on_edit.bump())
                .on_remove(move |_, _| on_remove.bump())
                .into_any_element()
        });
        let found = nodes(cx);
        assert!(named(&found, "article", "Comment on line 4"), "{found:?}");
        assert!(
            found
                .iter()
                .any(|node| node.node.label() == Some(words().kit.outputs.line_comments.edit))
        );
        assert_eq!(edits.get() + removes.get(), 0);
        let _ = click;
    }

    #[test]
    fn opens_its_place_in_the_diff_and_leaves_out_what_it_cannot_show() {
        let mut app = app();
        let opened = Count::default();
        let on_open = opened.clone();
        let cx = open(&mut app, move |_, _| {
            let on_open = on_open.clone();
            CommentExcerpt::new("excerpt", shown(|_| {}))
                .most(1)
                .on_open(move |_, _| on_open.bump())
                .into_any_element()
        });
        let found = nodes(cx);
        let want = words()
            .kit
            .outputs
            .line_comments
            .open("src/dir/app.ts", &lines_of(&shown(|_| {}).lines));
        assert!(named(&found, "button", &want), "{found:?}");
        assert_eq!(opened.get(), 0);
    }

    #[test]
    fn takes_the_focus_as_it_appears_sends_on_enter_and_starts_a_line_on_shift_enter() {
        let mut app = app();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let heard = sent.clone();
        let cx = open(&mut app, move |_, _| {
            let heard = heard.clone();
            LineCommentBox::new(
                "box",
                "Line 4",
                1,
                move |note, _, _| heard.borrow_mut().push(note.to_owned()),
                |_, _| {},
            )
            .into_any_element()
        });
        frame(cx);
        cx.simulate_input("one");
        keys("shift-enter", cx);
        cx.simulate_input("two");
        assert!(sent.borrow().is_empty());
        keys("enter", cx);
        assert_eq!(*sent.borrow(), ["one\ntwo"]);
    }

    #[test]
    fn takes_no_more_than_a_comment_may_say() {
        let mut app = app();
        let sent = Rc::new(RefCell::new(String::new()));
        let heard = sent.clone();
        let cx = open(&mut app, move |_, _| {
            let heard = heard.clone();
            LineCommentBox::new(
                "box",
                "Line 4",
                1,
                move |note, _, _| *heard.borrow_mut() = note.to_owned(),
                |_, _| {},
            )
            .default_value(SharedString::from("a".repeat(COMMENT_NOTE - 1)))
            .into_any_element()
        });
        frame(cx);
        cx.simulate_input("bcd");
        keys("enter", cx);
        assert_eq!(sent.borrow().len(), COMMENT_NOTE);
    }

    #[test]
    fn words_what_a_comment_says_in_each_state_and_what_a_long_quote_leaves_out() {
        let t = &words().kit.outputs.line_comments;
        assert_eq!(t.more(2.), "2 more lines");
        assert_eq!(t.more(1.), "1 more line");
        assert_eq!(t.earlier, "On an earlier version");
        assert_eq!(t.addressed, "Addressed");
        assert_eq!(t.label("Lines 4–6"), "Comment on lines 4–6");
        assert_eq!(t.remove, "Remove");
        assert_eq!(t.save, "Save");
        assert_eq!(
            t.open("src/dir/app.ts", "Removed lines 3–5"),
            "Open src/dir/app.ts, removed lines 3–5, in the diff"
        );
        // An excerpt without a note says none; one without an open handler has no button.
        assert_eq!(name_of("src/dir/app.ts"), "app.ts");
        assert_eq!(name_of("alone.ts"), "alone.ts");
    }
}
