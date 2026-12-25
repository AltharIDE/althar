//! `outputs/ChangeView`: what a task changed, file by file, over the whole window: the files on the left, with how
//! each changed and how much, and the one you're on as a diff beside them. What isn't committed yet says so, since
//! only commits are pushed. Escape closes it; j and k, or the arrows, go through the files.
//!
//! A markdown file opens as a page with what the change added tinted and what it took out drawn where it was
//! (Changes); Rendered is the page as it is now, with nothing marked, and Source is its diff, as any file's. M goes
//! through them. A finding's line is in the source, so the file a finding is jumped to opens there.
//!
//! A file the host shows itself (a picture, a PDF, a workbook) is shown as it was and as it is, in place of a line
//! that says it isn't text; one kept as text too, a drawing, a table or a notebook, has its diff beside that.
//!
//! With a review's findings, each is a note under the line it is about, and the files they name come first, worst
//! finding first, each saying how many it has; one the change left alone is listed too, as is what isn't about a
//! file at all. [ and ] go from finding to finding, worst first.
//!
//! Where the person can comment, a line's number picks it, Shift with it a range, and a box under the lines takes what
//! they say. Those waiting to go are notes under their lines, numbered as the composer's chips are, until Send takes
//! them to the lead in one message; sent ones stay there, stepping back once a commit addresses them.
//!
//! A modal dialog: mount it to open it, and stop drawing it on close. Where it isn't the web's: focus goes back to
//! what had it as it opened when it closes by its own ways (Escape, Close, a press outside), since a part that is no
//! longer drawn can't give it; and a comment's box leaves on Escape here, not in the box itself.

use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _},
    css::{self, El, Latest, Module, el},
    files::{FileFormat, format_of, is_shown_format, is_written_format},
    fonts::Family,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::{self, Observe as _, Said},
    primitives::{
        ActionButton, Button, ButtonSize, ButtonVariant, InLayer, Layer, OptionTip, Path,
        Pressable, Problem, Segmented, SegmentedOption, Spinner, SpinnerSize, Tabbing as _,
        WithOverlay, after_frame, current_layer, loop_tab, spoken_path,
    },
    text::{Selection, selectable},
};
use althar_kit_reads::{
    code::{folder_of, is_markdown_path},
    diff::{
        Diff, DiffLine as ShownLine, DiffLines, DiffNote, DiffPick as ShownPick, Row, folded,
        note_at,
    },
    finding_note::{
        FindingNote, FindingNoteProps, FindingWeight, NotedFinding, NotedFindingState, heavy_weight,
    },
    markdown::{
        DrawImage, FileImage, Markdown, MarkdownFile, MarkdownMarks, MarkdownSize, OpenPath,
        mark_changes,
    },
};
use althar_tokens as tokens;
use althar_words::{
    types::{ChangeViewText as ViewWords, LineCommentsText},
    words,
};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement as _, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, TextRun, WeakFocusHandle, Window, canvas, div,
    point, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    CommentSide, CommentState, CommentedLines, DiffLine as QuoteLine, DiffPick as QuotePick,
    LineCommentBox, LineCommentNote, ViewedComment, picked_lines,
};

static STYLES: Module = Module::new("outputs/ChangeView/ChangeView.module.css");
static FILE_CHANGES: Module = Module::new("primitives/FileChanges/FileChanges.module.css");

/// A comment the person wrote on lines of a file, to gather.
#[derive(Clone, Debug, PartialEq)]
pub struct NewComment {
    pub lines: CommentedLines,
    pub path: SharedString,
    pub note: SharedString,
}

/// How a file changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangedFileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}

/// A file of the change.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewedFile {
    pub path: SharedString,
    /// Where it was, for a file that moved.
    #[serde(default)]
    pub from: Option<SharedString>,
    pub status: ChangedFileStatus,
    pub add: u32,
    pub del: u32,
    #[serde(default)]
    pub binary: bool,
    /// Some of its change isn't committed yet.
    #[serde(default)]
    pub uncommitted: bool,
    /// Made by a tool, not written: a lockfile, a snapshot, a build's output. It goes last, its diff folded until
    /// asked for.
    #[serde(default)]
    pub generated: bool,
    /// Left as it was by the change: listed because a finding names it.
    #[serde(default)]
    pub untouched: bool,
}

/// A review's finding, where it is in the change now.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewedFinding {
    #[serde(flatten)]
    pub noted: NotedFinding,
    /// The file it is about, as the list names it; `None` for one about no file of the change.
    #[serde(default)]
    pub path: Option<SharedString>,
    /// The line of that file it is about now; `None` where it names the file alone.
    #[serde(default)]
    pub line: Option<u32>,
}

/// The file you're on: its diff while it's read, once it's read, or why it couldn't be.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum FileView {
    Loading,
    Failed {
        #[serde(default)]
        message: Option<SharedString>,
    },
    Ready {
        lines: DiffLines,
        #[serde(default)]
        truncated: bool,
        /// The lines are the whole file, every one of it and the unchanged ones too, as a page needs; one read in
        /// hunks, or cut short, is not.
        #[serde(default)]
        whole: bool,
    },
}

/// The view's words, with the slots a consumer fills.
#[derive(Clone, Copy)]
pub struct ChangeViewText {
    pub view: ViewWords,
    pub comments: LineCommentsText,
    /// The key between a markdown file's ways to show.
    pub show_key: &'static str,
}

impl Default for ChangeViewText {
    fn default() -> ChangeViewText {
        ChangeViewText {
            view: words().kit.outputs.change_view,
            comments: words().kit.outputs.line_comments,
            show_key: "m",
        }
    }
}

/// What the host gives a markdown file's images and links: the files it names beside it, by their paths as the list
/// names them.
#[derive(Clone, Default)]
pub struct ChangeViewMarkdown {
    /// Draws an image the file names. Without it, an image's words stand in.
    pub image: Option<DrawImage<FileImage>>,
    /// Opens a file the file links to that the change doesn't hold (one it does is picked here). Without it, a link
    /// is only its words.
    pub open: Option<OpenPath>,
}

/// Whether the system draws its lights over the window's top row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lights {
    Space,
    #[default]
    None,
}

/// What a story's JSON gives the view.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangeViewProps {
    /// The task's branch, and the branch it goes into.
    pub branch: SharedString,
    pub base: Option<SharedString>,
    pub files: Vec<ViewedFile>,
    /// The file you're on; with none, the first.
    pub selected: Option<SharedString>,
    /// The selected file's diff.
    pub view: Option<FileView>,
    /// A review's findings, each under its line.
    pub findings: Vec<ViewedFinding>,
    /// The finding you're on: its file is the one selected, unless it is about none.
    pub finding: Option<SharedString>,
    /// The person's comments on its lines: those waiting to go, those sent, and those addressed since.
    pub comments: Vec<ViewedComment>,
    /// The comment opened from the thread: its file is the one selected.
    pub comment: Option<SharedString>,
    /// Next number in the thread's composer, which can also have page or canvas comments.
    pub next_comment_number: Option<u32>,
    /// The comments are on their way.
    pub sending_comments: bool,
    pub lights: Lights,
}

/// How a markdown file is shown: as a page; as a page with what changed marked; or as its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PageWay {
    Rendered,
    Changes,
    Source,
}

impl PageWay {
    fn value(self) -> &'static str {
        match self {
            PageWay::Rendered => "rendered",
            PageWay::Changes => "changes",
            PageWay::Source => "source",
        }
    }
}

/// Worst first; within a weight, as the reviewer gave them.
pub fn worst_first(findings: &[ViewedFinding]) -> Vec<ViewedFinding> {
    let rank = |weight: FindingWeight| match weight {
        FindingWeight::Blocking => 0,
        FindingWeight::Major => 1,
        FindingWeight::Minor => 2,
        FindingWeight::Nit => 3,
    };
    let mut sorted = findings.to_vec();
    sorted.sort_by_key(|one| rank(one.noted.weight));
    sorted
}

/// The files the findings name first, worst finding first; then what was written, then what a tool made: the eye
/// starts on the work. Also where the generated ones start.
fn ordered(given: &[ViewedFile], findings: &[ViewedFinding]) -> (Vec<ViewedFile>, usize) {
    let mut names: Vec<&SharedString> = Vec::new();
    for path in findings.iter().filter_map(|one| one.path.as_ref()) {
        if !names.contains(&path) {
            names.push(path);
        }
    }
    let named: Vec<&ViewedFile> = names
        .iter()
        .flat_map(|path| given.iter().filter(move |file| &file.path == *path))
        .collect();
    let rest = given.iter().filter(|file| !names.contains(&&file.path));
    let written: Vec<&ViewedFile> = rest.clone().filter(|file| !file.generated).collect();
    let made = rest.filter(|file| file.generated);
    let made_from = named.len() + written.len();
    (
        named
            .into_iter()
            .chain(written)
            .chain(made)
            .cloned()
            .collect(),
        made_from,
    )
}

fn quoted(lines: &[ShownLine]) -> Vec<QuoteLine> {
    lines
        .iter()
        .map(|line| match line {
            ShownLine::Hunk { text } => QuoteLine::Hunk { text: text.clone() },
            ShownLine::Context { old, new, text } => QuoteLine::Context {
                old: *old,
                new: *new,
                text: text.clone(),
            },
            ShownLine::Added { new, text, .. } => QuoteLine::Added {
                new: *new,
                text: text.clone(),
            },
            ShownLine::Removed { old, text, .. } => QuoteLine::Removed {
                old: *old,
                text: text.clone(),
            },
        })
        .collect()
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type OnText = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type OnComment = Rc<dyn Fn(NewComment, &mut Window, &mut App)>;
type OnEdit = Rc<dyn Fn(&SharedString, &str, &mut Window, &mut App)>;
type Viewer = Rc<dyn Fn(&ViewedFile, &mut Window, &mut App) -> Option<AnyElement>>;

/// A task's change over the whole window.
#[derive(IntoElement)]
pub struct ChangeView {
    id: ElementId,
    props: ChangeViewProps,
    on_select: OnText,
    on_close: Act,
    on_retry: Option<Act>,
    on_finding: Option<OnText>,
    on_comment: Option<OnComment>,
    on_edit_comment: Option<OnEdit>,
    on_remove_comment: Option<OnText>,
    on_send_comments: Option<Act>,
    actions: Option<AnyElement>,
    markdown: Option<ChangeViewMarkdown>,
    viewer: Option<Viewer>,
    text: ChangeViewText,
}

impl ChangeView {
    pub fn new(
        id: impl Into<ElementId>,
        props: ChangeViewProps,
        on_select: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ChangeView {
        ChangeView {
            id: id.into(),
            props,
            on_select: Rc::new(on_select),
            on_close: Rc::new(on_close),
            on_retry: None,
            on_finding: None,
            on_comment: None,
            on_edit_comment: None,
            on_remove_comment: None,
            on_send_comments: None,
            actions: None,
            markdown: None,
            viewer: None,
            text: ChangeViewText::default(),
        }
    }

    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ChangeView {
        self.on_retry = Some(Rc::new(on));
        self
    }

    /// Goes to a finding: [ and ], or a note picked.
    pub fn on_finding(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ChangeView {
        self.on_finding = Some(Rc::new(on));
        self
    }

    /// Takes a comment written on lines picked. Without it, lines can't be picked.
    pub fn on_comment(
        mut self,
        on: impl Fn(NewComment, &mut Window, &mut App) + 'static,
    ) -> ChangeView {
        self.on_comment = Some(Rc::new(on));
        self
    }

    /// Changes what one waiting to go says.
    pub fn on_edit_comment(
        mut self,
        on: impl Fn(&SharedString, &str, &mut Window, &mut App) + 'static,
    ) -> ChangeView {
        self.on_edit_comment = Some(Rc::new(on));
        self
    }

    /// Takes one waiting to go off.
    pub fn on_remove_comment(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ChangeView {
        self.on_remove_comment = Some(Rc::new(on));
        self
    }

    /// Sends those waiting to go to the lead, in one message.
    pub fn on_send_comments(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ChangeView {
        self.on_send_comments = Some(Rc::new(on));
        self
    }

    /// What else opens it, beside Close: an editor, at the file.
    pub fn actions(mut self, actions: impl IntoElement) -> ChangeView {
        self.actions = Some(actions.into_any_element());
        self
    }

    /// What a markdown file's images and links need of the host.
    pub fn markdown(mut self, markdown: ChangeViewMarkdown) -> ChangeView {
        self.markdown = Some(markdown);
        self
    }

    /// Draws a file of a kind the host shows itself, as it was and as it is; `None` for one it doesn't. Without it, a
    /// binary file is only named.
    pub fn viewer(
        mut self,
        viewer: impl Fn(&ViewedFile, &mut Window, &mut App) -> Option<AnyElement> + 'static,
    ) -> ChangeView {
        self.viewer = Some(Rc::new(viewer));
        self
    }

    pub fn text(mut self, text: ChangeViewText) -> ChangeView {
        self.text = text;
        self
    }
}

/// The lines picked to comment on, from the line first picked to the one last picked, with the lines they were picked
/// in: lines read again, as the change moves, leave nothing picked.
#[derive(Clone)]
struct Picking {
    lines: DiffLines,
    anchor: usize,
    focus: usize,
}

impl Picking {
    /// The same lines in `now`, the change read again since they were picked: the stretch that says what theirs did, the
    /// nearest to where it was; none where none does.
    fn again(&self, now: &DiffLines) -> Option<Picking> {
        let (from, to) = (self.anchor.min(self.focus), self.anchor.max(self.focus));
        let was = self.lines.get(from..=to)?;
        let last = now.len().checked_sub(was.len())?;
        let start = (0..=last)
            .filter(|at| {
                was.iter()
                    .zip(&now[*at..])
                    .all(|(was, now)| was.text() == now.text() && was.kind() == now.kind())
            })
            .min_by_key(|at| at.abs_diff(from))?;
        Some(Picking {
            lines: now.clone(),
            anchor: start + (self.anchor - from),
            focus: start + (self.focus - from),
        })
    }
}

/// What is written in a comment's box: of which comment, none for a new one.
#[derive(Clone, PartialEq)]
struct Written {
    of: Option<SharedString>,
    note: SharedString,
}

/// A comment being written in a file, and what it is on.
struct Unfinished {
    picking: Option<Picking>,
    editing: Option<SharedString>,
    written: Written,
}

/// What the view keeps across frames.
#[derive(Default)]
struct Kept {
    /// How each markdown file is shown, where the person chose.
    chosen: HashMap<SharedString, PageWay>,
    /// On what isn't about a file, until a file is picked.
    apart: bool,
    /// The finding and the comment last followed.
    gone_to: Option<Option<SharedString>>,
    opened_comment: Option<Option<SharedString>>,
    /// The file the body is of, and how many there have been: a new one starts fresh.
    path: Option<SharedString>,
    generation: usize,
    /// A generated file's diff, shown.
    shown: bool,
    picking: Option<Picking>,
    editing: Option<SharedString>,
    /// What is written in the box open: it outlasts the box, which goes as the change is read again.
    written: Option<Written>,
    /// Where that box was last drawn: elsewhere since, it is the same box, which takes the focus only where it had it.
    drawn_at: Option<ElementId>,
    /// What was being written in the files left, by path, for as they are shown again.
    unfinished: HashMap<SharedString, Unfinished>,
    opener: Option<WeakFocusHandle>,
    /// The note last brought into view, and in which body.
    brought: Option<(SharedString, usize)>,
}

impl Kept {
    /// The box is done with, sent or left: what was written in it goes with it.
    fn close_box(&mut self) {
        self.picking = None;
        self.editing = None;
        self.written = None;
        self.drawn_at = None;
    }

    /// What is written of the comment `of`, or of a new one, where anything is.
    fn written_of(&self, of: Option<&SharedString>) -> Option<&SharedString> {
        (self.written.as_ref())
            .filter(|written| written.of.as_ref() == of && !written.note.trim().is_empty())
            .map(|written| &written.note)
    }

    /// The file on show is `path` now: what was being written in the last one is kept with it, and what was in this one is
    /// back.
    fn show_file(&mut self, path: Option<SharedString>) {
        let was = std::mem::replace(&mut self.path, path);
        let (picking, editing) = (self.picking.take(), self.editing.take());
        self.drawn_at = None;
        if let (Some(was), Some(written)) = (was, self.written.take())
            && !written.note.trim().is_empty()
        {
            let unfinished = Unfinished {
                picking,
                editing,
                written,
            };
            self.unfinished.insert(was, unfinished);
        }
        if let Some(back) = (self.path.as_ref()).and_then(|path| self.unfinished.remove(path)) {
            self.picking = back.picking;
            self.editing = back.editing;
            self.written = Some(back.written);
            // The person is going through the files, not writing.
            self.drawn_at = Some("away".into());
        }
    }
}

impl RenderOnce for ChangeView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // All of it is over the page, as the web's is in a portal: no state forced on a story reaches its parts.
        forced::outside(|| self.draw(window, cx))
    }
}

/// What the keys go by, as the view was last drawn.
struct Keys {
    files: Vec<ViewedFile>,
    at: Option<usize>,
    findings: Vec<ViewedFinding>,
    finding: Option<SharedString>,
    /// The ways the file on show can be shown, and which it is, where there is a switch.
    ways: Option<(Vec<PageWay>, PageWay)>,
    path: Option<SharedString>,
}

impl ChangeView {
    fn draw(self, window: &mut Window, cx: &mut App) -> WithOverlay {
        let ChangeView {
            id,
            props,
            on_select,
            on_close,
            on_retry,
            on_finding,
            on_comment,
            on_edit_comment,
            on_remove_comment,
            on_send_comments,
            actions,
            markdown,
            viewer,
            text,
        } = self;
        let t = text.view;
        let child = |what: &str| {
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.to_owned().into())
        };
        let kept = window.use_keyed_state(child("kept"), cx, |_, _| Kept::default());
        let scroll = window
            .use_keyed_state(child("scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let content = althar_kit::control::focus_handle(&child("content"), window, cx);
        // What a comment's box holds focus with: its keys are its own.
        let box_focus = althar_kit::control::focus_handle(&child("box"), window, cx);

        let waiting: Vec<ViewedComment> = props
            .comments
            .iter()
            .filter(|one| one.state == CommentState::Draft)
            .cloned()
            .collect();
        let findings = worst_first(&props.findings);
        let loose: Vec<ViewedFinding> = findings
            .iter()
            .filter(|one| one.path.is_none())
            .cloned()
            .collect();
        let (files, made_from) = ordered(&props.files, &findings);
        let detached: Vec<ViewedComment> = waiting
            .iter()
            .filter(|one| !files.iter().any(|file| file.path == one.path))
            .cloned()
            .map(|mut one| {
                one.line = None;
                one
            })
            .collect();
        let at = files
            .iter()
            .position(|file| Some(&file.path) == props.selected.as_ref())
            .or((!files.is_empty()).then_some(0));
        let current = at.map(|at| files[at].clone());
        let finding = props.finding.clone();
        let on = findings
            .iter()
            .find(|one| Some(&one.noted.id) == finding.as_ref());
        let commented_path = props
            .comments
            .iter()
            .find(|one| Some(&one.id) == props.comment.as_ref())
            .map(|one| one.path.clone());
        kept.update(cx, |kept, _| {
            match &kept.gone_to {
                None => kept.apart = on.is_some_and(|one| one.path.is_none()),
                Some(was) if was != &finding => {
                    if let Some(on) = on {
                        kept.apart = on.path.is_none();
                        // A finding's note sits under a line of the file's source: going to one opens it there.
                        if let Some(path) = &on.path {
                            kept.chosen.insert(path.clone(), PageWay::Source);
                        }
                    }
                }
                Some(_) => {}
            }
            kept.gone_to = Some(finding.clone());
            if kept
                .opened_comment
                .as_ref()
                .is_some_and(|was| was != &props.comment)
                && let Some(path) = &commented_path
            {
                kept.chosen.insert(path.clone(), PageWay::Source);
            }
            kept.opened_comment = Some(props.comment.clone());
        });
        let showing_loose = !loose.is_empty() && (kept.read(cx).apart || current.is_none());
        let body_of = current.as_ref().filter(|_| !showing_loose);

        // Notes under the file's lines.
        let noted: Vec<&ViewedFinding> = findings
            .iter()
            .filter(|one| {
                one.path.is_some() && one.path.as_ref() == current.as_ref().map(|c| &c.path)
            })
            .collect();
        let comments_of: Vec<ViewedComment> = props
            .comments
            .iter()
            .filter(|one| Some(&one.path) == current.as_ref().map(|c| &c.path))
            .cloned()
            .collect();

        // A new file starts at its top, and fresh.
        let path_now = body_of.map(|file| file.path.clone());
        if kept.read(cx).path != path_now {
            let shown = body_of.is_some_and(|file| {
                !file.generated || !noted.is_empty() || !comments_of.is_empty()
            });
            kept.update(cx, |kept, _| {
                kept.show_file(path_now.clone());
                kept.generation += 1;
                kept.shown = shown;
            });
            scroll.set_offset(point(px(0.), px(0.)));
        }

        let lines: DiffLines = match &props.view {
            Some(FileView::Ready { lines, .. }) => lines.clone(),
            _ => DiffLines::default(),
        };
        let markdown_file = current
            .as_ref()
            .is_some_and(|file| is_markdown_path(&file.path) && !file.binary && !file.generated);
        let marked = match &props.view {
            Some(FileView::Ready {
                lines,
                truncated: false,
                whole: true,
            }) if markdown_file && !lines.is_empty() => mark_changes(lines),
            _ => None,
        };
        // A drawing, a table or a notebook, as the host shows it: a file that is text, so its diff is a press away.
        let shown_file = current
            .as_ref()
            .filter(|file| is_written_format(&file.path) && !file.binary && !file.untouched)
            .and_then(|file| viewer.as_ref().and_then(|viewer| viewer(file, window, cx)));
        let looks = shown_file.is_some();
        // Its change marked, where it has one to mark: a file that is new is only a page, and one that is gone only
        // what it took out.
        let has_marks = marked.as_ref().is_some_and(|marked| marked.has_marks());
        let ways: Vec<PageWay> = if looks || !has_marks {
            vec![PageWay::Rendered, PageWay::Source]
        } else if current
            .as_ref()
            .is_some_and(|file| file.status == ChangedFileStatus::Deleted)
        {
            vec![PageWay::Changes, PageWay::Source]
        } else {
            vec![PageWay::Rendered, PageWay::Changes, PageWay::Source]
        };
        let way = current.as_ref().map(|file| {
            let wanted = kept
                .read(cx)
                .chosen
                .get(&file.path)
                .copied()
                .unwrap_or_else(|| {
                    let source = Some(&file.path) == commented_path.as_ref()
                    || noted.iter().any(|one| Some(&one.noted.id) == finding.as_ref())
                    // What changed in a table is in its lines: its diff says which, the table doesn't.
                    || (looks && format_of(&file.path) == Some(FileFormat::Table));
                    if source {
                        PageWay::Source
                    } else {
                        PageWay::Changes
                    }
                });
            if ways.contains(&wanted) {
                wanted
            } else {
                ways[0]
            }
        });
        let page = match (&marked, way) {
            (Some(_), Some(PageWay::Source)) | (None, _) => None,
            (Some(marked), Some(PageWay::Changes)) => {
                Some((marked.source.clone(), marked.marks.clone()))
            }
            (Some(marked), _) => Some((marked.source.clone(), MarkdownMarks::default())),
        };

        // ---- The layer it opens in: Escape and a press outside close it. ----
        let close: Act = {
            // Weakly: the layer it keeps keeps this, and would otherwise never be let go, so the window's keys would
            // stay the view's once it has closed.
            let (kept, on_close) = (kept.downgrade(), on_close.clone());
            Rc::new(move |window, cx| {
                let opener = kept.upgrade().and_then(|kept| kept.read(cx).opener.clone());
                on_close(window, cx);
                after_frame(window, cx, move |window, cx| {
                    if let Some(opener) = opener.and_then(|opener| opener.upgrade()) {
                        opener.focus(window, cx);
                    }
                });
            })
        };
        let on_escape: althar_kit::primitives::OnEscape = {
            let (close, kept, box_focus) = (close.clone(), kept.downgrade(), box_focus.clone());
            let content = content.clone();
            Rc::new(move |_, window, cx| {
                // Escape in a comment's box leaves the box, not the view.
                if box_focus.contains_focused(window, cx) {
                    let _ = kept.update(cx, |kept, _| kept.close_box());
                    // Its focus goes to the view, as below.
                    content.focus(window, cx);
                    window.refresh();
                } else {
                    close(window, cx);
                }
                true
            })
        };
        // Held for as long as the view is drawn: hidden with what it is in, no key or press is its.
        let held = window.use_passing_state(child("layer"), cx, |_, _| None::<Layer>);
        if held.read(cx).is_none() {
            let layer = Layer::open(current_layer(), on_escape, window, cx);
            let opener = window.focused(cx).map(|focus| focus.downgrade());
            held.update(cx, |held, _| *held = Some(layer));
            kept.update(cx, |kept, _| kept.opener = opener);
            // The view itself takes focus, where j and k work, rather than its close button.
            let content = content.clone();
            after_frame(window, cx, move |window, cx| content.focus(window, cx));
        } else if let Some(layer) = held.read(cx).clone() {
            layer.on_escape(on_escape, cx);
        }
        let layer = held.read(cx).clone();
        if let Some(layer) = &layer {
            let close = close.clone();
            layer.on_outside(Rc::new(move |event, window, cx| {
                if event.button == MouseButton::Left && !event.modifiers.control {
                    close(window, cx);
                }
            }));
        }

        // ---- Picking files and findings. ----
        let pick: OnText = {
            let (kept, on_select) = (kept.clone(), on_select.clone());
            Rc::new(move |path, window, cx| {
                kept.update(cx, |kept, _| kept.apart = false);
                on_select(path, window, cx);
                window.refresh();
            })
        };
        let keys_now = Rc::new(Keys {
            files: files.clone(),
            at,
            findings: findings.clone(),
            finding: finding.clone(),
            ways: way
                .filter(|_| marked.is_some() || looks)
                .map(|way| (ways.clone(), way)),
            path: current.as_ref().map(|file| file.path.clone()),
        });
        // Its words are selected as a page's are.
        let selection = window.use_keyed_state(child("words"), cx, |_, _| Selection::new());
        let keys = {
            let selection = selection.clone();
            let (kept, pick, on_select, on_finding) = (
                kept.clone(),
                pick.clone(),
                on_select.clone(),
                on_finding.clone(),
            );
            let box_focus = box_focus.clone();
            let show_key = text.show_key;
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = &event.keystroke;
                let held = &key.modifiers;
                if !box_focus.contains_focused(window, cx)
                    && Selection::copied(&selection, event, cx)
                {
                    cx.stop_propagation();
                    return;
                }
                if window.default_prevented()
                    || held.platform
                    || held.control
                    || held.alt
                    || box_focus.contains_focused(window, cx)
                {
                    return;
                }
                let keys = &keys_now;
                let step = |by: isize, window: &mut Window, cx: &mut App| {
                    let next = keys
                        .at
                        .and_then(|at| at.checked_add_signed(by))
                        .and_then(|at| keys.files.get(at));
                    if let Some(next) = next {
                        pick(&next.path, window, cx);
                    }
                };
                // From finding to finding, worst first: to its file, or to what isn't about one.
                let go_finding = |by: isize, window: &mut Window, cx: &mut App| {
                    let found = keys
                        .findings
                        .iter()
                        .position(|one| Some(&one.noted.id) == keys.finding.as_ref());
                    let next = match found {
                        None if by > 0 => Some(0),
                        None => keys.findings.len().checked_sub(1),
                        Some(at) => at.checked_add_signed(by),
                    };
                    let Some(next) = next.and_then(|at| keys.findings.get(at)) else {
                        return;
                    };
                    if let Some(on) = &on_finding {
                        on(&next.noted.id, window, cx);
                    }
                    kept.update(cx, |kept, _| kept.apart = next.path.is_none());
                    if let Some(path) = &next.path
                        && Some(path) != keys.path.as_ref()
                    {
                        on_select(path, window, cx);
                    }
                    window.refresh();
                };
                let typed = key.key.as_str();
                // Shift makes another key of a letter or a bracket; the arrows stay themselves.
                match typed {
                    "down" => step(1, window, cx),
                    "up" => step(-1, window, cx),
                    "j" if !held.shift => step(1, window, cx),
                    "k" if !held.shift => step(-1, window, cx),
                    "]" if !keys.findings.is_empty() => go_finding(1, window, cx),
                    "[" if !keys.findings.is_empty() => go_finding(-1, window, cx),
                    _ => match (&keys.ways, &keys.path) {
                        (Some((ways, way)), Some(path)) if typed == show_key && !held.shift => {
                            let at = ways.iter().position(|one| one == way).unwrap_or(0);
                            let next = ways[(at + 1) % ways.len()];
                            kept.update(cx, |kept, _| {
                                kept.chosen.insert(path.clone(), next);
                            });
                            window.refresh();
                        }
                        _ => return,
                    },
                }
                window.prevent_default();
                cx.stop_propagation();
            }
        };

        // ---- The head. ----
        let add: u32 = files.iter().map(|file| file.add).sum();
        let del: u32 = files.iter().map(|file| file.del).sum();
        let changed = files.iter().filter(|file| !file.untouched).count();
        let open = findings
            .iter()
            .filter(|one| one.noted.state == NotedFindingState::Open)
            .count();
        let fixed = findings
            .iter()
            .filter(|one| one.noted.state == NotedFindingState::Fixed)
            .count();
        let branch: SharedString = match &props.base {
            Some(base) => t.into(&props.branch, base).into(),
            None => props.branch.clone(),
        };
        let sends = !waiting.is_empty() && on_send_comments.is_some();
        let has_actions = actions.is_some() || sends;
        let mut head = el(&STYLES, "head")
            .tag("header")
            .id(child("head"))
            .on(div().id(child("head")).role(Role::Banner))
            .observed()
            .child(
                el(&STYLES, "title")
                    .tag("h2")
                    .id(child("title"))
                    .on(div()
                        .id(child("title"))
                        .role(Role::Heading)
                        .aria_level(2)
                        .aria_label(t.title))
                    .observed()
                    .text(t.title),
            )
            .child(el(&STYLES, "branch").tag("span").text(branch))
            .child(
                el(&STYLES, "sum")
                    .tag("span")
                    .text(t.files(changed as f64))
                    .child(delta("delta-sum", add, del, false)),
            );
        if !findings.is_empty() {
            head = head.child(el(&STYLES, "sum").tag("span").text(t.findings_sum(
                open as f64,
                fixed as f64,
                (findings.len() - open - fixed) as f64,
            )));
        }
        if has_actions {
            let send = on_send_comments.clone().filter(|_| !waiting.is_empty());
            head = head.child(
                el(&STYLES, "actions")
                    .tag("span")
                    .when_some(send, |span, send| {
                        span.element(
                            Button::new(child("send"), t.send(waiting.len() as f64))
                                .variant(ButtonVariant::Signal)
                                .size(ButtonSize::Small)
                                .busy(props.sending_comments)
                                .on_click(move |_, window, cx| send(window, cx)),
                        )
                    })
                    .when_some(actions, |span, actions| span.element(actions)),
            );
        }
        let mut closing = ActionButton::new(child("close"), t.close)
            .icon(IconName::Close)
            .kbd(t.close_key)
            .class(&STYLES, "close");
        if has_actions {
            closing = closing.class(&STYLES, "closeAfter");
        }
        let pressed = close.clone();
        let head = head.element(closing.on_click(move |_, window, cx| pressed(window, cx)));

        // ---- The body. ----
        let parts = Parts {
            id: id.clone(),
            kept: kept.clone(),
            text,
            comment: props.comment.clone(),
            finding: finding.clone(),
            on_finding: on_finding.clone(),
            on_remove: on_remove_comment.clone(),
            scroll: scroll.clone(),
        };
        let mut dialog = el(
            &STYLES,
            match props.lights {
                Lights::Space => "dialog underLights",
                Lights::None => "dialog",
            },
        )
        .global("ch-root")
        .id(child("dialog"))
        .on(div()
            .id(child("dialog"))
            .role(Role::Dialog)
            .aria_label(t.title)
            .track_focus(&content)
            // Tab goes round inside it: heard before the window's own.
            .on_tab(
                {
                    let content = content.clone();
                    move |back, window, cx| {
                        loop_tab(&content, back, window, cx);
                    }
                },
                cx,
            )
            .on_key_down(keys))
        .finish({
            let content = content.clone();
            move |host| {
                observe::say(Said {
                    modal: true,
                    focus: Some(content),
                    ..Said::default()
                });
                althar_kit::aria::AriaExt::aria(
                    host,
                    althar_kit::aria::Aria {
                        covers: true,
                        ..Default::default()
                    },
                )
                .observe()
                .into_any_element()
            }
        })
        .child(head);

        if current.is_none() && loose.is_empty() {
            dialog = match parts.earlier(&detached, true, None) {
                Some(notes) => dialog.child(notes),
                None => dialog.child(el(&STYLES, "empty").tag("p").text(t.empty)),
            };
        } else {
            let mut list = el(&STYLES, "")
                .tag("ul")
                .id(child("list"))
                .on(div().id(child("list")).role(Role::List))
                .observed();
            if !loose.is_empty() {
                let kept = kept.clone();
                let mark = finding_mark(&loose, &t);
                let name = format!("{} {}", t.loose, mark.1);
                list = list.child(item(
                    child("loose-li"),
                    None,
                    file_button(
                        child("loose"),
                        name.into(),
                        if showing_loose { "file on" } else { "file" },
                        showing_loose,
                        Rc::new(move |window, cx| {
                            kept.update(cx, |kept, _| kept.apart = true);
                            window.refresh();
                        }),
                        window,
                        cx,
                    )
                    .child(el(&STYLES, "path").tag("span").text(t.loose))
                    .child(mark.0),
                ));
            }
            // A row is drawn again only where something of it changed, not for each line the code beside it scrolls.
            let picks = Latest::of(child("picks"), pick.clone(), window, cx);
            for (index, file) in files.iter().enumerate() {
                let folded = window
                    .use_keyed_state(child(&format!("folded-{}", file.path)), cx, |_, _| {
                        Rc::new(Cell::new(0))
                    })
                    .read(cx)
                    .clone();
                let row = FileRow {
                    file: file.clone(),
                    on: !showing_loose && Some(&file.path) == current.as_ref().map(|c| &c.path),
                    first_made: index == made_from && made_from > 0,
                    here: (findings.iter())
                        .filter(|one| one.path.as_ref() == Some(&file.path))
                        .cloned()
                        .collect(),
                    said: (props.comments.iter())
                        .filter(|one| one.path == file.path && one.state != CommentState::Addressed)
                        .count(),
                    folded: folded.get(),
                };
                let (key, id, picks) = (row.clone(), id.clone(), picks.clone());
                list = list.element(css::kept(
                    child(&format!("row-{}", file.path)),
                    key,
                    move |window, cx| row.draw(&id, &t, folded.clone(), picks.clone(), window, cx),
                ));
            }
            let nav = el(&STYLES, "files")
                .tag("nav")
                .id(child("files"))
                .on(div()
                    .id(child("files"))
                    .role(Role::Navigation)
                    .aria_label(t.list))
                .observed()
                .child(list);

            let section = |label: SharedString| {
                el(&STYLES, "code")
                    .tag("section")
                    .id(child("code"))
                    .on(div()
                        .id(child("code"))
                        .role(Role::Region)
                        .aria_label(label)
                        .track_scroll(&scroll))
                    .observed()
            };
            let detached_notes = parts.earlier(&detached, true, None);
            let right = match &current {
                Some(file) if !showing_loose => {
                    let mut head = el(&STYLES, "fileHead")
                        .child(el(&STYLES, "filePath").tag("span").text(file.path.clone()));
                    if let Some(from) = &file.from {
                        head = head.child(el(&STYLES, "from").tag("span").text(t.moved_from(from)));
                    }
                    if marked.is_some() || looks {
                        let options = ways
                            .iter()
                            .map(|way| {
                                let (label, tip) = match way {
                                    PageWay::Rendered => (
                                        t.rendered,
                                        if looks { t.shown_tip } else { t.rendered_tip },
                                    ),
                                    PageWay::Changes => (t.changes, t.changes_tip),
                                    PageWay::Source => (t.source, t.source_tip),
                                };
                                SegmentedOption {
                                    tooltip: Some(OptionTip {
                                        label: tip.into(),
                                        kbd: Some(text.show_key.into()),
                                    }),
                                    ..SegmentedOption::new(way.value(), label)
                                }
                            })
                            .collect();
                        let (kept, path) = (kept.clone(), file.path.clone());
                        head = head.element(
                            Segmented::new(
                                child("ways"),
                                options,
                                Some(way.unwrap_or(PageWay::Rendered).value().into()),
                            )
                            .label(t.show)
                            .class(&STYLES, "ways")
                            .on_change(move |value, window, cx| {
                                let way = [PageWay::Rendered, PageWay::Changes, PageWay::Source]
                                    .into_iter()
                                    .find(|way| way.value() == value.as_ref());
                                if let Some(way) = way {
                                    kept.update(cx, |kept, _| {
                                        kept.chosen.insert(path.clone(), way);
                                    });
                                    window.refresh();
                                }
                            }),
                        );
                    }
                    let mut section = section(file.path.clone()).child(head);
                    if let Some(notes) = detached_notes {
                        section = section.child(notes);
                    }
                    if file.uncommitted {
                        section =
                            section.child(el(&STYLES, "note").tag("p").text(t.uncommitted_note));
                    }
                    let shown = match shown_file {
                        Some(shown) if way != Some(PageWay::Source) => Some(shown),
                        _ if file.binary || is_shown_format(&file.path) => {
                            viewer.as_ref().and_then(|viewer| viewer(file, window, cx))
                        }
                        _ => None,
                    };
                    let has: Vec<SharedString> = files
                        .iter()
                        .filter(|file| !file.untouched)
                        .map(|file| file.path.clone())
                        .collect();
                    let body = Body {
                        file,
                        view: props.view.as_ref(),
                        lines,
                        notes: noted.iter().map(|one| (*one).clone()).collect(),
                        comments: comments_of,
                        next: props
                            .next_comment_number
                            .unwrap_or(waiting.len() as u32 + 1),
                        page,
                        shown,
                        markdown,
                        pick: pick.clone(),
                        has,
                        on_retry,
                        on_comment,
                        on_edit: on_edit_comment,
                        box_focus: box_focus.clone(),
                        view_focus: Some(content.clone()),
                    };
                    body.draw(section, &parts, window, cx)
                }
                _ => {
                    let mut section = section(t.loose.into()).child(
                        el(&STYLES, "fileHead")
                            .child(el(&STYLES, "filePath").tag("span").text(t.loose)),
                    );
                    if let Some(notes) = detached_notes {
                        section = section.child(notes);
                    }
                    let mut apart = el(&STYLES, "apart");
                    for one in &loose {
                        apart = apart.element(parts.finding_note(one));
                    }
                    section.child(apart)
                }
            };
            dialog = dialog.child(el(&STYLES, "body").child(nav).child(right));
        }
        // Where a press is inside it, and listening for one outside.
        let inside = layer.clone();
        let dialog = dialog.element(
            canvas(
                {
                    let layer = inside.clone();
                    move |bounds, window, _| {
                        if let Some(layer) = &layer {
                            layer.set_bounds(window.paint_scale().map_bounds(bounds));
                        }
                    }
                },
                move |_, _, window, _| {
                    if let Some(layer) = &inside {
                        layer.listen(window);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );

        let viewport = window.viewport_size();
        let over = div()
            .id(child("over"))
            .absolute()
            .top_0()
            .left_0()
            .w(viewport.width)
            .h(viewport.height)
            // The page under it takes no pointer while it is open.
            .occlude()
            .child(el(&STYLES, "overlay").id(child("overlay")))
            .child(selectable(&selection, dialog).focus(&content));
        let over = InLayer::new(layer, over);
        WithOverlay::new(
            id.clone(),
            div().size(px(0.)),
            Some(over.into_any_element()),
            tokens::Z_DIALOG,
        )
    }
}

fn cx_t3(cx: &App) -> gpui_kit::Hsla {
    althar_kit::theme::colour(althar_kit::ActiveTheme::theme(cx).tokens.t_3)
}

/// The classes of a file's button, as the module's `static` names.
fn class_of(classes: &str) -> &'static str {
    match classes {
        "file on" => "file on",
        "file made" => "file made",
        "file on made" => "file on made",
        _ => "file",
    }
}

/// All a file's row in the list is drawn from.
#[derive(Clone, PartialEq)]
struct FileRow {
    file: ViewedFile,
    on: bool,
    /// The first of those a tool made, which go under words of their own.
    first_made: bool,
    /// The findings that name it.
    here: Vec<ViewedFinding>,
    /// How many comments wait or were sent on it.
    said: usize,
    /// How many of its folders were cut from its path as last drawn.
    folded: usize,
}

impl FileRow {
    fn draw(
        &self,
        id: &ElementId,
        t: &ViewWords,
        folded: Rc<Cell<usize>>,
        picks: Latest<OnText>,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let child = |what: &str| {
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.to_owned().into())
        };
        let (file, on, here, said) = (&self.file, self.on, &self.here, self.said);
        let status = if file.untouched {
            Some(t.untouched)
        } else {
            match file.status {
                ChangedFileStatus::Modified => None,
                ChangedFileStatus::Added => Some(t.status.added),
                ChangedFileStatus::Deleted => Some(t.status.deleted),
                ChangedFileStatus::Renamed => Some(t.status.renamed),
            }
        };
        let meta = (status.is_some() || file.uncommitted).then(|| {
            let parts: Vec<&str> = [status, file.uncommitted.then_some(t.uncommitted)]
                .into_iter()
                .flatten()
                .collect();
            t.meta(&parts)
        });
        let mark = (!here.is_empty()).then(|| finding_mark(here, t));
        let comments_said = (said > 0).then(|| t.comment_count(said as f64));

        let mut name = spoken_path(&file.path, self.folded);
        for part in [
            Some(delta_words(file.add, file.del)).filter(|words| !words.is_empty()),
            meta.clone(),
            mark.as_ref().map(|mark| mark.1.clone()),
            comments_said.clone(),
        ]
        .into_iter()
        .flatten()
        {
            name.push(' ');
            name.push_str(&part);
        }

        let mut class = String::from("file");
        if on {
            class.push_str(" on");
        }
        if file.generated {
            class.push_str(" made");
        }
        let dir = cx_t3(cx);
        let press: Act = {
            let path = file.path.clone();
            Rc::new(move |window, cx| (picks.get())(&path, window, cx))
        };
        let mut button = file_button(
            child(&format!("file-{}", file.path)),
            name.into(),
            class_of(&class),
            on,
            press,
            window,
            cx,
        )
        .child(
            el(&STYLES, "path").tag("span").element(
                Path::new(child(&format!("path-{}", file.path)), file.path.clone())
                    .dir_color(dir)
                    .telling(folded),
            ),
        )
        .child(delta("delta", file.add, file.del, true));
        if let Some(meta) = meta {
            button = button.child(el(&STYLES, "meta").tag("span").text(meta));
        }
        if let Some(mark) = mark {
            button = button.child(mark.0);
        }
        if let Some(said) = comments_said {
            button = button.child(el(&STYLES, "mark").tag("span").text(said));
        }
        let group = (self.first_made).then(|| el(&STYLES, "group").tag("p").text(t.generated_list));
        item(child(&format!("li-{}", file.path)), group, button)
    }
}

fn item(id: ElementId, group: Option<El>, button: El) -> El {
    let mut li = el(&STYLES, "")
        .tag("li")
        .id(id.clone())
        .on(div().id(id).role(Role::ListItem))
        .observed();
    if let Some(group) = group {
        li = li.child(group);
    }
    li.child(button)
}

/// A button of the list: a file, or what isn't about one.
fn file_button(
    id: ElementId,
    name: SharedString,
    class: &'static str,
    current: bool,
    press: Act,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let forced = forced::take(Kind::new("button"));
    let (host, pointer) = Pressable {
        on_click: Some(Rc::new(move |_, window, cx| press(window, cx))),
        ..Pressable::new(id.clone(), name, forced)
    }
    .build(window, cx);
    el(&STYLES, class)
        .tag("button")
        .when(current, |button| button.attr("aria-current", "true"))
        .id(id)
        .pointer(pointer)
        .on(host)
        .finish(move |host| {
            host.aria(Aria {
                current: current.then_some(AriaCurrent::True),
                ..Aria::default()
            })
            .observe()
            .into_any_element()
        })
}

/// What a delta says: `+14 −3`, only what there is.
fn delta_words(add: u32, del: u32) -> String {
    let mut words = String::new();
    if add > 0 {
        words = format!("+{add}");
    }
    if del > 0 {
        if !words.is_empty() {
            words.push(' ');
        }
        words.push_str(&format!("−{del}"));
    }
    words
}

/// `<Delta>` (`primitives/FileChanges`), with the module's `.delta` on it where the view gives one: lines added and
/// removed, each only when there are some.
fn delta(_key: &str, add: u32, del: u32, classed: bool) -> El {
    let mut delta = el(&FILE_CHANGES, "delta").tag("span");
    if classed {
        delta = delta.class(&STYLES, "delta");
    }
    if add > 0 {
        delta = delta.child(el(&FILE_CHANGES, "add").tag("span").text(format!("+{add}")));
    }
    if del > 0 {
        delta = delta.child(el(&FILE_CHANGES, "del").tag("span").text(format!("−{del}")));
    }
    delta
}

/// Under a file's name in the list: how many findings it has, warm while a heavy one is open, ticked once all are
/// settled; and what it says.
fn finding_mark(here: &[ViewedFinding], t: &ViewWords) -> (El, String) {
    let open: Vec<&ViewedFinding> = here
        .iter()
        .filter(|one| one.noted.state == NotedFindingState::Open)
        .collect();
    let words = t.finding_count(here.len() as f64);
    let class = if open.iter().any(|one| heavy_weight(one.noted.weight)) {
        "markHeavy"
    } else {
        "mark"
    };
    let mut mark = el(&STYLES, class).tag("span").text(words.clone());
    if open.is_empty() {
        mark = mark.glyph(Icon::new(IconName::Check).size(11.));
    }
    (mark, words)
}

/// What the parts of the body share.
struct Parts {
    id: ElementId,
    kept: gpui_kit::Entity<Kept>,
    text: ChangeViewText,
    comment: Option<SharedString>,
    finding: Option<SharedString>,
    on_finding: Option<OnText>,
    on_remove: Option<OnText>,
    /// The code's scroller.
    scroll: ScrollHandle,
}

impl Parts {
    fn child(&self, what: &str) -> ElementId {
        ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), what.to_owned().into())
    }

    /// The note you're on comes into view once drawn: only the code's own scroll moves, a third of the way down it
    /// (`FindingNote`'s effect), or for a comment, in its middle (`LineCommentNote`'s).
    fn brought(&self, node: AnyElement, key: SharedString, middle: bool) -> AnyElement {
        let (kept, scroll) = (self.kept.clone(), self.scroll.clone());
        div()
            .relative()
            .child(node)
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let key = (key.clone(), kept.read(cx).generation);
                        let view = scroll.bounds();
                        if kept.read(cx).brought.as_ref() == Some(&key)
                            || view.size.height <= px(0.)
                        {
                            return;
                        }
                        kept.update(cx, |kept, _| kept.brought = Some(key));
                        let room = view.size.height - bounds.size.height;
                        let above = if middle {
                            room / 2.
                        } else {
                            (room / 3.).max(px(48.))
                        };
                        let offset = scroll.offset();
                        // Chromium keeps a scroller's offset to whole pixels.
                        let y = (offset.y - (bounds.origin.y - view.origin.y - above))
                            .round()
                            .max(-scroll.max_offset().y)
                            .min(px(0.));
                        scroll.set_offset(point(offset.x, y));
                        window.refresh();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }

    fn finding_note(&self, one: &ViewedFinding) -> AnyElement {
        let current = Some(&one.noted.id) == self.finding.as_ref();
        let mut note = FindingNote::new(
            self.child(&format!("finding-{}", one.noted.id)),
            FindingNoteProps {
                finding: one.noted.clone(),
                current,
            },
        );
        if let Some(on) = self.on_finding.clone() {
            note = note.on_pick(move |id, window, cx| on(id, window, cx));
        }
        match current {
            true => self.brought(note.into_any_element(), one.noted.id.clone(), false),
            false => note.into_any_element(),
        }
    }

    fn note(&self, one: &ViewedComment) -> LineCommentNote {
        let mut note =
            LineCommentNote::new(self.child(&format!("comment-{}", one.id)), one.clone())
                .current(Some(&one.id) == self.comment.as_ref())
                .text(self.text.comments);
        if one.state == CommentState::Draft
            && let Some(remove) = self.on_remove.clone()
        {
            let id = one.id.clone();
            note = note.on_remove(move |window, cx| remove(&id, window, cx));
        }
        note
    }

    /// Comments whose lines are gone from the file's change, or whose file is: above, one after another.
    fn earlier(
        &self,
        comments: &[ViewedComment],
        show_path: bool,
        caption: Option<&'static str>,
    ) -> Option<El> {
        if comments.is_empty() {
            return None;
        }
        let mut apart = el(&STYLES, "apart");
        if let Some(caption) = caption {
            apart = apart.child(el(&STYLES, "note").tag("p").text(caption));
        }
        for one in comments {
            apart = apart.element(self.note(one).show_path(show_path));
        }
        Some(apart)
    }
}

/// The file you're on, under its head.
struct Body<'a> {
    file: &'a ViewedFile,
    view: Option<&'a FileView>,
    lines: DiffLines,
    notes: Vec<ViewedFinding>,
    comments: Vec<ViewedComment>,
    /// The number a new comment gets.
    next: u32,
    /// A markdown file as a page, with what of its change is marked; `None` where it shows as its diff.
    page: Option<(SharedString, MarkdownMarks)>,
    /// The file as the host shows it; `None` where it shows as its diff, or is only named.
    shown: Option<AnyElement>,
    markdown: Option<ChangeViewMarkdown>,
    /// Picks a file of the change, where a markdown page links to it.
    pick: OnText,
    /// The files of the change.
    has: Vec<SharedString>,
    on_retry: Option<Act>,
    on_comment: Option<OnComment>,
    on_edit: Option<OnEdit>,
    box_focus: FocusHandle,
    /// The view's own focus, given back where what held it goes.
    view_focus: Option<FocusHandle>,
}

impl Body<'_> {
    fn draw(self, mut section: El, parts: &Parts, window: &mut Window, cx: &mut App) -> El {
        let t = parts.text.view;
        let ct = parts.text.comments;
        let kept = parts.kept.clone();
        let generation = kept.read(cx).generation;
        let lines = self.lines;
        // Lines read again as the change moves leave nothing picked, but where a comment is being written: it goes with its
        // lines, and stands over the file while they aren't there.
        kept.update(cx, |kept, _| {
            let moved = (kept.picking.as_ref()).filter(|picking| picking.lines != lines);
            if let Some(again) = moved.and_then(|picking| picking.again(&lines))
                && kept.written_of(None).is_some()
            {
                kept.picking = Some(again);
            }
        });
        let (placed, lost): (Option<Picking>, Option<Picking>) = match &kept.read(cx).picking {
            Some(picking) if picking.lines == lines => (Some(picking.clone()), None),
            Some(picking) if kept.read(cx).written_of(None).is_some() => {
                (None, Some(picking.clone()))
            }
            _ => (None, None),
        };
        let picking = placed.as_ref().or(lost.as_ref());
        let range = picking.map(|picking| ShownPick {
            from: picking.anchor.min(picking.focus),
            to: picking.anchor.max(picking.focus),
        });
        let pick_range = range.filter(|_| placed.is_some());
        let picked = picking.zip(range).and_then(|(picking, range)| {
            picked_lines(
                &quoted(&picking.lines),
                QuotePick {
                    from: range.from,
                    to: range.to,
                },
            )
        });
        let editing = kept.read(cx).editing.clone();

        let mut found: Vec<(SharedString, u32, bool, Option<usize>, AnyElement)> = self
            .notes
            .iter()
            .map(|one| {
                (
                    one.noted.id.clone(),
                    one.line.unwrap_or(1),
                    false,
                    None,
                    parts.finding_note(one),
                )
            })
            .collect();
        let boxed = Cell::new(false);
        // The box as it is drawn at `at`, with what is written in it (`of` the comment open, none for a new one), on `lines`.
        // Drawn elsewhere than it was, by no press of the person's, it has the focus where it had it.
        let box_around = |one: LineCommentBox,
                          at: String,
                          of: Option<SharedString>,
                          lines: CommentedLines,
                          window: &mut Window,
                          cx: &mut App| {
            boxed.set(true);
            let at = parts.child(&at);
            let inside = self.box_focus.contains_focused(window, cx);
            let (quiet, written) = kept.update(cx, |kept, _| {
                let was = kept.drawn_at.replace(at.clone());
                (
                    was.is_some_and(|was| was != at) && !inside,
                    kept.written_of(of.as_ref()).cloned(),
                )
            });
            let keeps = kept.clone();
            let one = one.quiet(quiet).on_write(move |note, cx| {
                keeps.update(cx, |kept, _| {
                    kept.written = Some(Written {
                        of: of.clone(),
                        note: note.clone(),
                    });
                });
            });
            let one = match written {
                Some(written) => one.goes_on(written),
                None => one,
            };
            div()
                .id(at)
                .track_focus(&self.box_focus)
                .child(one.alone(self.file.path.clone(), lines))
                .into_any_element()
        };
        // A box whose lines aren't there now.
        let mut over: Vec<AnyElement> = Vec::new();
        // The box goes, and the view takes its focus back, as Radix's `FocusScope` does: Tab would else go on from the
        // window's first control, behind the view.
        let focus_back: Act = {
            let (view, inside) = (self.view_focus.clone(), self.box_focus.clone());
            Rc::new(move |window, cx| {
                if let Some(view) = &view
                    && inside.contains_focused(window, cx)
                {
                    view.focus(window, cx);
                }
            })
        };
        for one in &self.comments {
            let node = match (&editing, &self.on_edit) {
                (Some(editing), Some(on_edit)) if *editing == one.id => {
                    let (id, on_edit, submit) = (one.id.clone(), on_edit.clone(), kept.clone());
                    let cancel = kept.clone();
                    let (sent, left) = (focus_back.clone(), focus_back.clone());
                    let mut editor = LineCommentBox::new(
                        parts.child(&format!("edit-{}", one.id)),
                        ct.lines(
                            side_of(one.lines.side),
                            one.lines.start as f64,
                            one.lines.end as f64,
                        ),
                        one.n.unwrap_or(self.next),
                        move |note, window, cx| {
                            on_edit(&id, note, window, cx);
                            submit.update(cx, |kept, _| kept.close_box());
                            sent(window, cx);
                            window.refresh();
                        },
                        move |window, cx| {
                            cancel.update(cx, |kept, _| kept.close_box());
                            left(window, cx);
                            window.refresh();
                        },
                    )
                    .default_value(one.note.clone())
                    .existing(true)
                    .text(ct);
                    if let Some(remove) = parts.on_remove.clone() {
                        let (id, kept) = (one.id.clone(), kept.clone());
                        let gone = focus_back.clone();
                        editor = editor.on_remove(move |window, cx| {
                            remove(&id, window, cx);
                            kept.update(cx, |kept, _| kept.close_box());
                            gone(window, cx);
                            window.refresh();
                        });
                    }
                    let at = match one.line {
                        Some(line) => format!("box-{line}"),
                        None => "box-over".to_owned(),
                    };
                    let (id, lines) = (one.id.clone(), one.lines.clone());
                    box_around(editor, at, Some(id), lines, window, cx)
                }
                _ if one.line.is_none() => continue,
                _ => {
                    let mut note = parts.note(one);
                    if one.state == CommentState::Draft && self.on_edit.is_some() {
                        let (id, kept) = (one.id.clone(), kept.clone());
                        note = note.on_edit(move |window, cx| {
                            kept.update(cx, |kept, _| {
                                kept.close_box();
                                kept.editing = Some(id.clone());
                            });
                            window.refresh();
                        });
                    }
                    match Some(&one.id) == parts.comment.as_ref() {
                        true => parts.brought(note.into_any_element(), one.id.clone(), true),
                        false => note.into_any_element(),
                    }
                }
            };
            let Some(line) = one.line else {
                over.push(node);
                continue;
            };
            found.push((
                format!("comment-{}", one.id).into(),
                line,
                one.lines.side == CommentSide::Old,
                None,
                node,
            ));
        }
        if let (Some(range), Some(picked), Some(on_comment)) =
            (range, picked, self.on_comment.clone())
        {
            let (path, submit, cancel) = (self.file.path.clone(), kept.clone(), kept.clone());
            let (sent, left) = (focus_back.clone(), focus_back.clone());
            let lines_words =
                ct.lines(side_of(picked.side), picked.start as f64, picked.end as f64);
            // Keyed by the line it stands under, as the web's box is drawn anew where the range takes it to another, and
            // takes the focus again.
            let under = range.from.max(range.to);
            let of = picked.clone();
            let new = LineCommentBox::new(
                parts.child(&format!("new-{under}")),
                lines_words,
                self.next,
                move |note, window, cx| {
                    on_comment(
                        NewComment {
                            path: path.clone(),
                            lines: picked.clone(),
                            note: note.to_owned().into(),
                        },
                        window,
                        cx,
                    );
                    submit.update(cx, |kept, _| kept.close_box());
                    sent(window, cx);
                    window.refresh();
                },
                move |window, cx| {
                    cancel.update(cx, |kept, _| kept.close_box());
                    left(window, cx);
                    window.refresh();
                },
            )
            .text(ct);
            match pick_range {
                Some(_) => {
                    let new = box_around(new, format!("box-new-{under}"), None, of, window, cx);
                    found.push(("comment-new".into(), 0, false, Some(under), new));
                }
                None => over.push(box_around(new, "box-over".to_owned(), None, of, window, cx)),
            }
        }

        // A box that went with its lines, or with the file it was in, gives the view its focus back.
        if !boxed.get() {
            focus_back(window, cx);
        }

        // Comments whose lines are gone from the file's change: above it, saying so.
        let gone: Vec<ViewedComment> = self
            .comments
            .iter()
            .filter(|one| one.line.is_none() && editing.as_ref() != Some(&one.id))
            .cloned()
            .collect();
        let gone = parts.earlier(&gone, false, Some(t.comments_gone));
        if !over.is_empty() {
            section = section.child(over.into_iter().fold(el(&STYLES, "apart"), |apart, one| {
                apart.child(el(&STYLES, "").element(one))
            }));
        }
        let with_gone = |section: El, gone: Option<El>| match gone {
            Some(gone) => section.child(gone),
            None => section,
        };
        // Where there are no lines to put them under, the notes go first.
        let alone =
            |section: El, found: Vec<(SharedString, u32, bool, Option<usize>, AnyElement)>| {
                if found.is_empty() {
                    return section;
                }
                let mut apart = el(&STYLES, "apart");
                for (_, _, _, _, node) in found {
                    apart = apart.child(el(&STYLES, "").element(node));
                }
                section.child(apart)
            };
        let quiet = |words: String| el(&STYLES, "quiet").tag("p").text(words);

        if let Some(viewed) = self.shown {
            section = alone(with_gone(section, gone), found);
            return section.child(el(&STYLES, "viewer").element(viewed));
        }
        if self.file.binary {
            return alone(with_gone(section, gone), found).child(quiet(t.binary.into()));
        }
        if !kept.read(cx).shown {
            let show = kept.clone();
            return section.child(
                el(&STYLES, "made")
                    .child(quiet(
                        t.generated(self.file.add as f64, self.file.del as f64),
                    ))
                    .element(
                        Button::new(parts.child("show"), t.show_generated)
                            .size(ButtonSize::Small)
                            .on_click(move |_, window, cx| {
                                show.update(cx, |kept, _| kept.shown = true);
                                // The button goes, and the view takes its focus back, as Radix's `FocusScope` does.
                                if let Some(view) = &self.view_focus {
                                    view.focus(window, cx);
                                }
                                window.refresh();
                            }),
                    ),
            );
        }
        match self.view {
            None | Some(FileView::Loading) => with_gone(section, gone).child(
                el(&STYLES, "quiet")
                    .tag("p")
                    .element(Spinner::new(parts.child("spinner")).size(SpinnerSize::Small))
                    .text(t.loading),
            ),
            Some(FileView::Failed { message }) => {
                let mut problem = Problem::new(
                    parts.child("problem"),
                    message.clone().unwrap_or_else(|| t.failed.into()),
                )
                .banner(true);
                if let Some(retry) = self.on_retry.clone() {
                    problem = problem.action(
                        Button::new(parts.child("retry"), t.try_again)
                            .size(ButtonSize::Small)
                            .on_click(move |_, window, cx| retry(window, cx)),
                    );
                }
                alone(with_gone(section, gone), found).child(el(&STYLES, "failed").element(problem))
            }
            Some(FileView::Ready { .. }) if lines.is_empty() => {
                let words = match &self.file.from {
                    Some(from) => t.moved(from),
                    None => t.empty.into(),
                };
                alone(with_gone(section, gone), found).child(quiet(words))
            }
            Some(FileView::Ready { truncated, .. }) => {
                if let Some((source, marks)) = self.page {
                    let section = alone(with_gone(section, gone), found);
                    let markdown = self.markdown.unwrap_or_default();
                    let (pick, has) = (self.pick.clone(), self.has);
                    let open: Option<OpenPath> = markdown.open.map(|open| {
                        Rc::new(move |path: &str, window: &mut Window, cx: &mut App| {
                            match has.iter().find(|one| one.as_ref() == path) {
                                Some(path) => pick(path, window, cx),
                                None => open(path, window, cx),
                            }
                        }) as OpenPath
                    });
                    return section.element(
                        Markdown::new(parts.child(&format!("page-{generation}")), source)
                            .marks(marks)
                            .size(MarkdownSize::Panel)
                            .class(&STYLES, "page")
                            .file(MarkdownFile {
                                folder: folder_of(&self.file.path)
                                    .trim_end_matches('/')
                                    .to_owned()
                                    .into(),
                                image: markdown.image,
                                carried: None,
                                open,
                            }),
                    );
                }
                let width = widest(parts.child("widest"), &lines, &found, window, cx);
                let notes = found
                    .into_iter()
                    .map(|(key, line, old, at, node)| DiffNote {
                        key,
                        line,
                        old,
                        at,
                        node,
                    })
                    .collect();
                let mut diff = Diff::new(parts.child(&format!("diff-{generation}")), lines.clone())
                    .label(self.file.path.clone())
                    .path(self.file.path.clone())
                    .old_numbers(true)
                    .fold(3)
                    .scroller(parts.scroll.clone())
                    .cut()
                    .notes(notes);
                if let Some(view) = self.view_focus.clone() {
                    diff = diff.focus_back(view);
                }
                if self.on_comment.is_some() {
                    let kept = kept.clone();
                    let lines = lines.clone();
                    diff = diff
                        .picked(pick_range)
                        .on_pick(move |at, extend, window, cx| {
                            kept.update(cx, |kept, _| {
                                // What is written of a new one goes on, on the lines picked now.
                                if kept.editing.take().is_some() {
                                    kept.written = None;
                                }
                                kept.drawn_at = None;
                                let now =
                                    kept.picking.take().filter(|picking| picking.lines == lines);
                                kept.picking = match now {
                                    Some(now) if extend => Some(Picking { focus: at, ..now }),
                                    Some(now) if now.anchor == at && now.focus == at => None,
                                    _ => Some(Picking {
                                        lines: lines.clone(),
                                        anchor: at,
                                        focus: at,
                                    }),
                                };
                                if kept.picking.is_none() {
                                    kept.close_box();
                                }
                            });
                            window.refresh();
                        });
                }
                // `.code .diff { min-width: min-content }`: its lines are never wrapped, so as wide as the widest of them.
                let section = with_gone(section, gone).child(
                    el(&STYLES, "diff")
                        .style("min-width", format!("{width}px"))
                        .holding()
                        .styling(diff),
                );
                match truncated {
                    true => section.child(quiet(t.truncated.into())),
                    false => section,
                }
            }
        }
    }
}

/// A diff's min-content width: its widest line shown, with its two numbers and its sign before it.
fn widest(
    id: ElementId,
    lines: &DiffLines,
    notes: &[(SharedString, u32, bool, Option<usize>, AnyElement)],
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let kept: BTreeSet<usize> = notes
        .iter()
        .map(|(_, line, old, at, _)| at.unwrap_or_else(|| note_at(lines, *line, *old)))
        .collect();
    // Read again only where the lines, or those a note keeps out of the folds, change.
    let known = window.use_keyed_state(id, cx, |_, _| None::<(DiffLines, BTreeSet<usize>, f32)>);
    if let Some((of, held, width)) = known.read(cx)
        && of == lines
        && *held == kept
    {
        return *width;
    }
    let font = gpui_kit::font(Family::Mono.name());
    let system = window.text_system();
    let width = folded(lines, 3, &BTreeSet::new(), &kept)
        .into_iter()
        .filter_map(|row| match row {
            Row::Line { at } if !matches!(lines[at], ShownLine::Hunk { .. }) => {
                Some(lines[at].text())
            }
            _ => None,
        })
        .map(|text| {
            let text = SharedString::from(text.replace('\t', "        "));
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: gpui_kit::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            // The root's tracking, which the diff's lines inherit, and Chromium's advances for the face at this size,
            // a hair under the font's own.
            let tracked =
                text.chars().count() as f32 * (tokens::root::LETTER_SPACING * 11.5 - 0.0075);
            f32::from(system.layout_line(&text, px(11.5), &[run], None).width) + tracked
        })
        .fold(0., f32::max)
        + 42.
        + 42.
        + 18.;
    known.update(cx, |known, _| *known = Some((lines.clone(), kept, width)));
    width
}

fn side_of(side: CommentSide) -> &'static str {
    match side {
        CommentSide::New => "new",
        CommentSide::Old => "old",
    }
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/outputs/ChangeView`, and what the stories' plays hold it to: the files down the side, the one
    //! you're on beside them, and j and k to go through them.

    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::Duration,
    };

    use althar_kit::{
        observe,
        theme::{ActiveTheme as _, colour},
    };
    use gpui_kit::{Modifiers, MouseButton, VisualTestContext, accesskit, div, point};
    use serde_json::json;

    use super::*;
    use crate::harness::{after, app, click, keys, nodes, open, typed};

    #[derive(Clone, Default)]
    struct Heard(Rc<RefCell<Vec<String>>>);

    impl Heard {
        fn hear(&self, what: impl Into<String>) {
            self.0.borrow_mut().push(what.into());
        }
        fn all(&self) -> Vec<String> {
            self.0.borrow().clone()
        }
        fn last(&self) -> String {
            self.all().last().cloned().unwrap_or_default()
        }
    }

    fn files() -> serde_json::Value {
        json!([
            { "path": "src/charges/limit.ts", "status": "modified", "add": 14, "del": 3 },
            { "path": "src/refunds/router.ts", "status": "modified", "add": 12, "del": 1 },
        ])
    }

    fn markdown_files() -> serde_json::Value {
        json!([
            { "path": "README.md", "status": "modified", "add": 36, "del": 7 },
            { "path": "docs/two.md", "status": "modified", "add": 1, "del": 0 },
            { "path": "src/refunds/router.ts", "status": "modified", "add": 12, "del": 1 },
        ])
    }

    /// A README with a heading, a line the change rewrote, and the rest of it.
    fn readme() -> serde_json::Value {
        json!([
            { "kind": "context", "old": 1, "new": 1, "text": "# Limits and reasons" },
            { "kind": "context", "old": 2, "new": 2, "text": "" },
            { "kind": "removed", "old": 3, "text": "Twenty times a day." },
            { "kind": "added", "new": 3, "text": "As often as the plan allows." },
        ])
    }

    fn props(more: serde_json::Value) -> serde_json::Value {
        let mut all = json!({
            "branch": "althar/mer-231-rate-limit-refunds",
            "files": files(),
            "selected": "src/refunds/router.ts",
            "view": { "state": "ready", "lines": [] },
        });
        for (key, value) in more.as_object().expect("an object") {
            all[key] = value.clone();
        }
        all
    }

    fn page(more: serde_json::Value) -> serde_json::Value {
        let mut all = json!({
            "files": markdown_files(),
            "selected": "README.md",
            "view": { "state": "ready", "lines": readme(), "whole": true },
        });
        for (key, value) in more.as_object().expect("an object") {
            all[key] = value.clone();
        }
        props(all)
    }

    /// A view shown with `data`, its props read again each frame, so a test can change them.
    struct Shown {
        cx: &'static mut VisualTestContext,
        data: Rc<RefCell<serde_json::Value>>,
        heard: Heard,
    }

    fn show_with(
        data: serde_json::Value,
        more: impl Fn(ChangeView, &Heard) -> ChangeView + 'static,
    ) -> Shown {
        let app = Box::leak(Box::new(app()));
        let (data, heard) = (Rc::new(RefCell::new(data)), Heard::default());
        let (read, told) = (data.clone(), heard.clone());
        let cx = open(app, move |_, _| {
            let props: ChangeViewProps =
                serde_json::from_value(read.borrow().clone()).expect("props");
            let (select, close) = (told.clone(), told.clone());
            let view = ChangeView::new(
                "view",
                props,
                move |path, _, _| select.hear(format!("select {path}")),
                move |_, _| close.hear("close"),
            );
            div().child(more(view, &told)).into_any_element()
        });
        after(Duration::from_secs(1), cx);
        after(Duration::from_secs(1), cx);
        Shown { cx, data, heard }
    }

    fn show(data: serde_json::Value) -> Shown {
        show_with(data, |view, _| view)
    }

    impl Shown {
        fn set(&mut self, key: &str, value: serde_json::Value) {
            self.data.borrow_mut()[key] = value;
            after(Duration::from_secs(1), self.cx);
            after(Duration::from_secs(1), self.cx);
        }

        fn labels(&mut self, role: accesskit::Role) -> Vec<String> {
            nodes(self.cx)
                .into_iter()
                .filter(|node| node.node.role() == role)
                .map(|node| node.node.label().unwrap_or_default().to_owned())
                .collect()
        }

        fn has(&mut self, role: accesskit::Role, name: &str) -> bool {
            self.labels(role)
                .iter()
                .any(|label| label.starts_with(name))
        }

        fn press(&mut self, role: accesskit::Role, name: &str) {
            let at = nodes(self.cx)
                .into_iter()
                .find(|node| {
                    node.node.role() == role
                        && node.node.label().is_some_and(|label| label.contains(name))
                })
                .unwrap_or_else(|| panic!("a {role:?} named {name}"))
                .bounds
                .center();
            click(at, self.cx);
            after(Duration::from_secs(1), self.cx);
        }

        fn text(&mut self) -> String {
            self.cx.update(|window, _| window.keep_painted_text(true));
            after(Duration::ZERO, self.cx);
            self.cx.update(|window, _| {
                observe::painted_text(window)
                    .into_iter()
                    .map(|line| line.text.to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }

        /// Whether the view, or something in it, has the focus.
        fn has_the_focus(&mut self) -> bool {
            self.cx.update(|window, cx| window.focused(cx).is_some())
        }

        fn keys(&mut self, pressed: &str) {
            keys(pressed, self.cx);
            after(Duration::from_secs(1), self.cx);
        }

        fn type_in(&mut self, words: &str) {
            typed(words, self.cx);
            after(Duration::from_secs(1), self.cx);
        }

        /// The way checked in the switch.
        fn checked(&mut self) -> String {
            nodes(self.cx)
                .into_iter()
                .find(|node| {
                    node.node.role() == accesskit::Role::RadioButton
                        && node.node.toggled() == Some(accesskit::Toggled::True)
                })
                .and_then(|node| node.node.label().map(str::to_owned))
                .unwrap_or_default()
        }

        fn ways(&mut self) -> Vec<String> {
            self.labels(accesskit::Role::RadioButton)
        }
    }

    use accesskit::Role as R;

    #[test]
    fn names_the_branch_alone_and_counts_a_single_file() {
        let mut shown = show(props(json!({
            "files": [{ "path": "src/charges/limit.ts", "status": "modified", "add": 14, "del": 3 }],
            "selected": null,
        })));
        assert!(shown.has(R::Dialog, "Changes"));
        let text = shown.text();
        assert!(text.contains("althar/mer-231-rate-limit-refunds"), "{text}");
        assert!(!text.contains("into"), "{text}");
        assert!(text.contains("1 file"), "{text}");
        shown.set("base", json!("main"));
        assert!(
            shown
                .text()
                .contains("althar/mer-231-rate-limit-refunds into main")
        );
    }

    #[test]
    fn says_nothing_has_changed_in_an_empty_diff_or_why_one_could_not_be_read() {
        let mut shown = show(props(json!({})));
        let text = shown.text();
        assert!(text.contains("Nothing has changed yet."), "{text:?}");
        shown.set(
            "view",
            json!({ "state": "failed", "message": "The worktree is gone." }),
        );
        assert!(shown.text().contains("The worktree is gone."));
        assert!(!shown.has(R::Button, "Try again"));
    }

    #[test]
    fn tries_again_where_it_can() {
        let mut shown = show_with(
            props(json!({ "view": { "state": "failed" } })),
            |view, heard| {
                let heard = heard.clone();
                view.on_retry(move |_, _| heard.hear("retry"))
            },
        );
        shown.press(R::Button, "Try again");
        assert_eq!(shown.heard.last(), "retry");
    }

    #[test]
    fn stops_at_the_last_file_and_takes_no_keys_held_or_meant_for_something_else() {
        let mut shown = show(props(json!({})));
        shown.keys("j cmd-k x shift-j");
        assert_eq!(shown.heard.all(), Vec::<String>::new());
        shown.keys("up");
        assert_eq!(shown.heard.last(), "select src/charges/limit.ts");
        shown.keys("k");
        assert_eq!(shown.heard.last(), "select src/charges/limit.ts");
    }

    #[test]
    fn has_nothing_to_go_through_when_nothing_changed() {
        let mut shown = show(props(json!({ "files": [], "selected": null })));
        shown.keys("j");
        assert_eq!(shown.heard.all(), Vec::<String>::new());
        assert!(shown.text().contains("Nothing has changed yet."));
    }

    #[test]
    fn picks_a_file_pressed_and_closes_on_escape_and_close() {
        let mut shown = show(props(json!({})));
        shown.press(R::Button, "limit.ts");
        assert_eq!(shown.heard.last(), "select src/charges/limit.ts");
        shown.keys("escape");
        assert_eq!(shown.heard.last(), "close");
        shown.press(R::Button, "Close");
        assert_eq!(
            shown
                .heard
                .all()
                .iter()
                .filter(|one| *one == "close")
                .count(),
            2
        );
    }

    #[test]
    fn opens_a_markdown_file_as_a_page_with_what_changed_marked() {
        let mut shown = show(page(json!({})));
        assert_eq!(shown.ways(), ["Rendered", "Changes", "Source"]);
        assert_eq!(shown.checked(), "Changes");
        assert!(shown.has(R::Heading, "Limits and reasons"));
        assert!(shown.has(R::Group, "Added") && shown.has(R::Group, "Removed"));
        shown.press(R::RadioButton, "Rendered");
        assert!(shown.has(R::Heading, "Limits and reasons"));
        assert!(!shown.has(R::Group, "Added") && !shown.has(R::Group, "Removed"));
        shown.press(R::RadioButton, "Source");
        assert!(!shown.has(R::Heading, "Limits and reasons"));
        assert!(shown.has(R::Group, "README.md"));
    }

    #[test]
    fn goes_through_the_three_ways_on_m() {
        let mut shown = show(page(json!({})));
        shown.keys("m");
        assert_eq!(shown.checked(), "Source");
        shown.keys("cmd-m");
        assert_eq!(shown.checked(), "Source");
        shown.keys("m");
        assert_eq!(shown.checked(), "Rendered");
        shown.keys("m");
        assert_eq!(shown.checked(), "Changes");
    }

    #[test]
    fn has_no_changes_for_a_markdown_file_that_is_new() {
        let mut shown = show(page(
            json!({ "view": { "state": "ready", "whole": true, "lines": [
            { "kind": "added", "new": 1, "text": "# Retries" },
        ] } }),
        ));
        assert_eq!(shown.ways(), ["Rendered", "Source"]);
        assert_eq!(shown.checked(), "Rendered");
    }

    #[test]
    fn stays_a_diff_unless_it_is_a_whole_markdown_file() {
        for view in [
            json!({ "state": "ready", "lines": readme() }),
            json!({ "state": "ready", "lines": readme(), "truncated": true, "whole": true }),
        ] {
            let mut shown = show(page(json!({ "view": view })));
            assert!(shown.ways().is_empty());
            assert!(shown.has(R::Group, "README.md"));
            shown.keys("m");
            assert!(shown.ways().is_empty());
        }
        let mut shown = show(props(
            json!({ "view": { "state": "ready", "lines": readme(), "whole": true } }),
        ));
        assert!(shown.ways().is_empty());
    }

    fn finding(id: &str, path: Option<&str>, line: u32) -> serde_json::Value {
        json!({
            "id": id, "path": path, "line": line, "weight": "major", "state": "open",
            "title": format!("Finding {id}"), "claim": "It says limits.", "reason": null, "commit": null,
        })
    }

    #[test]
    fn goes_to_the_source_for_a_finding_after_the_page_was_chosen() {
        let findings = json!([
            finding("f1", Some("README.md"), 3),
            finding("f2", Some("README.md"), 4)
        ]);
        let mut shown = show(page(json!({ "findings": findings, "finding": null })));
        shown.press(R::RadioButton, "Source");
        shown.press(R::RadioButton, "Rendered");
        assert_eq!(shown.checked(), "Rendered");
        shown.set("finding", json!("f2"));
        assert_eq!(shown.checked(), "Source");
    }

    #[test]
    fn opens_at_the_source_where_a_findings_note_is_in_the_file() {
        let findings = json!([finding("f1", Some("README.md"), 3)]);
        let mut shown = show(page(json!({ "findings": findings, "finding": "f1" })));
        assert_eq!(shown.checked(), "Source");
    }

    #[test]
    fn goes_from_finding_to_finding_worst_first() {
        let findings = json!([
            finding("f1", Some("src/charges/limit.ts"), 1),
            finding("f2", Some("src/refunds/router.ts"), 1),
            finding("f3", None, 0),
        ]);
        let mut shown = show_with(
            props(json!({ "findings": findings, "finding": "f2", "files": files() })),
            |view, heard| {
                let heard = heard.clone();
                view.on_finding(move |id, _, _| heard.hear(format!("finding {id}")))
            },
        );
        shown.keys("]");
        assert_eq!(shown.heard.last(), "finding f3");
        assert!(shown.has(R::Region, "Not in the code"));
        // A file picked leaves it.
        shown.press(R::Button, "limit.ts");
        assert!(!shown.has(R::Region, "Not in the code"));
        shown.keys("[");
        assert_eq!(shown.heard.last(), "select src/charges/limit.ts");
        assert!(shown.heard.all().contains(&"finding f1".to_owned()));
    }

    #[test]
    fn shows_findings_about_no_file_where_there_are_no_files() {
        let mut shown = show(props(json!({
            "files": [], "selected": null, "findings": [finding("f3", None, 0)],
        })));
        assert!(shown.has(R::Region, "Not in the code"));
        assert!(!shown.text().contains("Nothing has changed yet."));
    }

    #[test]
    fn goes_to_a_file_the_markdown_links_to() {
        let mut shown = show_with(
            page(
                json!({ "view": { "state": "ready", "whole": true, "lines": [
                { "kind": "context", "old": 1, "new": 1, "text": "[two](docs/two.md) and [code](src/other.ts)" },
            ] } }),
            ),
            |view, heard| {
                let heard = heard.clone();
                view.markdown(ChangeViewMarkdown {
                    image: None,
                    open: Some(Rc::new(move |path: &str, _: &mut Window, _: &mut App| {
                        heard.hear(format!("open {path}"));
                    })),
                })
            },
        );
        shown.press(R::Button, "two");
        assert_eq!(shown.heard.last(), "select docs/two.md");
        shown.press(R::Button, "code");
        assert_eq!(shown.heard.last(), "open src/other.ts");
    }

    #[test]
    fn draws_a_picture_the_host_gives_from_the_files_folder() {
        let shown = show_with(
            page(json!({
                "files": [{ "path": "docs/guide.md", "status": "added", "add": 1, "del": 0 }],
                "selected": "docs/guide.md",
                "view": { "state": "ready", "whole": true, "lines": [
                    { "kind": "added", "new": 1, "text": "![flow](img/flow.png)" },
                ] },
            })),
            |view, heard| {
                let heard = heard.clone();
                view.markdown(ChangeViewMarkdown {
                    image: Some(Rc::new(
                        move |image: &FileImage, _: &mut Window, _: &mut App| {
                            heard.hear(format!("{} {}", image.path, image.alt));
                            div().into_any_element()
                        },
                    )),
                    open: None,
                })
            },
        );
        assert_eq!(shown.heard.last(), "docs/img/flow.png flow");
    }

    #[test]
    fn keeps_a_generated_files_diff_folded_until_asked() {
        let mut shown = show(props(json!({
            "files": [{ "path": "bun.lock", "status": "modified", "add": 812, "del": 640, "generated": true }],
            "selected": "bun.lock",
            "view": { "state": "ready", "lines": readme() },
        })));
        assert!(shown.text().contains("812 lines added, 640 removed"));
        assert!(!shown.has(R::Group, "bun.lock"));
        shown.press(R::Button, "Show the diff");
        assert!(shown.has(R::Group, "bun.lock"));
    }

    #[test]
    fn leaves_a_menu_beside_close_its_own_arrows() {
        let mut shown = show_with(props(json!({})), |view, _| {
            view.actions(
                althar_kit::primitives::Menu::new(
                    "editors",
                    althar_kit::primitives::Button::new("open", "Open in another editor"),
                    "Open in another editor",
                )
                .child(althar_kit::primitives::MenuItem::new("Open in Zed")),
            )
        });
        shown.press(R::Button, "Open in another editor");
        shown.keys("down up");
        assert_eq!(shown.heard.all(), Vec::<String>::new());
        shown.keys("escape");
        assert_eq!(shown.heard.all(), Vec::<String>::new());
    }

    #[test]
    fn takes_a_comment_on_a_line_picked_and_leaves_its_box_on_escape() {
        let mut shown = show_with(
            props(json!({ "view": { "state": "ready", "lines": readme() } })),
            |view, heard| {
                let heard = heard.clone();
                view.on_comment(move |one, _, _| {
                    heard.hear(format!("comment {} {}", one.path, one.note))
                })
            },
        );
        shown.press(R::Button, "line 3");
        assert!(shown.has(R::Form, "Comment on"));
        shown.press(R::MultilineTextInput, "Comment on");
        shown.keys("j");
        // The box has the focus, and the change it is in no ring: four bars, each quad as wide as what it is round.
        let ringed = shown.cx.update(|window, cx| {
            let ring = colour(cx.theme().tokens.signal);
            let quads = window.painted_quads();
            (quads.iter())
                .filter(|quad| quad.border_color == ring && quad.bounds.size.width.as_f32() > 1200.)
                .count()
        });
        assert_eq!(ringed, 0);
        shown.keys("escape");
        assert!(!shown.has(R::Form, "Comment on"));
        assert_eq!(shown.heard.all(), Vec::<String>::new());
        // The view has the focus its box had: Tab goes on in it, not from the window's first control.
        assert!(shown.has_the_focus());
    }

    /// The change with a comment being written on the first line `limits` of its README, as the person has typed `said`.
    fn writing(said: &str) -> Shown {
        let mut shown = show_with(
            props(json!({ "view": { "state": "ready", "lines": code(0) } })),
            |view, heard| {
                let heard = heard.clone();
                view.on_comment(move |one, _, _| {
                    let lines = &one.lines;
                    heard.hear(format!("{}–{} {}", lines.start, lines.end, one.note))
                })
            },
        );
        shown.press(R::Button, "line 3");
        shown.type_in(said);
        shown
    }

    /// Five lines of code, `above` of another before them.
    fn code(above: u32) -> serde_json::Value {
        let line = |new: u32, text: String| json!({ "kind": "added", "new": new, "text": text });
        let more = (1..=above).map(|n| line(n, format!("import {n}")));
        more.chain((1..=5).map(|n| line(above + n, format!("const n{n} = {n}"))))
            .collect()
    }

    #[test]
    fn a_comment_being_written_goes_with_its_lines_as_the_change_is_read_again() {
        let mut shown = writing("why");
        shown.set("view", json!({ "state": "loading" }));
        assert!(shown.text().contains("why"), "while it is read");
        shown.type_in(" me");
        shown.set("view", json!({ "state": "ready", "lines": code(4) }));
        assert!(shown.text().contains("why me"), "{}", shown.text());
        // The focus is where it was, after what was written.
        shown.type_in(" now");
        shown.keys("enter");
        assert_eq!(shown.heard.all(), ["7–7 why me now"]);
        assert!(!shown.has(R::Form, "Comment on"));
    }

    #[test]
    fn a_comment_whose_lines_are_gone_as_it_is_written_is_still_sent_on_what_they_were() {
        let mut shown = writing("why");
        shown.set("view", json!({ "state": "ready", "lines": readme() }));
        assert!(shown.text().contains("why"));
        shown.press(R::Button, "Comment");
        assert_eq!(shown.heard.all(), ["3–3 why"]);
    }

    #[test]
    fn a_box_with_nothing_written_goes_as_its_lines_are_read_again() {
        let mut shown = writing("");
        assert!(shown.has(R::Form, "Comment on"));
        shown.set("view", json!({ "state": "ready", "lines": code(4) }));
        assert!(!shown.has(R::Form, "Comment on"));
    }

    #[test]
    fn a_comment_being_written_is_there_as_its_file_is_shown_again() {
        let mut shown = writing("why");
        let first = shown.data.borrow()["selected"].clone();
        shown.set("selected", json!("src/charges/limit.ts"));
        assert!(!shown.text().contains("why"));
        shown.set("selected", first);
        assert!(shown.text().contains("why"));
        // Going through the files, its keys are still the view's.
        shown.keys("k");
        assert_eq!(shown.heard.last(), "select src/charges/limit.ts");
    }

    /// Its lines are dragged over and copied, their numbers and signs left out, and its keys still work.
    #[test]
    fn copies_the_lines_dragged_over() {
        let mut shown = show(props(json!({ "view": { "state": "ready", "lines": [
            { "kind": "context", "old": 1, "new": 1, "text": "const limit = 5" },
            { "kind": "removed", "old": 2, "text": "refund(charge)", "changed": [] },
            { "kind": "added", "new": 2, "text": "await refund(charge, limit)", "changed": [] },
        ] } })));
        shown.text();
        let line = |shown: &mut Shown, words: &str| {
            shown.cx.update(|window, _| {
                (observe::painted_text(window).into_iter())
                    .find(|line| line.text.contains(words))
                    .unwrap_or_else(|| panic!("{words} is drawn"))
                    .bounds
            })
        };
        let (first, last) = (line(&mut shown, "const"), line(&mut shown, "await"));
        let from = point(first.left() + px(1.), first.center().y);
        let to = point(last.right() + px(200.), last.center().y);
        shown
            .cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        shown
            .cx
            .simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        shown
            .cx
            .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        after(Duration::ZERO, shown.cx);
        shown.keys("secondary-c");
        let copied = shown
            .cx
            .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(
            copied.as_deref(),
            Some("const limit = 5\nrefund(charge)\nawait refund(charge, limit)")
        );
        shown.keys("up");
        assert_eq!(shown.heard.last(), "select src/charges/limit.ts");
    }

    /// Closed, it lets the window's keys go: nothing is open over the page any more.
    #[test]
    fn leaves_nothing_over_the_page_once_it_is_gone() {
        let app = Box::leak(Box::new(app()));
        let open_now = Rc::new(Cell::new(true));
        let shown = open_now.clone();
        let cx = open(app, move |_, _| {
            let mut page = div();
            if shown.get() {
                let props: ChangeViewProps =
                    serde_json::from_value(props(json!({}))).expect("props");
                let closes = shown.clone();
                page = page.child(ChangeView::new(
                    "view",
                    props,
                    |_, _, _| {},
                    move |window, _| {
                        closes.set(false);
                        window.refresh();
                    },
                ));
            }
            page.into_any_element()
        });
        after(Duration::from_secs(1), cx);
        assert!(cx.update(|window, cx| althar_kit::primitives::overlaid(window, cx)));
        keys("escape", cx);
        after(Duration::from_secs(1), cx);
        after(Duration::from_secs(1), cx);
        assert!(!open_now.get());
        assert!(!cx.update(|window, cx| althar_kit::primitives::overlaid(window, cx)));
    }
}
