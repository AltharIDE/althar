//! `outputs/ChangeView`: what a task changed, file by file, over the whole window: the files on the left, with how each
//! changed and how much, and the one you're on as a diff beside them. Escape closes it; j and k, or the arrows, go through
//! the files.
//!
//! A markdown file opens as a page with what the change added tinted and what it took out drawn where it was; `m` goes
//! through its ways. A review's findings are notes under their lines, the files they name first, worst finding first;
//! `[` and `]` go from one to the next. Where the person can comment, a line's number picks it, Shift with it a range, and a
//! box under the lines takes what they say.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _},
    control::focus_handle,
    css::{El, Module, el},
    foundations::{Icon, IconName},
    observe::{Observe as _, ObservePart as _},
    primitives::{
        ActionButton, Button, ButtonSize, ButtonVariant, ClickHandler, Delta, EscapeKey, InLayer,
        Layer, OnEscape, OptionTip, Path, Pressable, Problem, Segmented, SegmentedOption, Spinner,
        SpinnerSize, WithOverlay, after_frame, current_layer, loop_tab,
    },
};
use althar_kit_reads::{
    code::is_markdown_path,
    diff::{Diff, DiffLine, DiffNote, DiffPick},
    finding_note::{
        FindingNote, FindingNoteProps, FindingWeight, NotedFinding, NotedFindingState, heavy_weight,
    },
    markdown::{Markdown, MarkdownFile, MarkdownMarks, MarkdownSize, MarkedMarkdown, mark_changes},
};
use althar_tokens as tokens;
use althar_words::{types::ChangeViewText, words};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement as _, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, point,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::line_comments::{
    self, CommentState, CommentedLines, LineCommentBox, LineCommentNote, ViewedComment,
    picked_lines,
};

static STYLES: Module = Module::new("outputs/ChangeView/ChangeView.module.css");

/// How a file changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangedFileStatus {
    Added,
    #[default]
    Modified,
    Deleted,
    Renamed,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ViewedFile {
    pub path: SharedString,
    /// Where it was, for a file that moved.
    pub from: Option<SharedString>,
    pub status: ChangedFileStatus,
    pub add: u32,
    pub del: u32,
    pub binary: bool,
    /// Some of its change isn't committed yet.
    pub uncommitted: bool,
    /// Made by a tool, not written: it goes last, its diff folded until asked for.
    pub generated: bool,
    /// Left as it was by the change: listed because a finding names it.
    pub untouched: bool,
}

/// A review's finding, where it is in the change now.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewedFinding {
    #[serde(flatten)]
    pub note: NotedFinding,
    /// The file it is about, as the list names it; none for one about no file of the change.
    pub path: Option<SharedString>,
    /// The line of that file it is about now; none where it names the file alone.
    pub line: Option<u32>,
}

/// The file you're on: its diff while it's read, once it's read, or why it couldn't be.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum FileView {
    #[default]
    Loading,
    Failed {
        #[serde(default)]
        message: Option<SharedString>,
    },
    Ready {
        lines: Vec<DiffLine>,
        #[serde(default)]
        truncated: bool,
        /// The lines are the whole file, every one of it and the unchanged ones too, as a page needs.
        #[serde(default)]
        whole: bool,
    },
}

/// A comment the person wrote on lines of a file, to gather.
#[derive(Clone, Debug, PartialEq)]
pub struct NewComment {
    pub path: SharedString,
    pub lines: CommentedLines,
    pub note: SharedString,
}

/// What a story's JSON gives it, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangeViewProps {
    /// The task's branch, and the branch it goes into.
    pub branch: SharedString,
    pub base: Option<SharedString>,
    pub files: Vec<ViewedFile>,
    /// The file you're on; with none, the first.
    pub selected: Option<SharedString>,
    pub view: FileView,
    pub findings: Vec<ViewedFinding>,
    /// The finding you're on.
    pub finding: Option<SharedString>,
    pub comments: Vec<ViewedComment>,
    /// The comment opened from the thread.
    pub comment: Option<SharedString>,
    /// The next number in the thread's composer, which can also have page or canvas comments.
    pub next_comment_number: Option<u32>,
    /// They are on their way.
    pub sending_comments: bool,
    /// The system draws its lights over the window's top row, so the view stays below that row.
    pub under_lights: bool,
}

/// How a markdown file, or one the host shows, is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageWay {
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

/// A file kept as text that shows as something else first: a drawing, a table, a notebook.
fn written_format(path: &str) -> bool {
    let end = path.rsplit('.').next().unwrap_or_default().to_lowercase();
    path.contains('.') && matches!(end.as_str(), "svg" | "csv" | "tsv" | "ipynb")
}

/// What changed in a table is in its lines: its diff says which, the table doesn't.
fn is_table(path: &str) -> bool {
    let end = path.to_lowercase();
    end.ends_with(".csv") || end.ends_with(".tsv")
}

fn weigh(weight: FindingWeight) -> u8 {
    match weight {
        FindingWeight::Blocking => 0,
        FindingWeight::Major => 1,
        FindingWeight::Minor => 2,
        _ => 3,
    }
}

/// Worst first; within a weight, as the reviewer gave them.
pub fn worst_first(findings: &[ViewedFinding]) -> Vec<ViewedFinding> {
    let mut findings = findings.to_vec();
    findings.sort_by_key(|one| weigh(one.note.weight));
    findings
}

/// The files the findings name first, worst finding first; then what was written, then what a tool made: the eye starts on
/// the work. With how many come before what a tool made.
pub fn ordered(files: &[ViewedFile], findings: &[ViewedFinding]) -> (Vec<ViewedFile>, usize) {
    let mut all: Vec<ViewedFile> = Vec::new();
    for path in findings.iter().filter_map(|one| one.path.as_ref()) {
        if !all.iter().any(|file| file.path == *path) {
            all.extend(files.iter().filter(|file| file.path == *path).cloned());
        }
    }
    let rest: Vec<&ViewedFile> = files
        .iter()
        .filter(|file| !all.iter().any(|one| one.path == file.path))
        .collect();
    all.extend(
        rest.iter()
            .filter(|file| !file.generated)
            .map(|one| (*one).clone()),
    );
    let written = all.len();
    all.extend(
        rest.iter()
            .filter(|file| file.generated)
            .map(|one| (*one).clone()),
    );
    (all, written)
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type OnName = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnComment = Rc<dyn Fn(NewComment, &mut Window, &mut App)>;
type OnEdit = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
/// Draws a file of a kind the host shows itself, as it was and as it is; none for one it doesn't.
type Viewer = Rc<dyn Fn(&ViewedFile) -> Option<AnyElement>>;

/// The lines picked to comment on, by their place in the lines they were picked in: from the line first picked to the one
/// last picked, Shift moving the last.
#[derive(Clone)]
struct Picking {
    lines: Vec<DiffLine>,
    anchor: usize,
    focus: usize,
}

/// What the view keeps across frames.
#[derive(Default)]
struct Kept {
    layer: Option<Layer>,
    /// How each file is shown, where the person chose.
    chosen: HashMap<SharedString, PageWay>,
    /// On what isn't about a file.
    apart: bool,
    /// The finding and the comment it last went to.
    gone_to: Option<Option<SharedString>>,
    opened: Option<Option<SharedString>>,
    /// The file its lines are scrolled for: a new one starts at its top.
    at: Option<SharedString>,
    /// The generated files whose diff was asked for.
    unfolded: Vec<SharedString>,
    picking: Option<Picking>,
    /// The comment waiting to go that is open again in its box.
    editing: Option<SharedString>,
}

/// A task's change over the whole window. A modal dialog: draw it to open it.
#[derive(IntoElement)]
pub struct ChangeView {
    id: ElementId,
    props: ChangeViewProps,
    on_select: OnName,
    on_close: Act,
    on_retry: Option<Act>,
    on_finding: Option<OnName>,
    on_comment: Option<OnComment>,
    on_edit_comment: Option<OnEdit>,
    on_remove_comment: Option<OnName>,
    on_send_comments: Option<Act>,
    actions: Option<AnyElement>,
    viewer: Option<Viewer>,
    markdown: Option<MarkdownFile>,
}

impl ChangeView {
    pub fn new(
        id: impl Into<ElementId>,
        props: ChangeViewProps,
        on_select: impl Fn(&str, &mut Window, &mut App) + 'static,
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
            viewer: None,
            markdown: None,
        }
    }

    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ChangeView {
        self.on_retry = Some(Rc::new(on));
        self
    }

    /// Goes to a finding: `[` and `]`, or a note picked.
    pub fn on_finding(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> ChangeView {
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

    /// Changes what one waiting to go says, by its id.
    pub fn on_edit_comment(
        mut self,
        on: impl Fn(&str, &str, &mut Window, &mut App) + 'static,
    ) -> ChangeView {
        self.on_edit_comment = Some(Rc::new(on));
        self
    }

    /// Takes one waiting to go off.
    pub fn on_remove_comment(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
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

    /// Draws a file of a kind the host shows itself. Without it, a binary file is only named.
    pub fn viewer(
        mut self,
        viewer: impl Fn(&ViewedFile) -> Option<AnyElement> + 'static,
    ) -> ChangeView {
        self.viewer = Some(Rc::new(viewer));
        self
    }

    /// What a markdown file's images and links need of the host; its folder is the file's.
    pub fn markdown(mut self, markdown: MarkdownFile) -> ChangeView {
        self.markdown = Some(markdown);
        self
    }
}

/// Lines added and removed, each only when there are some: a moved or binary file shows none.
fn counts(add: u32, del: u32) -> Delta {
    let mut delta = Delta::new();
    if add > 0 {
        delta = delta.added(add);
    }
    if del > 0 {
        delta = delta.removed(del);
    }
    delta
}

fn folder_of(path: &str) -> SharedString {
    path.rsplit_once('/')
        .map_or("", |(folder, _)| folder)
        .to_owned()
        .into()
}

fn commented(line: &DiffLine) -> line_comments::DiffLine {
    let text = line.text().to_owned();
    match (line.old(), line.new()) {
        (Some(old), Some(new)) => line_comments::DiffLine::Context { old, new, text },
        (None, Some(new)) => line_comments::DiffLine::Added { new, text },
        (Some(old), None) => line_comments::DiffLine::Removed { old, text },
        (None, None) => line_comments::DiffLine::Hunk { text },
    }
}

/// Under a file's name in the list: how many findings it has, warm while a heavy one is open, ticked once all are settled.
fn finding_mark(here: &[&ViewedFinding], t: &ChangeViewText) -> El {
    let open = |one: &&&ViewedFinding| one.note.state == NotedFindingState::Open;
    let heavy = here
        .iter()
        .filter(open)
        .any(|one| heavy_weight(one.note.weight));
    let mark = el(&STYLES, if heavy { "markHeavy" } else { "mark" })
        .tag("span")
        .text(t.finding_count(here.len() as f64));
    if here.iter().any(|one| open(&one)) {
        mark
    } else {
        mark.child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Check).size(11.)),
        )
    }
}

/// The dialog's box, kept as its layer's, where a press is inside it.
#[derive(IntoElement)]
struct Measure {
    child: AnyElement,
    layer: Option<Layer>,
}

impl RenderOnce for Measure {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (kept, listens) = (self.layer.clone(), self.layer);
        div().relative().size_full().child(self.child).child(
            canvas(
                move |bounds, window, _| {
                    if let Some(layer) = &kept {
                        layer.set_bounds(window.paint_scale().map_bounds(bounds));
                    }
                },
                move |_, _, window, _| {
                    if let Some(layer) = &listens {
                        layer.listen(window);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

impl RenderOnce for ChangeView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // All of it is over the page, as the web's is in a portal.
        althar_kit::forced::outside(|| self.draw(window, cx))
    }
}

/// The parts one frame of it is drawn from.
struct Frame {
    id: ElementId,
    t: ChangeViewText,
    props: ChangeViewProps,
    kept: Entity<Kept>,
    files: Vec<ViewedFile>,
    findings: Vec<ViewedFinding>,
    on_finding: Option<OnName>,
    on_comment: Option<OnComment>,
    on_edit_comment: Option<OnEdit>,
    on_remove_comment: Option<OnName>,
    on_retry: Option<Act>,
    markdown: Option<MarkdownFile>,
    pick: OnName,
}

impl ChangeView {
    fn draw(self, window: &mut Window, cx: &mut App) -> WithOverlay {
        let id = self.id.clone();
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let t = words().kit.outputs.change_view;
        let kept: Entity<Kept> = window.use_keyed_state(child("kept"), cx, |_, _| Kept::default());
        let props = self.props;
        let findings = worst_first(&props.findings);
        let (files, made_from) = ordered(&props.files, &findings);
        let loose: Vec<&ViewedFinding> = findings.iter().filter(|one| one.path.is_none()).collect();
        let waiting: Vec<&ViewedComment> = props
            .comments
            .iter()
            .filter(|one| one.state == CommentState::Draft)
            .collect();
        let current = props
            .selected
            .as_ref()
            .and_then(|path| files.iter().position(|file| file.path == *path))
            .or((!files.is_empty()).then_some(0));
        let on = findings
            .iter()
            .find(|one| Some(&one.note.id) == props.finding.as_ref());
        let commented_path = props
            .comments
            .iter()
            .find(|one| Some(&one.id) == props.comment.as_ref())
            .map(|one| one.path.clone());
        kept.update(cx, |kept, _| {
            if kept.gone_to.as_ref() != Some(&props.finding) {
                kept.gone_to = Some(props.finding.clone());
                if let Some(on) = on {
                    kept.apart = on.path.is_none();
                    // A finding's note sits under a line of the file's source: going to one opens it there.
                    if let Some(path) = &on.path {
                        kept.chosen.insert(path.clone(), PageWay::Source);
                    }
                }
            }
            if kept.opened.as_ref() != Some(&props.comment) {
                kept.opened = Some(props.comment.clone());
                if let Some(path) = &commented_path {
                    kept.chosen.insert(path.clone(), PageWay::Source);
                }
            }
        });

        // The layer it opens in: Escape and a press outside close it. The view itself takes focus, where j and k work.
        let content = focus_handle(&child("content"), window, cx);
        if kept.read(cx).layer.is_none() {
            let close = self.on_close.clone();
            let on_escape: OnEscape = Rc::new(move |_: &mut EscapeKey, window, cx| {
                close(window, cx);
                true
            });
            let layer = Layer::open(current_layer(), on_escape, window, cx);
            kept.update(cx, |kept, _| kept.layer = Some(layer));
            let content = content.clone();
            after_frame(window, cx, move |window, cx| content.focus(window, cx));
        }
        let layer = kept.read(cx).layer.clone();
        if let Some(layer) = &layer {
            let close = self.on_close.clone();
            layer.on_outside(Rc::new(move |event, window, cx| {
                if event.button == MouseButton::Left && !event.modifiers.control {
                    close(window, cx);
                }
            }));
        }

        // With no file to be on, what isn't about one is all there is to show.
        let showing_loose = !loose.is_empty() && (kept.read(cx).apart || current.is_none());
        let pick: OnName = {
            let (kept, on_select) = (kept.clone(), self.on_select.clone());
            Rc::new(move |path, window, cx| {
                kept.update(cx, |kept, _| kept.apart = false);
                on_select(path, window, cx);
                window.refresh();
            })
        };
        let go_finding = self.on_finding.clone().map(|on_finding| {
            let ids: Vec<(SharedString, Option<SharedString>)> = findings
                .iter()
                .map(|one| (one.note.id.clone(), one.path.clone()))
                .collect();
            let (at, kept, pick) = (props.finding.clone(), kept.clone(), pick.clone());
            let here = current.map(|at| files[at].path.clone());
            Rc::new(move |by: i32, window: &mut Window, cx: &mut App| {
                let now = ids.iter().position(|(id, _)| Some(id) == at.as_ref());
                let next = match now {
                    None if by > 0 => Some(0),
                    None => ids.len().checked_sub(1),
                    Some(now) => now.checked_add_signed(by as isize),
                };
                let Some((id, path)) = next.and_then(|next| ids.get(next)) else {
                    return;
                };
                on_finding(id, window, cx);
                match path {
                    None => kept.update(cx, |kept, _| kept.apart = true),
                    Some(path) if Some(path) != here.as_ref() => pick(path, window, cx),
                    Some(_) => kept.update(cx, |kept, _| kept.apart = false),
                }
                window.refresh();
            }) as Rc<dyn Fn(i32, &mut Window, &mut App)>
        });

        let frame = Frame {
            id: id.clone(),
            t,
            kept: kept.clone(),
            files: files.clone(),
            findings: findings.clone(),
            on_finding: self.on_finding.clone(),
            on_comment: self.on_comment,
            on_edit_comment: self.on_edit_comment,
            on_remove_comment: self.on_remove_comment,
            on_retry: self.on_retry,
            markdown: self.markdown,
            pick: pick.clone(),
            props: props.clone(),
        };
        let shown = current.filter(|_| !showing_loose).map(|at| {
            Shown::of(
                &frame,
                &files[at],
                self.viewer.as_ref(),
                commented_path.as_ref(),
                cx,
            )
        });
        let ways = shown.as_ref().map(|shown| (shown.ways.clone(), shown.way));

        let keys = {
            let (content, kept, pick) = (content.clone(), kept.clone(), pick.clone());
            let paths: Vec<SharedString> = files.iter().map(|file| file.path.clone()).collect();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = &event.keystroke;
                if key.key == "tab" {
                    loop_tab(&content, key.modifiers.shift, window, cx);
                    window.prevent_default();
                    return;
                }
                let modifiers = key.modifiers;
                if modifiers.platform
                    || modifiers.control
                    || modifiers.alt
                    || window.default_prevented()
                {
                    return;
                }
                let step = |by: isize, window: &mut Window, cx: &mut App| {
                    let next = current.and_then(|at| at.checked_add_signed(by));
                    if let Some(path) = next.and_then(|next| paths.get(next)) {
                        pick(path, window, cx);
                    }
                };
                match key.key.as_str() {
                    "j" | "down" => step(1, window, cx),
                    "k" | "up" => step(-1, window, cx),
                    "]" | "[" => match &go_finding {
                        Some(go) if key.key == "]" => go(1, window, cx),
                        Some(go) => go(-1, window, cx),
                        None => return,
                    },
                    "m" => {
                        let Some((ways, way)) = ways.as_ref().filter(|(ways, _)| !ways.is_empty())
                        else {
                            return;
                        };
                        let at = ways.iter().position(|one| one == way).unwrap_or(0);
                        let next = ways[(at + 1) % ways.len()];
                        if let Some(path) = current.and_then(|at| paths.get(at)) {
                            kept.update(cx, |kept, _| kept.chosen.insert(path.clone(), next));
                        }
                        window.refresh();
                    }
                    _ => return,
                }
                window.prevent_default();
                cx.stop_propagation();
            }
        };

        // Its head: what it is, how much, and what opens it elsewhere or sends it.
        let (add, del) = files
            .iter()
            .fold((0, 0), |(add, del), file| (add + file.add, del + file.del));
        let branch = match &props.base {
            Some(base) => t.into(&props.branch, base).into(),
            None => props.branch.clone(),
        };
        let mut head = el(&STYLES, "head")
            .tag("header")
            .child(
                el(&STYLES, "title")
                    .tag("h2")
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
                    .text(t.files(files.iter().filter(|file| !file.untouched).count() as f64))
                    .element(counts(add, del)),
            );
        if !findings.is_empty() {
            let of = |state: NotedFindingState| {
                findings
                    .iter()
                    .filter(|one| one.note.state == state)
                    .count()
            };
            let (open, fixed) = (of(NotedFindingState::Open), of(NotedFindingState::Fixed));
            head = head.child(el(&STYLES, "sum").tag("span").text(t.findings_sum(
                open as f64,
                fixed as f64,
                (findings.len() - open - fixed) as f64,
            )));
        }
        let sends = self
            .on_send_comments
            .clone()
            .filter(|_| !waiting.is_empty());
        let acts = self.actions.is_some() || sends.is_some();
        if acts {
            let mut actions = el(&STYLES, "actions").tag("span");
            if let Some(send) = sends {
                actions = actions.element(
                    Button::new(child("send"), t.send(waiting.len() as f64))
                        .variant(ButtonVariant::Signal)
                        .size(ButtonSize::Small)
                        .busy(props.sending_comments)
                        .on_click(move |_, window, cx| send(window, cx)),
                );
            }
            if let Some(more) = self.actions {
                actions = actions.element(more);
            }
            head = head.child(actions);
        }
        let close = self.on_close.clone();
        head = head.child(
            el(&STYLES, if acts { "close closeAfter" } else { "close" }).styling(
                ActionButton::new(child("close"), t.close)
                    .icon(IconName::Close)
                    .kbd(t.close_key)
                    .on_click(move |_, window, cx| close(window, cx)),
            ),
        );

        // Comments on files the change no longer has: above whatever is shown.
        let detached: Vec<ViewedComment> = waiting
            .iter()
            .filter(|one| !files.iter().any(|file| file.path == one.path))
            .map(|one| ViewedComment {
                line: None,
                ..(*one).clone()
            })
            .collect();
        let detached = frame.earlier("detached", &detached, true, None);

        let narrow = f32::from(window.viewport_size().width) <= 760.;
        let body = if current.is_none() && loose.is_empty() {
            detached.unwrap_or_else(|| el(&STYLES, "empty").tag("p").text(t.empty))
        } else {
            let list = frame.list(
                &loose,
                showing_loose,
                current,
                made_from,
                &child("files"),
                window,
                cx,
            );
            let code = el(&STYLES, "code").tag("section");
            let scroll = window
                .use_keyed_state(child("scroll"), cx, |_, _| ScrollHandle::new())
                .read(cx)
                .clone();
            let at = shown.as_ref().map(|shown| shown.file.path.clone());
            if kept.read(cx).at != at {
                kept.update(cx, |kept, _| {
                    kept.at = at.clone();
                    kept.picking = None;
                    kept.editing = None;
                });
                scroll.set_offset(point(px(0.), px(0.)));
            }
            let label = at.unwrap_or_else(|| t.loose.into());
            let code = code
                .id(child("code"))
                .on(div()
                    .id(child("code"))
                    .role(Role::Region)
                    .aria_label(label)
                    .overflow_scroll()
                    .track_scroll(&scroll))
                .observed();
            let code = match shown {
                None => code
                    .child(
                        el(&STYLES, "fileHead")
                            .child(el(&STYLES, "filePath").tag("span").text(t.loose)),
                    )
                    .children(detached)
                    .child(loose.iter().fold(el(&STYLES, "apart"), |all, one| {
                        all.element(frame.finding(one))
                    })),
                Some(shown) => frame.file(code, shown, detached, window, cx),
            };
            el(&STYLES, "body").child(list).child(code)
        };

        let viewport = window.viewport_size();
        let (inset, top) = match (narrow, props.under_lights) {
            (true, false) => (0., 0.),
            (true, true) => (0., 40.),
            (false, false) => (24., 24.),
            (false, true) => (24., 48.),
        };
        let (width, height) = (
            viewport.width - px(2. * inset),
            viewport.height - px(top + inset),
        );
        let dialog = el(&STYLES, "dialog")
            .id(child("content"))
            .global("ch-root")
            .style("position", "relative")
            .style("inset", "auto")
            .style("width", format!("{}px", f32::from(width)))
            .style("height", format!("{}px", f32::from(height)))
            .on(div()
                .id(child("content"))
                .role(Role::Dialog)
                .aria_label(t.title)
                .track_focus(&content)
                .on_key_down(keys))
            // A modal dialog: the page under it is hidden from the tree, as Radix hides it on the web.
            .finish(|dialog| {
                althar_kit::observe::say(althar_kit::observe::Said {
                    modal: true,
                    ..Default::default()
                });
                dialog.observe().into_any_element()
            })
            .child(head)
            .child(body);
        let overlay = div()
            .id(child("overlay"))
            .absolute()
            .top_0()
            .left_0()
            .w(viewport.width)
            .h(viewport.height)
            .child(
                el(&STYLES, "overlay")
                    .id(child("scrim"))
                    .on(div().id(child("scrim")))
                    .finish(|scrim| scrim.part("overlay").into_any_element())
                    .style("position", "absolute")
                    .style("top", "0")
                    .style("left", "0")
                    .style("width", "100%")
                    .style("height", "100%"),
            )
            .child(
                div()
                    .absolute()
                    .top(px(top))
                    .left(px(inset))
                    .w(width)
                    .h(height)
                    .child(Measure {
                        child: dialog.into_any_element(),
                        layer: layer.clone(),
                    }),
            )
            .occlude();
        WithOverlay::new(
            div().size(px(0.)),
            Some(InLayer::new(layer, overlay).into_any_element()),
            tokens::Z_DIALOG,
        )
    }
}

/// The file you're on, and how it is shown.
struct Shown {
    file: ViewedFile,
    /// The ways it can be shown: none where it has but one.
    ways: Vec<PageWay>,
    way: PageWay,
    /// As a page, with what of its change is marked.
    page: Option<MarkedMarkdown>,
    /// As the host shows it.
    viewed: Option<AnyElement>,
    /// The host shows it, and its diff is a press away.
    looks: bool,
}

impl Shown {
    fn of(
        frame: &Frame,
        file: &ViewedFile,
        viewer: Option<&Viewer>,
        commented: Option<&SharedString>,
        cx: &App,
    ) -> Shown {
        let drawn = || viewer.and_then(|viewer| viewer(file));
        // A markdown file as a page, unless asked for as its diff.
        let marked = match &frame.props.view {
            FileView::Ready {
                lines,
                truncated: false,
                whole: true,
            } if is_markdown_path(&file.path)
                && !file.binary
                && !file.generated
                && !lines.is_empty() =>
            {
                mark_changes(lines)
            }
            _ => None,
        };
        // A drawing, a table or a notebook, as the host shows it: a file that is text, so its diff is a press away.
        let written = written_format(&file.path);
        let viewed = (written && !file.binary && !file.untouched)
            .then(drawn)
            .flatten();
        let looks = viewed.is_some();
        // Its change marked, where it has one to mark: a file that is new is only a page, one that is gone only what it
        // took out.
        let marks = marked.as_ref().is_some_and(MarkedMarkdown::has_marks);
        let ways = if looks || !marks {
            vec![PageWay::Rendered, PageWay::Source]
        } else if file.status == ChangedFileStatus::Deleted {
            vec![PageWay::Changes, PageWay::Source]
        } else {
            vec![PageWay::Rendered, PageWay::Changes, PageWay::Source]
        };
        let named = frame.findings.iter().any(|one| {
            one.path.as_ref() == Some(&file.path)
                && Some(&one.note.id) == frame.props.finding.as_ref()
        });
        let wanted = frame.kept.read(cx).chosen.get(&file.path).copied();
        let wanted = wanted.unwrap_or({
            if commented == Some(&file.path) || named || (looks && is_table(&file.path)) {
                PageWay::Source
            } else {
                PageWay::Changes
            }
        });
        let way = if ways.contains(&wanted) {
            wanted
        } else {
            ways[0]
        };
        let several = marked.is_some() || looks;
        let page = marked.filter(|_| way != PageWay::Source).map(|marked| {
            if way == PageWay::Changes {
                marked
            } else {
                MarkedMarkdown {
                    source: marked.source,
                    marks: MarkdownMarks::default(),
                }
            }
        });
        let viewed = if looks {
            viewed.filter(|_| way != PageWay::Source)
        } else if written {
            None
        } else {
            drawn()
        };
        Shown {
            file: file.clone(),
            ways: if several { ways } else { Vec::new() },
            way,
            page,
            viewed,
            looks,
        }
    }
}

impl Frame {
    fn child(&self, what: impl Into<SharedString>) -> ElementId {
        ElementId::NamedChild(Arc::new(self.id.clone()), what.into())
    }

    fn finding(&self, one: &ViewedFinding) -> FindingNote {
        let note = FindingNote::new(
            self.child(format!("finding-{}", one.note.id)),
            FindingNoteProps {
                finding: one.note.clone(),
                current: Some(&one.note.id) == self.props.finding.as_ref(),
            },
        );
        match self.on_finding.clone() {
            Some(on) => note.on_pick(move |id, window, cx| on(id, window, cx)),
            None => note,
        }
    }

    /// The files, each with how it changed, how much, and what is said of it.
    #[allow(clippy::too_many_arguments)]
    fn list(
        &self,
        loose: &[&ViewedFinding],
        showing_loose: bool,
        current: Option<usize>,
        made_from: usize,
        id: &ElementId,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let t = &self.t;
        let mut list = El::new().tag("ul").id(self.child("list"));
        let row = |id: ElementId,
                   class: String,
                   name: SharedString,
                   on: bool,
                   press: ClickHandler,
                   window: &mut Window,
                   cx: &mut App| {
            let (root, pointer) = Pressable {
                on_click: Some(press),
                ..Pressable::new(id.clone(), name, Default::default())
            }
            .build(window, cx);
            let mut row = El::new().tag("button").id(id);
            for class in class.split(' ') {
                row = row.class(&STYLES, leaked(class));
            }
            row.when(on, |row| row.attr("aria-current", "true"))
                .pointer(pointer)
                .on(root)
                .finish(move |row| {
                    row.aria(Aria {
                        current: on.then_some(AriaCurrent::True),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                })
        };
        if !loose.is_empty() {
            let kept = self.kept.clone();
            let mark = t.finding_count(loose.len() as f64);
            let class = if showing_loose { "file on" } else { "file" };
            let button = row(
                self.child("loose"),
                class.to_owned(),
                format!("{} {mark}", t.loose).into(),
                showing_loose,
                Rc::new(move |_, window, cx| {
                    kept.update(cx, |kept, _| kept.apart = true);
                    window.refresh();
                }),
                window,
                cx,
            )
            .child(el(&STYLES, "path").tag("span").text(t.loose))
            .child(finding_mark(loose, t));
            list = list.child(El::new().tag("li").child(button));
        }
        for (at, file) in self.files.iter().enumerate() {
            let on = !showing_loose && Some(at) == current;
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
            let here: Vec<&ViewedFinding> = self
                .findings
                .iter()
                .filter(|one| one.path.as_ref() == Some(&file.path))
                .collect();
            let said = self
                .props
                .comments
                .iter()
                .filter(|one| one.path == file.path && one.state != CommentState::Addressed)
                .count();
            let meta: Vec<&str> = status
                .into_iter()
                .chain(file.uncommitted.then_some(t.uncommitted))
                .collect();
            // Its name is all its row says, as the web's button is named by what is in it.
            let mut name = file.path.to_string();
            if file.add > 0 {
                name.push_str(&format!(" +{}", file.add));
            }
            if file.del > 0 {
                name.push_str(&format!(" −{}", file.del));
            }
            if !meta.is_empty() {
                name.push_str(&format!(" {}", t.meta(&meta)));
            }
            if !here.is_empty() {
                name.push_str(&format!(" {}", t.finding_count(here.len() as f64)));
            }
            if said > 0 {
                name.push_str(&format!(" {}", t.comment_count(said as f64)));
            }
            let mut class = "file".to_owned();
            if on {
                class.push_str(" on");
            }
            if file.generated {
                class.push_str(" made");
            }
            let (pick, path) = (self.pick.clone(), file.path.clone());
            let theme = althar_kit::theme::ActiveTheme::theme(&*cx).tokens;
            let quiet = althar_kit::theme::colour(theme.t_3);
            let mut words =
                Path::new(self.child(format!("path-{at}")), file.path.clone()).dir_color(quiet);
            if file.generated {
                words = words.name_color(quiet);
            }
            let mut button = row(
                self.child(format!("file-{at}")),
                class,
                name.into(),
                on,
                Rc::new(move |_, window, cx| pick(&path, window, cx)),
                window,
                cx,
            )
            .child(el(&STYLES, "path").styling(words))
            .child(el(&STYLES, "delta").element(counts(file.add, file.del)));
            if !meta.is_empty() {
                button = button.child(el(&STYLES, "meta").tag("span").text(t.meta(&meta)));
            }
            if !here.is_empty() {
                button = button.child(finding_mark(&here, t));
            }
            if said > 0 {
                button = button.child(
                    el(&STYLES, "mark")
                        .tag("span")
                        .text(t.comment_count(said as f64)),
                );
            }
            let mut item = El::new().tag("li");
            if at == made_from && made_from > 0 {
                item = item.child(el(&STYLES, "group").tag("p").text(t.generated_list));
            }
            list = list.child(item.child(button));
        }
        el(&STYLES, "files")
            .tag("nav")
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .role(Role::Navigation)
                .aria_label(t.list)
                .overflow_y_scroll())
            .observed()
            .child(list)
    }

    /// The file you're on: its name, its ways, and what it holds.
    fn file(
        &self,
        code: El,
        shown: Shown,
        detached: Option<El>,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let t = &self.t;
        let file = shown.file.clone();
        let mut head = el(&STYLES, "fileHead")
            .child(el(&STYLES, "filePath").tag("span").text(file.path.clone()));
        if let Some(from) = &file.from {
            head = head.child(el(&STYLES, "from").tag("span").text(t.moved_from(from)));
        }
        if !shown.ways.is_empty() {
            let (kept, path, ways) = (self.kept.clone(), file.path.clone(), shown.ways.clone());
            let options = shown
                .ways
                .iter()
                .map(|way| {
                    let (label, tip) = match way {
                        PageWay::Rendered if shown.looks => (t.rendered, t.shown_tip),
                        PageWay::Rendered => (t.rendered, t.rendered_tip),
                        PageWay::Changes => (t.changes, t.changes_tip),
                        PageWay::Source => (t.source, t.source_tip),
                    };
                    SegmentedOption {
                        tooltip: Some(OptionTip {
                            label: tip.into(),
                            kbd: Some("m".into()),
                        }),
                        ..SegmentedOption::new(way.value(), label)
                    }
                })
                .collect();
            head = head.child(
                el(&STYLES, "ways").styling(
                    Segmented::new(self.child("ways"), options, Some(shown.way.value().into()))
                        .label(t.show)
                        .on_change(move |value, window, cx| {
                            if let Some(way) = ways.iter().find(|way| *value == *way.value()) {
                                let way = *way;
                                kept.update(cx, |kept, _| kept.chosen.insert(path.clone(), way));
                                window.refresh();
                            }
                        }),
                ),
            );
        }
        let mut code = code.child(head).children(detached);
        if file.uncommitted {
            code = code.child(el(&STYLES, "note").tag("p").text(t.uncommitted_note));
        }
        self.body(code, shown, window, cx)
    }

    fn body(&self, code: El, shown: Shown, _: &mut Window, cx: &mut App) -> El {
        let t = &self.t;
        let Shown {
            file, page, viewed, ..
        } = shown;
        let comments: Vec<&ViewedComment> = self
            .props
            .comments
            .iter()
            .filter(|one| one.path == file.path)
            .collect();
        // Comments whose lines are gone from the file's change: above it, saying so.
        let gone: Vec<ViewedComment> = comments
            .iter()
            .filter(|one| one.line.is_none())
            .map(|one| (*one).clone())
            .collect();
        let code = code.children(self.earlier("gone", &gone, false, Some(t.comments_gone)));
        let lines: &[DiffLine] = match &self.props.view {
            FileView::Ready { lines, .. } => lines,
            _ => &[],
        };
        let notes = self.notes(&file, &comments, lines, cx);
        let quiet = |words: &str| {
            el(&STYLES, "quiet")
                .tag("p")
                .text(SharedString::from(words.to_owned()))
        };
        // Where there are no lines to put them under, the notes go first.
        let alone = |notes: Vec<DiffNote>| {
            (!notes.is_empty()).then(|| {
                notes.into_iter().fold(el(&STYLES, "apart"), |all, note| {
                    all.child(El::new().element(note.node))
                })
            })
        };
        if let Some(viewed) = viewed {
            return code
                .children(alone(notes))
                .child(el(&STYLES, "viewer").element(viewed));
        }
        if file.binary {
            return code.children(alone(notes)).child(quiet(t.binary));
        }
        // A generated file's diff stays folded until asked for: its lines are a tool's, not the work's.
        let unfolded = self.kept.read(cx).unfolded.contains(&file.path);
        if file.generated && notes.is_empty() && comments.is_empty() && !unfolded {
            let (kept, path) = (self.kept.clone(), file.path.clone());
            return code.child(
                el(&STYLES, "made")
                    .child(quiet(
                        &t.generated(f64::from(file.add), f64::from(file.del)),
                    ))
                    .element(
                        Button::new(self.child("show-generated"), t.show_generated)
                            .size(ButtonSize::Small)
                            .on_click(move |_, window, cx| {
                                kept.update(cx, |kept, _| kept.unfolded.push(path.clone()));
                                window.refresh();
                            }),
                    ),
            );
        }
        match &self.props.view {
            FileView::Loading => code.child(
                el(&STYLES, "quiet")
                    .tag("p")
                    .element(Spinner::new(self.child("loading")).size(SpinnerSize::Small))
                    .text(t.loading),
            ),
            FileView::Failed { message } => {
                let mut problem = Problem::new(
                    self.child("failed"),
                    message.clone().unwrap_or_else(|| t.failed.into()),
                )
                .banner(true);
                if let Some(retry) = self.on_retry.clone() {
                    problem = problem.action(
                        Button::new(self.child("retry"), t.try_again)
                            .size(ButtonSize::Small)
                            .on_click(move |_, window, cx| retry(window, cx)),
                    );
                }
                code.children(alone(notes))
                    .child(el(&STYLES, "failed").element(problem))
            }
            FileView::Ready { lines, .. } if lines.is_empty() => {
                code.children(alone(notes)).child(quiet(&match &file.from {
                    Some(from) => t.moved(from),
                    None => t.empty.to_owned(),
                }))
            }
            FileView::Ready {
                lines, truncated, ..
            } => {
                if let Some(page) = page {
                    let given = self.markdown.clone().unwrap_or_default();
                    let paths: Vec<SharedString> = self
                        .files
                        .iter()
                        .filter(|file| !file.untouched)
                        .map(|file| file.path.clone())
                        .collect();
                    let (pick, opens) = (self.pick.clone(), given.open.clone());
                    let markdown = MarkdownFile {
                        folder: folder_of(&file.path),
                        // A file of the change is picked here; another opens where the host opens it.
                        open: opens.map(|opens| {
                            Rc::new(move |path: &str, window: &mut Window, cx: &mut App| {
                                if paths.iter().any(|one| one.as_ref() == path) {
                                    pick(path, window, cx);
                                } else {
                                    opens(path, window, cx);
                                }
                            }) as _
                        }),
                        ..given
                    };
                    return code.children(alone(notes)).element(
                        Markdown::new(self.child(format!("page-{}", file.path)), page.source)
                            .marks(page.marks)
                            .size(MarkdownSize::Panel)
                            .class(&STYLES, "page")
                            .file(markdown),
                    );
                }
                let mut diff = Diff::new(self.child(format!("diff-{}", file.path)), lines.clone())
                    .label(file.path.clone())
                    .path(file.path.clone())
                    .old_numbers(true)
                    .fold(3)
                    .notes(notes);
                if self.on_comment.is_some() {
                    diff = diff
                        .picked(self.picked(lines, cx))
                        .on_pick(self.picks(lines));
                }
                let code = code.child(el(&STYLES, "diff").element(diff));
                if *truncated {
                    code.child(quiet(t.truncated))
                } else {
                    code
                }
            }
        }
    }

    /// Lines read again, as the change moves, leave nothing picked, so a comment is never made on lines other than those it
    /// showed.
    fn picked(&self, lines: &[DiffLine], cx: &App) -> Option<DiffPick> {
        let kept = self.kept.read(cx);
        let picking = kept.picking.as_ref().filter(|now| now.lines == lines)?;
        Some(DiffPick {
            from: picking.anchor.min(picking.focus),
            to: picking.anchor.max(picking.focus),
        })
    }

    fn picks(
        &self,
        lines: &[DiffLine],
    ) -> impl Fn(usize, bool, &mut Window, &mut App) + 'static + use<> {
        let (kept, lines) = (self.kept.clone(), lines.to_vec());
        move |at, extend, window, cx| {
            kept.update(cx, |kept, _| {
                kept.editing = None;
                let current = kept.picking.take().filter(|now| now.lines == lines);
                kept.picking = match current {
                    Some(now) if extend => Some(Picking { focus: at, ..now }),
                    Some(now) if now.anchor == at && now.focus == at => None,
                    _ => Some(Picking {
                        lines: lines.clone(),
                        anchor: at,
                        focus: at,
                    }),
                };
            });
            window.refresh();
        }
    }

    /// What stands under the file's lines: its findings, the comments said, and the box under those picked.
    fn notes(
        &self,
        file: &ViewedFile,
        comments: &[&ViewedComment],
        lines: &[DiffLine],
        cx: &App,
    ) -> Vec<DiffNote> {
        let ct = &words().kit.outputs.line_comments;
        let waiting = self
            .props
            .comments
            .iter()
            .filter(|one| one.state == CommentState::Draft)
            .count();
        let next = self.props.next_comment_number.unwrap_or(waiting as u32 + 1);
        let mut notes: Vec<DiffNote> = self
            .findings
            .iter()
            .filter(|one| one.path.as_ref() == Some(&file.path))
            .map(|one| DiffNote {
                key: one.note.id.clone(),
                line: one.line.unwrap_or(1),
                old: false,
                at: None,
                node: self.finding(one).into_any_element(),
            })
            .collect();
        let editing = self.kept.read(cx).editing.clone();
        let stop: Act = {
            let kept = self.kept.clone();
            Rc::new(move |window, cx| {
                kept.update(cx, |kept, _| kept.editing = None);
                window.refresh();
            })
        };
        for one in comments {
            let Some(line) = one.line else { continue };
            let node = match self
                .on_edit_comment
                .clone()
                .filter(|_| editing.as_ref() == Some(&one.id))
            {
                Some(edit) => {
                    let (id, done, cancels) = (one.id.clone(), stop.clone(), stop.clone());
                    let said = ct.lines(
                        one.lines.side.as_str(),
                        f64::from(one.lines.start),
                        f64::from(one.lines.end),
                    );
                    let mut again = LineCommentBox::new(
                        self.child(format!("comment-box-{}", one.id)),
                        said,
                        one.n.unwrap_or(next),
                        move |note, window, cx| {
                            edit(&id, note, window, cx);
                            done(window, cx);
                        },
                        move |window, cx| cancels(window, cx),
                    )
                    .default_value(one.note.clone())
                    .existing(true);
                    if let Some(remove) = self.on_remove_comment.clone() {
                        let (id, done) = (one.id.clone(), stop.clone());
                        again = again.on_remove(move |window, cx| {
                            remove(&id, window, cx);
                            done(window, cx);
                        });
                    }
                    again.into_any_element()
                }
                None => self.comment(one, false).into_any_element(),
            };
            notes.push(DiffNote {
                key: format!("comment-{}", one.id).into(),
                line,
                old: one.lines.side == line_comments::CommentSide::Old,
                at: None,
                node,
            });
        }
        if let (Some(on_comment), Some(pick)) = (self.on_comment.clone(), self.picked(lines, cx)) {
            let plain: Vec<line_comments::DiffLine> = lines.iter().map(commented).collect();
            let picked = picked_lines(
                &plain,
                line_comments::DiffPick {
                    from: pick.from,
                    to: pick.to,
                },
            );
            if let Some(picked) = picked {
                let unpick: Act = {
                    let kept = self.kept.clone();
                    Rc::new(move |window, cx| {
                        kept.update(cx, |kept, _| kept.picking = None);
                        window.refresh();
                    })
                };
                let said = ct.lines(
                    picked.side.as_str(),
                    f64::from(picked.start),
                    f64::from(picked.end),
                );
                let (path, done) = (file.path.clone(), unpick.clone());
                let new = LineCommentBox::new(
                    self.child("comment-new"),
                    said,
                    next,
                    move |note, window, cx| {
                        let comment = NewComment {
                            path: path.clone(),
                            lines: picked.clone(),
                            note: note.to_owned().into(),
                        };
                        on_comment(comment, window, cx);
                        done(window, cx);
                    },
                    move |window, cx| unpick(window, cx),
                );
                notes.push(DiffNote {
                    key: "comment-new".into(),
                    line: 0,
                    old: false,
                    at: Some(pick.to),
                    node: new.into_any_element(),
                });
            }
        }
        notes
    }

    /// A comment as its note, with what the person may do with it while it waits to go.
    fn comment(&self, one: &ViewedComment, show_path: bool) -> LineCommentNote {
        let mut note = LineCommentNote::new(self.child(format!("comment-{}", one.id)), one.clone())
            .current(Some(&one.id) == self.props.comment.as_ref())
            .show_path(show_path);
        if one.state != CommentState::Draft {
            return note;
        }
        if self.on_edit_comment.is_some() && !show_path && one.line.is_some() {
            let (kept, id) = (self.kept.clone(), one.id.clone());
            note = note.on_edit(move |window, cx| {
                kept.update(cx, |kept, _| kept.editing = Some(id.clone()));
                window.refresh();
            });
        }
        if let Some(remove) = self.on_remove_comment.clone() {
            let id = one.id.clone();
            note = note.on_remove(move |window, cx| remove(&id, window, cx));
        }
        note
    }

    /// Comments with no line to go under, one after another.
    fn earlier(
        &self,
        id: &'static str,
        comments: &[ViewedComment],
        show_path: bool,
        caption: Option<&'static str>,
    ) -> Option<El> {
        if comments.is_empty() {
            return None;
        }
        let mut all = el(&STYLES, "apart").id(self.child(id));
        if let Some(caption) = caption {
            all = all.child(el(&STYLES, "note").tag("p").text(caption));
        }
        Some(
            comments
                .iter()
                .fold(all, |all, one| all.element(self.comment(one, show_path))),
        )
    }
}

/// A row's class by its name: one of the few it has.
fn leaked(class: &str) -> &'static str {
    match class {
        "on" => "on",
        "made" => "made",
        _ => "file",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, generated: bool) -> ViewedFile {
        ViewedFile {
            path: path.to_owned().into(),
            generated,
            ..ViewedFile::default()
        }
    }

    fn finding(id: &str, weight: FindingWeight, path: Option<&str>) -> ViewedFinding {
        ViewedFinding {
            note: NotedFinding {
                id: id.to_owned().into(),
                weight,
                title: None,
                claim: "It waits forever.".into(),
                state: NotedFindingState::Open,
                reason: None,
                commit: None,
            },
            path: path.map(|path| path.to_owned().into()),
            line: Some(1),
        }
    }

    #[test]
    fn lists_what_findings_name_first_worst_first_then_what_was_written_then_what_a_tool_made() {
        let findings = worst_first(&[
            finding("a", FindingWeight::Nit, Some("c.ts")),
            finding("b", FindingWeight::Blocking, Some("bun.lock")),
            finding("c", FindingWeight::Major, None),
        ]);
        let ids: Vec<&str> = findings.iter().map(|one| one.note.id.as_ref()).collect();
        assert_eq!(ids, ["b", "c", "a"]);
        let given = [
            file("a.ts", false),
            file("made.snap", true),
            file("bun.lock", true),
            file("c.ts", false),
        ];
        let (files, made) = ordered(&given, &findings);
        let paths: Vec<&str> = files.iter().map(|one| one.path.as_ref()).collect();
        assert_eq!(paths, ["bun.lock", "c.ts", "a.ts", "made.snap"]);
        assert_eq!(made, 3);
    }

    #[test]
    fn a_drawing_a_table_or_a_notebook_is_text_shown_as_something_else() {
        assert!(written_format("docs/flow.SVG"));
        assert!(written_format("rates.csv") && is_table("rates.csv"));
        assert!(!written_format("photo.png"));
        assert!(!written_format("csv"));
    }
}
