//! `thread/Diff`: the file's own lines in their colours, with the changed words inside a line marked more strongly, so
//! the eye lands on what moved.
//!
//! A long diff's rows go in strips, as the web's go in chunks (`lib/code/chunks.ts`), but of a few lines each: a strip is
//! drawn while it is near the screen, and held at the size its rows take while it isn't; and it is kept (`css::kept`), so
//! that a diff that scrolls draws no line of it again. One stays drawn wherever it is while the keys are in it, a note is
//! under one of its lines, or words are being selected, whose lines are all to be copied.
//! What is read of its lines, its folds, its strips and its two sides, is read once, and again where they change.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::Deref,
    rc::Rc,
    sync::LazyLock,
    time::Instant,
};

use althar_kit::{
    code::{
        Run,
        chunks::{CHUNK, width_of},
        syntax::{TokenLines, tokens},
    },
    control::focus_handle,
    css::{self, El, Latest, Module, el},
    dom::{Block, reveal_in_scroller},
    forced::{self, Kind},
    foundations::{DiffLineKind, Inking},
    primitives::{Pressable, VisuallyHidden},
    text::selection,
};
use althar_tokens as tokens;
use althar_words::{types::DiffText, words};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    RenderOnce, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _, StyleRefinement,
    Styled, Window, canvas, canvas_again, div, prelude::FluentBuilder as _, px,
};
use regex::Regex;
use serde::Deserialize;

use crate::inked::{Stretch, inked_as, stretches_of};

static STYLES: Module = Module::new("thread/Diff/Diff.module.css");

/// A line of a diff. Context lines carry both numbers; an added line only its new one, a removed line only its old
/// one. `changed` names the stretches of the line that differ from its counterpart, marked where they occur.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DiffLine {
    Hunk {
        text: String,
    },
    Context {
        old: u32,
        new: u32,
        text: String,
    },
    Added {
        new: u32,
        text: String,
        #[serde(default)]
        changed: Vec<String>,
    },
    Removed {
        old: u32,
        text: String,
        #[serde(default)]
        changed: Vec<String>,
    },
}

impl DiffLine {
    pub fn kind(&self) -> DiffLineKind {
        match self {
            DiffLine::Hunk { .. } => DiffLineKind::Hunk,
            DiffLine::Context { .. } => DiffLineKind::Context,
            DiffLine::Added { .. } => DiffLineKind::Added,
            DiffLine::Removed { .. } => DiffLineKind::Removed,
        }
    }

    pub fn text(&self) -> &str {
        match self {
            DiffLine::Hunk { text }
            | DiffLine::Context { text, .. }
            | DiffLine::Added { text, .. }
            | DiffLine::Removed { text, .. } => text,
        }
    }

    /// Its number in the file as it was, where it has one.
    pub fn old(&self) -> Option<u32> {
        match self {
            DiffLine::Context { old, .. } | DiffLine::Removed { old, .. } => Some(*old),
            _ => None,
        }
    }

    /// Its number in the new file, where it has one.
    #[allow(
        clippy::new_ret_no_self,
        reason = "the line's number in the new file, as the web's `new`"
    )]
    pub fn new(&self) -> Option<u32> {
        match self {
            DiffLine::Context { new, .. } | DiffLine::Added { new, .. } => Some(*new),
            _ => None,
        }
    }

    /// Whether it is a line the change added or took out.
    pub fn is_change(&self) -> bool {
        matches!(self, DiffLine::Added { .. } | DiffLine::Removed { .. })
    }

    fn changed(&self) -> &[String] {
        match self {
            DiffLine::Added { changed, .. } | DiffLine::Removed { changed, .. } => changed,
            _ => &[],
        }
    }
}

/// Something said about a line, shown under it: a review's finding, or a comment of the person's, there.
pub struct DiffNote {
    pub key: SharedString,
    /// The line it is about, from 1: of the new file, or with `old`, of the file as it was, for a line taken out.
    pub line: u32,
    pub old: bool,
    /// Where it goes among the lines given, by its place in them, in place of its line: a comment being written,
    /// under the lines picked.
    pub at: Option<usize>,
    pub node: AnyElement,
}

/// A stretch of the lines picked, by where they are in the lines given, `from` to `to` inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct DiffPick {
    pub from: usize,
    pub to: usize,
}

/// A diff's lines, shared by all who draw them: a clone is the same lines, and comparing them with themselves reads none.
#[derive(Clone, Debug, Default, Eq, Deserialize)]
#[serde(from = "Vec<DiffLine>")]
pub struct DiffLines(Rc<Vec<DiffLine>>);

impl PartialEq for DiffLines {
    fn eq(&self, other: &DiffLines) -> bool {
        Rc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl From<Vec<DiffLine>> for DiffLines {
    fn from(lines: Vec<DiffLine>) -> DiffLines {
        DiffLines(Rc::new(lines))
    }
}

impl FromIterator<DiffLine> for DiffLines {
    fn from_iter<T: IntoIterator<Item = DiffLine>>(lines: T) -> DiffLines {
        lines.into_iter().collect::<Vec<_>>().into()
    }
}

impl Deref for DiffLines {
    type Target = Vec<DiffLine>;

    fn deref(&self) -> &Vec<DiffLine> {
        &self.0
    }
}

/// What a story's JSON gives a diff.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiffProps {
    pub lines: DiffLines,
    /// What changed: usually the file.
    pub label: Option<SharedString>,
    /// The file, whose name says the language its lines are coloured in. Without it, or in a language not coloured,
    /// they show plain.
    pub path: Option<SharedString>,
    /// Show the old line numbers beside the new ones. Off in narrow places, where the new numbers are enough.
    pub old_numbers: bool,
    /// Fold unchanged stretches longer than this many lines on each side of a change into a row that opens them in
    /// place: for a diff of a whole file. Without it, every line shows, hunk headers and all.
    pub fold: Option<usize>,
    /// The lines picked, marked; those beside them kept out of the folds.
    pub picked: Option<DiffPick>,
}

/// Picks the line at `at` among those given, to comment on: with `extend` (Shift held), from the line picked already.
pub type OnPick = Rc<dyn Fn(usize, bool, &mut Window, &mut App)>;

/// A line to show; a folded stretch of unchanged ones, from where it starts in the lines and how many; or where a diff
/// read in hunks skips lines, with the function git names there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Line { at: usize },
    Fold { at: usize, count: usize },
    Gap { at: usize, place: String },
}

impl Row {
    /// Where it is in the diff's lines: the line it shows, the first it folds, or the hunk that marks its gap.
    fn place(&self) -> usize {
        match self {
            Row::Line { at } | Row::Fold { at, .. } | Row::Gap { at, .. } => *at,
        }
    }
}

/// A hunk's header, `@@ -10,6 +10,8 @@ checkout`: where its old lines start, and the function it is in.
fn hunk_of(text: &str) -> (u32, String) {
    static HUNK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^@@ -(\d+)(?:,\d+)? \+\d+(?:,\d+)? @@ ?(.*)$").expect("a hunk's pattern")
    });
    match HUNK.captures(text) {
        Some(found) => (
            found[1].parse().unwrap_or(1),
            found
                .get(2)
                .map(|m| m.as_str().trim().to_owned())
                .unwrap_or_default(),
        ),
        None => (1, String::new()),
    }
}

/// The lines with each long unchanged stretch folded, but for `keep` lines beside a change; a stretch that opens or
/// ends the file keeps only the side that faces a change. A hunk header that opens the whole file goes; one after lines
/// skipped, in a diff too long to read whole, marks the gap.
pub fn folded(
    lines: &[DiffLine],
    keep: usize,
    opened: &BTreeSet<usize>,
    kept: &BTreeSet<usize>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let context = |at: usize| matches!(lines.get(at), Some(DiffLine::Context { .. }));
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        if let DiffLine::Hunk { text } = line {
            let (from, place) = hunk_of(text);
            if i > 0 || from > 1 {
                rows.push(Row::Gap { at: i, place });
            }
            i += 1;
            continue;
        }
        // A changed line, or one a note is about, shows with the lines beside it.
        if !context(i) || kept.contains(&i) {
            rows.push(Row::Line { at: i });
            i += 1;
            continue;
        }
        let mut end = i;
        while context(end) && !kept.contains(&end) {
            end += 1;
        }
        let before = if i == 0
            || lines[..i]
                .iter()
                .all(|one| one.kind() == DiffLineKind::Hunk)
        {
            0
        } else {
            keep
        };
        let after = if end >= lines.len() { 0 } else { keep };
        let hidden = (end - i) as isize - before as isize - after as isize;
        for at in i..end {
            let shown = at < i + before
                || at + after >= end
                || opened.contains(&(i + before))
                || hidden <= 1;
            if shown {
                rows.push(Row::Line { at });
            } else if at == i + before {
                rows.push(Row::Fold {
                    at,
                    count: hidden as usize,
                });
            }
        }
        i = end;
    }
    rows
}

/// Which of the lines a note about the new file's `line` goes under: that line, or where it isn't among them (taken
/// out, or in a stretch a diff read in hunks skips), the last line before it; the first line, with none.
pub fn note_at(lines: &[DiffLine], line: u32, old: bool) -> usize {
    if old {
        // A line taken out goes under itself where it shows; else as the new file's line it was taken out after would.
        if let Some(found) = lines.iter().position(|one| {
            matches!(one, DiffLine::Removed { .. } | DiffLine::Context { .. })
                && one.old() == Some(line)
        }) {
            return found;
        }
    }
    let mut before = None;
    for (at, one) in lines.iter().enumerate() {
        let Some(new) = one.new() else { continue };
        if new == line {
            return at;
        }
        if new < line {
            before = Some(at);
        }
    }
    before.unwrap_or_else(|| {
        lines
            .iter()
            .position(|one| one.kind() != DiffLineKind::Hunk)
            .unwrap_or(0)
    })
}

/// A diff's two sides, each as a file of its own, so what spans lines (a block comment, a template string, JSX)
/// colours as it would in the file: the old side its context and removed lines, the new side its context and added
/// ones, in order, and where each line of the diff is in them (`None` where it isn't).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    pub old: String,
    pub new: String,
    pub old_at: Vec<Option<usize>>,
    pub new_at: Vec<Option<usize>>,
}

pub fn sides_of(lines: &[DiffLine]) -> Sides {
    let mut old: Vec<&str> = Vec::new();
    let mut new: Vec<&str> = Vec::new();
    let mut sides = Sides::default();
    for line in lines {
        let in_old = matches!(line, DiffLine::Context { .. } | DiffLine::Removed { .. });
        let in_new = matches!(line, DiffLine::Context { .. } | DiffLine::Added { .. });
        sides.old_at.push(in_old.then(|| {
            old.push(line.text());
            old.len() - 1
        }));
        sides.new_at.push(in_new.then(|| {
            new.push(line.text());
            new.len() - 1
        }));
    }
    sides.old = old.join("\n");
    sides.new = new.join("\n");
    sides
}

/// Where a line's changed stretches are, a flag for each of its bytes: every occurrence of each; overlapping ones
/// merge.
fn marks_of(text: &str, changed: &[String]) -> Vec<bool> {
    let mut on = vec![false; text.len()];
    for word in changed.iter().filter(|word| !word.is_empty()) {
        let mut from = 0;
        while let Some(found) = text[from..].find(word.as_str()) {
            let start = from + found;
            on[start..start + word.len()].fill(true);
            from = start + word.len();
        }
    }
    on
}

/// A run of a line's stretches, marked as changed or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Painted {
    pub marked: bool,
    pub stretches: Vec<Stretch>,
}

/// A line's text in its inks, where it has them, with its changed stretches marked over them: each stretch cut where a
/// mark starts or ends, so a mark holds whole pieces of them.
pub fn paint(text: &str, runs: Option<&[Run]>, changed: &[String]) -> Vec<Painted> {
    let stretches = stretches_of(text, runs);
    if changed.is_empty() {
        return vec![Painted {
            marked: false,
            stretches,
        }];
    }
    let on = marks_of(text, changed);
    let mut painted: Vec<Painted> = Vec::new();
    let mut at = 0;
    for stretch in stretches {
        let bytes = stretch.text.len();
        let mut from = 0;
        while from < bytes {
            let marked = on[at + from];
            let mut to = from + 1;
            while to < bytes && (on[at + to] == marked || !stretch.text.is_char_boundary(to)) {
                to += 1;
            }
            let piece = Stretch {
                text: stretch.text[from..to].to_owned(),
                style: stretch.style,
            };
            match painted.last_mut() {
                Some(last) if last.marked == marked => last.stretches.push(piece),
                _ => painted.push(Painted {
                    marked,
                    stretches: vec![piece],
                }),
            }
            from = to;
        }
        at += bytes;
    }
    painted
}

/// The width of a `0` in the mono face at `size` px: what `ch` is.
pub(crate) fn mono_ch(size: f32, window: &Window) -> f32 {
    let system = window.text_system();
    let id = system.resolve_font(&gpui_kit::font(althar_kit::fonts::Family::Mono.name()));
    system
        .advance(id, px(size), '0')
        .map(|size| f32::from(size.width))
        .unwrap_or(size * 0.6)
}

/// The file's own lines in their colours, with the changed words inside a line marked more strongly, so the eye lands
/// on what moved.
#[derive(IntoElement)]
pub struct Diff {
    id: ElementId,
    props: DiffProps,
    notes: Vec<DiffNote>,
    on_pick: Option<OnPick>,
    text: DiffText,
    style: StyleRefinement,
    /// Takes the focus when a fold's button goes with its fold, where the diff is in what traps focus.
    focus_back: Option<FocusHandle>,
    /// What scrolls it, for the line a key goes to.
    scroller: Option<ScrollHandle>,
    /// Whether what it is in scrolls it sideways, not itself.
    cut: bool,
    /// Whether its lines come a few at a time as it opens.
    comes: bool,
}

impl Diff {
    pub fn new(id: impl Into<ElementId>, lines: impl Into<DiffLines>) -> Diff {
        Diff::from_props(
            id,
            DiffProps {
                lines: lines.into(),
                ..DiffProps::default()
            },
        )
    }

    pub fn from_props(id: impl Into<ElementId>, props: DiffProps) -> Diff {
        Diff {
            id: id.into(),
            props,
            notes: Vec::new(),
            on_pick: None,
            text: words().kit.thread.diff,
            style: StyleRefinement::default(),
            focus_back: None,
            scroller: None,
            cut: false,
            comes: false,
        }
    }

    pub fn focus_back(mut self, to: FocusHandle) -> Diff {
        self.focus_back = Some(to);
        self
    }

    /// What scrolls it down the page: a line the arrows go to is brought into view in it.
    pub fn scroller(mut self, scroller: ScrollHandle) -> Diff {
        self.scroller = Some(scroller);
        self
    }

    /// Its lines come from the top in as many frames as they take, for one that fills what opens with it: no frame of how that
    /// comes in is held up by all of them. Once there, a scroll draws all it brings at once.
    pub fn comes(mut self) -> Diff {
        self.comes = true;
        self
    }

    /// `overflow: clip`: as wide as its lines, it is scrolled sideways by what it is in, where a note under a line stays.
    pub fn cut(mut self) -> Diff {
        self.cut = true;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Diff {
        self.props.label = Some(label.into());
        self
    }

    pub fn path(mut self, path: impl Into<SharedString>) -> Diff {
        self.props.path = Some(path.into());
        self
    }

    pub fn old_numbers(mut self, on: bool) -> Diff {
        self.props.old_numbers = on;
        self
    }

    pub fn fold(mut self, keep: usize) -> Diff {
        self.props.fold = Some(keep);
        self
    }

    pub fn notes(mut self, notes: Vec<DiffNote>) -> Diff {
        self.notes = notes;
        self
    }

    /// Makes each line's number a button that picks it, to comment on.
    pub fn on_pick(
        mut self,
        on_pick: impl Fn(usize, bool, &mut Window, &mut App) + 'static,
    ) -> Diff {
        self.on_pick = Some(Rc::new(on_pick));
        self
    }

    pub fn picked(mut self, picked: Option<DiffPick>) -> Diff {
        self.props.picked = picked;
        self
    }

    pub fn text(mut self, text: DiffText) -> Diff {
        self.text = text;
        self
    }
}

impl Styled for Diff {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Lines to a strip.
const STRIP: usize = 8;

/// How many strips are drawn in a frame where more wait: as a diff that [`comes`](Diff::comes) opens, and as colours come to
/// lines already drawn.
const AT_ONCE: usize = 2;

/// How high a line is: 1.75em of 11.5 px; a fold is a line and its padding.
const LINE: f32 = 11.5 * 1.75;
const FOLD: f32 = LINE + 6.;

/// What is read of a diff's lines, kept while they, and what folds them, are the same.
struct Read {
    lines: DiffLines,
    fold: Option<usize>,
    opened: BTreeSet<usize>,
    /// The lines kept out of the folds.
    kept: BTreeSet<usize>,
    coloured: bool,
    rows: Vec<Row>,
    /// The lines among them that have a number, in order.
    shown: Vec<usize>,
    /// Its rows by the strip each is in, which goes by where it is in the lines: opening a fold adds its lines to the strips
    /// they are in.
    strips: Vec<StripRows>,
    sides: Option<Sides>,
    /// Each side's text, where it has any.
    old: Option<SharedString>,
    new: Option<SharedString>,
}

/// A strip's rows: how high they are, and how many characters wide.
struct StripRows {
    k: usize,
    rows: Rc<[Row]>,
    height: f32,
    widest: usize,
}

impl Read {
    fn of(
        lines: &DiffLines,
        fold: Option<usize>,
        opened: &BTreeSet<usize>,
        kept: &BTreeSet<usize>,
        coloured: bool,
    ) -> Read {
        let rows: Vec<Row> = match fold {
            None => (0..lines.len()).map(|at| Row::Line { at }).collect(),
            Some(keep) => folded(lines, keep, opened, kept),
        };
        let numbered = |row: &Row| match row {
            Row::Line { at } if lines[*at].kind() != DiffLineKind::Hunk => Some(*at),
            _ => None,
        };
        let wide = |row: &Row| match row {
            Row::Line { at } => width_of(lines[*at].text()),
            _ => 0,
        };
        let strips = (rows.chunk_by(|a, b| a.place() / STRIP == b.place() / STRIP))
            .map(|strip| StripRows {
                k: strip[0].place() / STRIP,
                height: height_of(strip),
                widest: strip.iter().map(wide).max().unwrap_or_default(),
                rows: strip.into(),
            })
            .collect();
        let sides = coloured.then(|| sides_of(lines));
        let side = |which: fn(&Sides) -> &String| {
            let text = which(sides.as_ref()?);
            (!text.is_empty()).then(|| SharedString::from(text.clone()))
        };
        Read {
            lines: lines.clone(),
            fold,
            opened: opened.clone(),
            kept: kept.clone(),
            coloured,
            shown: rows.iter().filter_map(numbered).collect(),
            strips,
            rows,
            old: side(|sides| &sides.old),
            new: side(|sides| &sides.new),
            sides,
        }
    }
}

/// What every line of one diff is drawn with.
struct Drawing {
    focus_back: Option<FocusHandle>,
    id: ElementId,
    read: Rc<Read>,
    old: Option<TokenLines>,
    new: Option<TokenLines>,
    old_numbers: bool,
    /// Read as a number is pressed: its strip may have been drawn long before.
    on_pick: Latest<Option<OnPick>>,
    picks: bool,
    picked: Option<DiffPick>,
    tab_at: Option<usize>,
    focus_at: Entity<Option<usize>>,
    /// The focus of the number in the tab order, whichever line's it is: the arrows move the number, and it keeps the keys.
    tab_focus: FocusHandle,
    /// A key went to that line: it is brought into view once it is laid out.
    went: Rc<Cell<bool>>,
    scroller: Option<ScrollHandle>,
    text: DiffText,
    opened: Entity<BTreeSet<usize>>,
    /// The focus of each fold's button, by where the fold is.
    folds: HashMap<usize, FocusHandle>,
    strips: Rc<Strips>,
}

/// What a diff keeps of its strips from one frame to the next.
#[derive(Default)]
struct Strips {
    /// What was read of the diff's lines as it was last drawn.
    read: RefCell<Option<Rc<Read>>>,
    /// Those drawn, by the first of their rows.
    drawn: RefCell<BTreeSet<usize>>,
    /// Where the diff's top last was in what scrolls it, where that is told, and the top and foot of what shows there.
    seen: Cell<Option<(f32, (f32, f32))>>,
    /// How high each was as it was last drawn, where that isn't by its rows alone.
    heights: RefCell<HashMap<usize, f32>>,
    /// Since when each line has been in the diff, drawn or not: its ink fades in then.
    since: RefCell<HashMap<usize, Instant>>,
    /// How the scene does that, for each that is on its way.
    inking: RefCell<HashMap<usize, Inking>>,
    /// Whether all that show have been drawn, of a diff that [`comes`](Diff::comes).
    came: Cell<bool>,
    /// What each was last drawn from.
    said: RefCell<HashMap<usize, Rc<StripSays>>>,
}

impl Strips {
    /// What the strip `k` is drawn from, `says` by now: as it was last where only its inks are others and no more strips are to
    /// be drawn in this frame for that, which `left` counts down.
    fn says(&self, k: usize, says: StripSays, left: &mut usize) -> (Rc<StripSays>, bool) {
        let mut said = self.said.borrow_mut();
        if let Some(was) = said.get(&k) {
            if **was == says {
                return (was.clone(), false);
            }
            if was.inks != says.inks && was.same_but_the_inks(&says) {
                if *left == 0 {
                    return (was.clone(), true);
                }
                *left -= 1;
            }
        }
        let says = Rc::new(says);
        said.insert(k, says.clone());
        (says, false)
    }

    /// Of those `near`, the ones that are drawn, and so many more.
    fn with_more(&self, near: &BTreeSet<usize>) -> BTreeSet<usize> {
        let drawn = self.drawn.borrow();
        let more = near.difference(&drawn).take(AT_ONCE);
        near.intersection(&drawn).chain(more).copied().collect()
    }
}

/// All that a strip's rows are drawn from.
#[derive(Clone, PartialEq)]
struct StripSays {
    rows: Vec<Row>,
    lines: Vec<DiffLine>,
    inks: Vec<Option<Vec<Run>>>,
    old_numbers: bool,
    picks: bool,
    picked: Vec<bool>,
    /// The line in it whose number is in the tab order, and whether a key just went there.
    tab_at: Option<(usize, bool)>,
}

impl StripSays {
    fn same_but_the_inks(&self, other: &StripSays) -> bool {
        self.rows == other.rows
            && self.lines == other.lines
            && self.old_numbers == other.old_numbers
            && self.picks == other.picks
            && self.picked == other.picked
            && self.tab_at == other.tab_at
    }
}

impl Drawing {
    /// A line's runs, where it has any: from its side's colours, none for a hunk's header.
    fn runs(&self, at: usize) -> Option<&[Run]> {
        let sides = self.read.sides.as_ref()?;
        match &self.read.lines[at] {
            DiffLine::Hunk { .. } => None,
            DiffLine::Removed { .. } => self.old.as_ref()?.get(sides.old_at[at]?),
            _ => self.new.as_ref()?.get(sides.new_at[at]?),
        }
    }

    /// Brings the line a key went to into view, once it is laid out: to the nearest edge where a part of it shows, else to the
    /// middle, as Chromium does what it focuses.
    fn shown_in_view(&self, tabbed: bool) -> Option<impl IntoElement + use<>> {
        let scroller = self
            .scroller
            .clone()
            .filter(|_| tabbed && self.went.get())?;
        self.went.set(false);
        Some(
            canvas(
                move |line, window, _| {
                    let view = scroller.bounds();
                    let block = match line.bottom() <= view.top() || line.top() >= view.bottom() {
                        true => Block::Center,
                        false => Block::Nearest,
                    };
                    reveal_in_scroller(&scroller, line, block);
                    window.refresh();
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }

    fn line(&self, at: usize, window: &mut Window, cx: &mut App) -> El {
        let line = &self.read.lines[at];
        let (sign, said, class) = match line {
            DiffLine::Added { .. } => ("+", Some(self.text.added), Some("add")),
            DiffLine::Removed { .. } => ("-", Some(self.text.removed), Some("del")),
            DiffLine::Hunk { .. } => ("", None, Some("hunk")),
            DiffLine::Context { .. } => ("", None, None),
        };
        let picked = self.picked.is_some_and(|p| at >= p.from && at <= p.to);
        let number_cell = |n: Option<u32>| {
            let cell = el(&STYLES, "n").tag("span");
            match n {
                Some(n) => cell.text(n.to_string()),
                None => cell,
            }
        };
        // a removed line has no new number; in the one-column form it shows its old one
        let numbers: Vec<El> = if self.old_numbers {
            vec![number_cell(line.old()), number_cell(line.new())]
        } else {
            vec![number_cell(line.new().or(line.old()))]
        };
        let mut row = el(&STYLES, "line");
        if let Some(class) = class {
            row = row.class(&STYLES, class);
        }
        if picked {
            row = row.class(&STYLES, "picked").attr("data-picked", "true");
        }
        let number = line.new().or(line.old());
        row = match number.filter(|_| self.picks) {
            Some(number) => {
                let name = self.text.pick(f64::from(number), line.new().is_none());
                let id = ElementId::NamedInteger("pick".into(), at as u64);
                let on_pick = self.on_pick.clone();
                let (focus_at, tab_focus) = (self.focus_at.clone(), self.tab_focus.clone());
                let tabbed = self.tab_at == Some(at);
                // Given the focus with no press or key of its own (a screen reader's, a script's), it is the one in the
                // tab order from then on, where the arrows go on from.
                if !tabbed && focus_handle(&id, window, cx).is_focused(window) {
                    let (focus_at, tab_focus) = (focus_at.clone(), tab_focus.clone());
                    window.defer(cx, move |window, cx| {
                        focus_at.update(cx, |focus_at, _| *focus_at = Some(at));
                        tab_focus.focus(window, cx);
                        window.refresh();
                    });
                }
                let (host, pointer) = Pressable {
                    pressed: Some(picked),
                    focus: tabbed.then(|| tab_focus.clone()),
                    tab_index: Some(if tabbed { 0 } else { -1 }),
                    on_click: Some(Rc::new(move |event, window, cx| {
                        focus_at.update(cx, |focus_at, _| *focus_at = Some(at));
                        tab_focus.focus(window, cx);
                        if let Some(on_pick) = on_pick.get() {
                            on_pick(at, event.modifiers().shift, window, cx);
                        }
                    })),
                    ..Pressable::new(
                        id.clone(),
                        name.into(),
                        forced::take(Kind::new("button").attr("data-at", "")),
                    )
                }
                .build(window, cx);
                row.child(
                    el(&STYLES, "pick")
                        .tag("button")
                        .attr("data-at", at.to_string())
                        .id(id)
                        .pointer(pointer)
                        .on(host)
                        .observed()
                        .children(numbers)
                        .children(
                            self.shown_in_view(tabbed)
                                .map(|shown| El::new().element(shown)),
                        ),
                )
            }
            None => row.children(numbers),
        };
        // Each span with a style of its own (a coloured word, the sign's `<VisuallyHidden>`) fades its ink in from the
        // line's over `--base` once it is there: `.line span[style]`. Worked out here, once for a line, so a word keeps
        // nothing of its own.
        let now = althar_kit::motion::now(cx);
        let since = *self.strips.since.borrow_mut().entry(at).or_insert(now);
        let elapsed = now.saturating_duration_since(since);
        let eases = elapsed < tokens::BASE && !althar_kit::motion::reduced_motion(cx);
        let mut all = self.strips.inking.borrow_mut();
        let inking = match eases {
            true => Some(all.entry(at).or_insert_with(|| {
                let theme = althar_kit::ActiveTheme::theme(cx).tokens;
                let from = althar_kit::theme::colour(match line {
                    DiffLine::Added { .. } => theme.add_ink,
                    DiffLine::Removed { .. } => theme.del_ink,
                    _ => theme.t_2,
                });
                let oklab = said.is_some();
                Inking::new(tokens::BASE, since, move |own, passed| {
                    css::mix_inks(from, own, tokens::EASE.sample(passed), oklab)
                })
            })),
            false => {
                all.remove(&at);
                None
            }
        };
        let inking = inking.filter(|inking| inking.moves()).cloned();
        drop(all);
        let progress = match eases && inking.is_none() {
            false => 1.,
            true => {
                window.request_animation_frame();
                tokens::EASE.sample(elapsed.as_secs_f32() / tokens::BASE.as_secs_f32())
            }
        };
        let mut sign_cell = el(&STYLES, "sign").tag("span").text(sign);
        if let Some(said) = said {
            let theme = althar_kit::ActiveTheme::theme(cx).tokens;
            let (from, to) = match line {
                DiffLine::Removed { .. } => (theme.del_ink, theme.del_sign),
                _ => (theme.add_ink, theme.add_sign),
            };
            let mix = |from: f32, to: f32| from + (to - from) * progress;
            let ink = althar_kit::theme::colour(tokens::Rgba {
                r: mix(from.r, to.r),
                g: mix(from.g, to.g),
                b: mix(from.b, to.b),
                ..to
            });
            let said = althar_kit::observe::styled_part(
                VisuallyHidden::new(format!(" {said}")).into_any_element(),
                "sign span",
                Some(at as u64),
                None,
                Some(ink),
                None,
                // Its ink eases as the line's does, whatever the frame.
                althar_kit::observe::Moves {
                    ran: true,
                    ..Default::default()
                },
            );
            // Out of the line, it stands where the sign ends, as the page leaves it.
            sign_cell = sign_cell.style("position", "relative").child(
                El::new()
                    .tag("span")
                    .style("position", "absolute")
                    .style("left", "1ch")
                    .style("top", "0")
                    .element(said),
            );
        }
        // On a changed line the inks are the theme's mixes, which ease in Oklab, as Chromium eases them.
        let space = match said.is_some() {
            true => "oklab",
            false => "srgb",
        };
        let faded = |ink: &str| match progress < 1. {
            true => format!(
                "color-mix(in {space}, {ink} {}%, var(--ink))",
                progress * 100.
            ),
            false => ink.to_owned(),
        };
        // Named, so that they are the same words to what is selected as their ink comes in, drawn apart for that, and once it has.
        let named = std::sync::Arc::new(self.id.clone());
        let mut words =
            (El::new().tag("span")).id(ElementId::NamedChild(named, format!("words-{at}").into()));
        // No line has as many words as this leaves it.
        let mut next = (at as u64) << 32;
        for run in paint(line.text(), self.runs(at), line.changed()) {
            let mut inked = |parent| {
                inked_as(
                    parent,
                    &run.stretches,
                    faded,
                    Some(("line span", &mut next)),
                )
            };
            words = match run.marked {
                true => words.child(inked(El::new().tag("mark"))),
                false => inked(words),
            };
        }
        let row = row.child(sign_cell);
        match inking {
            Some(inking) => row.element(inking.draw(words)),
            None => row.child(words),
        }
    }

    /// Rows of a diff: its lines, in their colours where they have them, with the notes under them; its folds and its
    /// gaps.
    fn rows(
        &self,
        rows: &[Row],
        under: &mut BTreeMap<usize, Vec<AnyElement>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<El> {
        let mut out = Vec::new();
        for row in rows {
            match row {
                Row::Gap { place, .. } => {
                    let mut gap = el(&STYLES, "line hunk").child(el(&STYLES, "n").tag("span"));
                    if self.old_numbers {
                        gap = gap.child(el(&STYLES, "n").tag("span"));
                    }
                    out.push(
                        gap.child(el(&STYLES, "sign").tag("span").text("⋯"))
                            .child(El::new().tag("span").text(place.clone())),
                    );
                }
                Row::Fold { at, count } => {
                    let words: SharedString = self.text.unchanged(*count as f64).into();
                    let id = ElementId::NamedChild(
                        std::sync::Arc::new(self.id.clone()),
                        format!("fold-{at}").into(),
                    );
                    let opened = self.opened.clone();
                    let focus_back = self.focus_back.clone();
                    let at = *at;
                    let (host, pointer) = Pressable {
                        on_click: Some(Rc::new(move |_, window, cx| {
                            opened.update(cx, |opened, _| {
                                opened.insert(at);
                            });
                            if let Some(to) = &focus_back {
                                to.focus(window, cx);
                            }
                            window.refresh();
                        })),
                        focus: self.folds.get(&at).cloned(),
                        ..Pressable::new(
                            id.clone(),
                            words.clone(),
                            forced::take(Kind::new("button")),
                        )
                    }
                    .build(window, cx);
                    out.push(
                        el(&STYLES, "fold")
                            .tag("button")
                            .id(id)
                            .pointer(pointer)
                            .on(host)
                            .observed()
                            .text(words),
                    );
                }
                Row::Line { at } => {
                    out.push(self.line(*at, window, cx));
                    for node in under.remove(at).unwrap_or_default() {
                        out.push(el(&STYLES, "under").element(node));
                    }
                }
            }
        }
        out
    }

    /// What the strip of `rows` is drawn from.
    fn says(&self, rows: &[Row]) -> StripSays {
        let lines = || {
            rows.iter().filter_map(|row| match row {
                Row::Line { at } => Some(*at),
                _ => None,
            })
        };
        StripSays {
            rows: rows.to_vec(),
            lines: lines().map(|at| self.read.lines[at].clone()).collect(),
            inks: lines()
                .map(|at| self.runs(at).map(<[Run]>::to_vec))
                .collect(),
            old_numbers: self.old_numbers,
            picks: self.picks,
            picked: lines()
                .map(|at| self.picked.is_some_and(|p| at >= p.from && at <= p.to))
                .collect(),
            tab_at: (self.tab_at.filter(|tab| lines().any(|at| at == *tab)))
                .map(|at| (at, self.went.get())),
        }
    }

    /// The strip of `rows`, and the notes under its lines. Its height is noted, for the strips after it to be found by.
    fn strip(
        &self,
        first: usize,
        rows: &[Row],
        under: &mut BTreeMap<usize, Vec<AnyElement>>,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let strips = self.strips.clone();
        el(&STYLES, "chunk")
            .children(self.rows(rows, under, window, cx))
            .element(
                canvas_again(
                    move |bounds, _, _| {
                        let height = f32::from(bounds.size.height);
                        strips.heights.borrow_mut().insert(first, height);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }
}

/// The room over a diff's first row and under its last (`.diff`'s padding), and how round its corners are.
const PAD: f32 = 4.;
const ROUND: f32 = 8.;

/// The corners of its diff a strip comes to, by the room there is there between them.
#[derive(Clone, Copy, PartialEq)]
struct Corners {
    top: Option<f32>,
    foot: Option<f32>,
}

impl Corners {
    /// `strip` over that room, cut by the corners.
    fn cut(self, strip: El) -> El {
        if self.top.is_none() && self.foot.is_none() {
            return strip;
        }
        let of = |room: Option<f32>| (room.unwrap_or(0.), room.map_or(0., |_| ROUND));
        let ((over, top), (under, foot)) = (of(self.top), of(self.foot));
        strip
            .style("margin", format!("{}px 0 {}px", -over, -under))
            .style("padding", format!("{over}px 0 {under}px"))
            .style(
                "border-radius",
                format!("{top}px {top}px {foot}px {foot}px"),
            )
            .style("overflow", "clip")
    }
}

/// How high a strip's rows are, where nothing is under them.
fn height_of(rows: &[Row]) -> f32 {
    rows.iter()
        .map(|row| match row {
            Row::Fold { .. } => FOLD,
            Row::Line { .. } | Row::Gap { .. } => LINE,
        })
        .sum()
}

/// Which strips, of those that stand at `places` (each by its number, from its top to its foot), show in a view from `top`
/// to `foot`; and with `stretch`, those of the same stretch of so many strips as one that shows.
fn near(
    places: &[(usize, f32, f32)],
    (top, foot): (f32, f32),
    stretch: Option<usize>,
) -> BTreeSet<usize> {
    let shown: BTreeSet<usize> = (places.iter())
        .filter(|(_, from, to)| *from < foot && *to > top)
        .map(|(k, ..)| *k)
        .collect();
    let Some(strips) = stretch else {
        return shown;
    };
    let stretches: BTreeSet<usize> = shown.iter().map(|k| k / strips).collect();
    (places.iter())
        .map(|(k, ..)| *k)
        .filter(|k| stretches.contains(&(k / strips)))
        .collect()
}

/// How many strips of a diff of `rows` are drawn together: each alone, as one that moves is drawn again. Where something
/// reads the page whole, the web's chunk of them, or all of a diff the web doesn't part, their folds' buttons with them;
/// not more, as every row drawn then is said again in each frame.
fn stretch(rows: usize, window: &Window) -> Option<usize> {
    match (window.is_read_whole(), rows > CHUNK) {
        (false, _) => None,
        (true, true) => Some(CHUNK / STRIP),
        (true, false) => Some(usize::MAX),
    }
}

impl RenderOnce for Diff {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Diff {
            id,
            props,
            notes,
            on_pick,
            text,
            mut style,
            focus_back,
            scroller,
            cut,
            comes,
        } = self;
        let lines = &props.lines;
        let opened = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), "opened".into()),
            cx,
            |_, _| BTreeSet::<usize>::new(),
        );
        // The line number in the tab order, where lines can be picked: the last one picked, else the first line.
        let focus_at = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), "focus".into()),
            cx,
            |_, _| None::<usize>,
        );
        let child = |what: &str| {
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.to_owned().into())
        };
        let tab_focus = focus_handle(&child("tabbed"), window, cx);
        let went = window
            .use_keyed_state(child("went"), cx, |_, _| Rc::new(Cell::new(false)))
            .read(cx)
            .clone();
        // The notes by the line they go under, in the order given.
        let mut under: BTreeMap<usize, Vec<AnyElement>> = BTreeMap::new();
        for note in notes {
            let at = note
                .at
                .unwrap_or_else(|| note_at(lines, note.line, note.old));
            under.entry(at).or_default().push(note.node);
        }
        let mut kept: BTreeSet<usize> = under.keys().copied().collect();
        if let Some(picked) = props.picked {
            kept.extend(picked.from..=picked.to);
        }
        let strips = window
            .use_keyed_state(child("strips"), cx, |_, _| Rc::new(Strips::default()))
            .read(cx)
            .clone();
        let coloured = props.path.is_some();
        let read = {
            let opened = opened.read(cx);
            let was = strips.read.borrow().clone();
            let same = was.clone().filter(|read| {
                read.fold == props.fold
                    && read.coloured == coloured
                    && read.opened == *opened
                    && read.kept == kept
                    && read.lines == *lines
            });
            same.unwrap_or_else(|| {
                let read = Rc::new(Read::of(lines, props.fold, opened, &kept, coloured));
                let now = althar_kit::motion::now(cx);
                let mut since = strips.since.borrow_mut();
                for row in &read.rows {
                    if let Row::Line { at } = row {
                        since.entry(*at).or_insert(now);
                    }
                }
                *strips.read.borrow_mut() = Some(read.clone());
                read
            })
        };
        let (rows, shown) = (&read.rows, &read.shown);
        // Of the lines shown, the one whose number is in the tab order: the last gone to, else the last picked, else
        // the first.
        let tab_at = [*focus_at.read(cx), props.picked.map(|p| p.to)]
            .into_iter()
            .flatten()
            .find(|at| shown.binary_search(at).is_ok())
            .or(shown.first().copied());
        // The arrows go from number to number, and with Shift take the lines with them: nothing picked yet, from the line
        // left. The view's own arrows, which go through the files, aren't heard while a number has the keys.
        let on_key = on_pick.clone().map(|on_pick| {
            let (tab_focus, focus_at, went) = (tab_focus.clone(), focus_at.clone(), went.clone());
            let (read, picked) = (read.clone(), props.picked.is_some());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let forward = match event.keystroke.key.as_str() {
                    "down" => true,
                    "up" => false,
                    _ => return,
                };
                let Some(at) = tab_at.filter(|_| tab_focus.is_focused(window)) else {
                    return;
                };
                window.prevent_default();
                cx.stop_propagation();
                let shown = &read.shown;
                let place = shown.binary_search(&at).ok();
                let next =
                    place.and_then(|place| place.checked_add_signed(if forward { 1 } else { -1 }));
                let Some(to) = next.and_then(|next| shown.get(next)).copied() else {
                    return;
                };
                focus_at.update(cx, |focus_at, _| *focus_at = Some(to));
                went.set(true);
                if event.keystroke.modifiers.shift {
                    if !picked {
                        on_pick(at, false, window, cx);
                    }
                    on_pick(to, true, window, cx);
                }
                window.refresh();
            }
        });
        let path = props.path.clone().unwrap_or_default();
        let old = tokens(child("old"), read.old.as_ref(), &path, window, cx);
        let new = tokens(child("new"), read.new.as_ref(), &path, window, cx);
        // Whether any of its words has a syntax ink yet, which the end-to-end specs' driver reads (`data-inked`).
        let inked = [&old, &new]
            .into_iter()
            .flatten()
            .any(|lines| lines.iter().flatten().any(|run| run.style.ink.is_some()));
        let on_pick_now = Latest::of(child("on-pick"), on_pick.clone(), window, cx);
        let folds: HashMap<usize, FocusHandle> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Fold { at, .. } => {
                    let id = child(&format!("fold-focus-{at}"));
                    Some((*at, focus_handle(&id, window, cx)))
                }
                _ => None,
            })
            .collect();
        let drawing = Rc::new(Drawing {
            id: id.clone(),
            focus_back,
            read: read.clone(),
            old,
            new,
            old_numbers: props.old_numbers,
            on_pick: on_pick_now,
            picks: on_pick.is_some(),
            picked: props.picked,
            tab_at,
            focus_at,
            tab_focus: tab_focus.clone(),
            went,
            scroller,
            text,
            opened,
            folds: folds.clone(),
            strips: strips.clone(),
        });
        // Its round corners cut the strips that come to them alone, each as high as the diff there. Cut by the diff itself, as
        // it is where what scrolls it sideways is itself, every strip would be cut by something else as it scrolls, and drawn
        // again.
        let count = rows.len();
        let stripped = count > STRIP * 2;
        if cut && stripped {
            style.overflow = Default::default();
        }
        let label: SharedString = props.label.clone().unwrap_or_else(|| text.changes.into());
        let mut root = el(&STYLES, "diff")
            .when(props.old_numbers, |root| root.class(&STYLES, "both"))
            .attr("data-diff", "")
            .when(inked, |root| root.attr("data-inked", ""))
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .role(Role::Group)
                .aria_label(label)
                .when(!cut, |root| root.overflow_x_scroll())
                .when_some(on_key, |root, on_key| root.on_key_down(on_key)))
            .observed()
            .refine(&style);
        if !stripped {
            return root
                .when(cut, |root| root.style("overflow", "clip"))
                .children(drawing.rows(rows, &mut under, window, cx));
        }
        root = root.when(cut, |root| root.style("overflow", "visible"));
        let ruled = matches!(rows.first(), Some(Row::Gap { .. }))
            || matches!(rows.first(), Some(Row::Line { at }) if drawing.read.lines[*at].kind() == DiffLineKind::Hunk);
        let (opens, ends) = (rows.first().cloned(), rows.last().cloned());
        let corners = move |rows: &[Row]| Corners {
            top: (cut && rows.first() == opens.as_ref()).then_some(if ruled { 0. } else { PAD }),
            foot: (cut && rows.last() == ends.as_ref()).then_some(PAD),
        };
        let selecting = selection::begun(cx);
        let keyed = tab_focus.is_focused(window);
        let mut top = 0.;
        let mut places = Vec::new();
        let mut stay = BTreeSet::new();
        let first_drawn = strips.drawn.borrow().is_empty();
        let at_once = window.is_read_whole() || selection::copying_all(cx);
        let comes = comes && !at_once;
        let (mut inked_yet, mut more_inks) = (if at_once { usize::MAX } else { AT_ONCE }, false);
        for StripRows {
            k, rows, height, ..
        } in &read.strips
        {
            let noted = rows
                .iter()
                .any(|row| matches!(row, Row::Line { at } if under.contains_key(at)));
            // Where the keys are, wherever that is: for the line a key goes to, to take them.
            let gone_to = rows.iter().any(|row| match row {
                Row::Line { at } => keyed && Some(*at) == tab_at,
                Row::Fold { at, .. } => folds.get(at).is_some_and(|fold| fold.is_focused(window)),
                Row::Gap { .. } => false,
            });
            if noted || gone_to || (selecting && strips.drawn.borrow().contains(k)) {
                stay.insert(*k);
            }
            let height = match noted {
                true => (strips.heights.borrow().get(k).copied()).unwrap_or_else(|| height + 48.),
                false => *height,
            };
            places.push((*k, top, top + height));
            top += height;
        }
        // Where it is to be drawn, as far as what scrolls it says: a scroll draws what it brings in with it. One that opens
        // on screen is drawn from its first frame.
        let shows = match (&drawing.scroller, strips.seen.get()) {
            // Copied whole, all of it is read.
            _ if selection::copying_all(cx) => Some((0., f32::MAX)),
            (Some(scroller), Some((at, view))) => {
                let at = at + f32::from(scroller.offset().y);
                Some((view.0 - at, view.1 - at))
            }
            _ if first_drawn => Some((0., f32::from(window.viewport_size().height))),
            _ => None,
        };
        if let Some(shows) = shows {
            let near_it = near(&places, shows, stretch(count, window));
            if !comes || strips.came.get() {
                *strips.drawn.borrow_mut() = near_it;
            } else if first_drawn {
                let first = strips.with_more(&near_it);
                *strips.drawn.borrow_mut() = first;
            }
        }
        strips.drawn.borrow_mut().extend(&stay);
        // The room of the strips away from the screen, those beside each other as one: how high, and how many characters wide.
        let mut away = (0., 0);
        let old_numbers = props.old_numbers;
        let room = move |away: &mut (f32, usize), window: &Window| {
            let (height, widest) = std::mem::take(away);
            // With its numbers and sign.
            let gutter = if old_numbers { 102. } else { 60. };
            let width = widest as f32 * mono_ch(11.5, window) + gutter;
            (height > 0.).then(|| {
                el(&STYLES, "chunk")
                    .style("height", format!("{height}px"))
                    .style("width", format!("{width}px"))
            })
        };
        for (strip, (_, from, to)) in read.strips.iter().zip(&places) {
            let (k, rows) = (strip.k, &strip.rows);
            let noted = rows
                .iter()
                .any(|row| matches!(row, Row::Line { at } if under.contains_key(at)));
            let drawn = strips.drawn.borrow().contains(&k);
            let corners = corners(rows);
            if noted {
                root = root.children(room(&mut away, window));
                let strip = drawing.strip(k, rows, &mut under, window, cx);
                root = root.child(corners.cut(strip));
                continue;
            }
            if !drawn {
                // As wide as its longest line, so the lines' width is right before it is drawn.
                away.0 += to - from;
                away.1 = strip.widest.max(away.1);
                continue;
            }
            root = root.children(room(&mut away, window));
            let (says, waits) = strips.says(k, drawing.says(rows), &mut inked_yet);
            more_inks |= waits;
            let says = (says, corners);
            let (drawing, rows) = (drawing.clone(), rows.clone());
            root = root.element_apart(
                css::kept(("strip", k), says, move |window, cx| {
                    corners.cut(drawing.strip(k, &rows, &mut BTreeMap::new(), window, cx))
                })
                // As the diff scrolls it is put where it comes to be, not drawn again there in every frame.
                .travels(true),
            );
        }
        root = root.children(room(&mut away, window));
        if more_inks {
            window.request_animation_frame();
        }
        let drawn = strips.drawn.borrow();
        strips.said.borrow_mut().retain(|k, _| drawn.contains(k));
        drop(drawn);
        let scroller = drawing.scroller.clone();
        root = root.element(
            canvas_again(
                move |diff, window, _| {
                    let at = f32::from(diff.top());
                    let mask = window.content_mask().bounds;
                    let view = (f32::from(mask.top()), f32::from(mask.bottom()));
                    let scrolled =
                        (scroller.as_ref()).map(|scroller| f32::from(scroller.offset().y));
                    strips
                        .seen
                        .set(scrolled.map(|scrolled| (at - scrolled, view)));
                    let shows = (view.0 - at, view.1 - at);
                    let drawn = strips.drawn.borrow().clone();
                    // What shows and wasn't drawn is drawn before this frame is; what is only near, in the next.
                    let near_it = near(&places, shows, stretch(count, window));
                    if near_it.is_subset(&drawn) {
                        strips.came.set(true);
                        return;
                    }
                    if comes && !strips.came.get() {
                        let more = strips.with_more(&near_it);
                        *strips.drawn.borrow_mut() = more;
                        return window.request_animation_frame();
                    }
                    *strips.drawn.borrow_mut() = near_it;
                    match near(&places, shows, None).is_subset(&drawn) {
                        true => window.request_animation_frame(),
                        false => window.refresh_before_shown(),
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(old: u32, new: u32) -> DiffLine {
        DiffLine::Context {
            old,
            new,
            text: format!("line {new}"),
        }
    }

    fn added(new: u32) -> DiffLine {
        DiffLine::Added {
            new,
            text: format!("added {new}"),
            changed: Vec::new(),
        }
    }

    fn removed(old: u32) -> DiffLine {
        DiffLine::Removed {
            old,
            text: format!("removed {old}"),
            changed: Vec::new(),
        }
    }

    #[test]
    fn says_it_is_inked_once_its_words_have_syntax_colours() {
        use crate::harness::{after, app, nodes, open};
        use gpui_kit::IntoElement as _;
        let mut app = app();
        let lines = vec![DiffLine::Added {
            new: 1,
            text: "export const limit = 20".into(),
            changed: Vec::new(),
        }];
        let cx = open(&mut app, move |_, _| {
            Diff::new("diff", lines.clone())
                .path("limits.ts")
                .into_any_element()
        });
        for _ in 0..10 {
            after(std::time::Duration::from_millis(200), cx);
        }
        let inked = nodes(cx).into_iter().any(|node| {
            node.said.is_some_and(|said| {
                said.attrs
                    .iter()
                    .any(|(name, _)| name.as_ref() == "data-inked")
            })
        });
        assert!(inked);
    }

    /// The scene eases its words' colours in, with none of its lines drawn again for that.
    #[test]
    fn its_colours_come_in_with_nothing_drawn_again() {
        use crate::harness::{app, open};
        use gpui_kit::{IntoElement as _, VisualTestContext};
        let mut app = app();
        let lines: Vec<DiffLine> = (1..30)
            .map(|new| DiffLine::Added {
                new,
                text: format!("export const limit{new} = 20"),
                changed: Vec::new(),
            })
            .collect();
        let cx = open(&mut app, move |_, _| {
            Diff::new("diff", lines.clone())
                .path("limits.ts")
                .into_any_element()
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let drawn = |cx: &mut VisualTestContext| cx.update(|window, _| window.kept_counts().0);
        let before = drawn(cx);
        for _ in 0..8 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(16));
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        // The colours themselves come in that time, once for each strip.
        let anew = drawn(cx) - before;
        assert!(anew <= 6, "{anew} parts drawn anew");
    }

    /// One that fills what opens with it comes from its top, and its colours with it: no frame draws more than a few strips, and
    /// all that show are there within a few.
    #[test]
    fn one_that_comes_draws_a_few_of_its_strips_in_a_frame() {
        use crate::harness::app;
        use gpui_kit::{AppContext as _, ParentElement as _};
        type Counts = Rc<RefCell<Vec<usize>>>;
        struct Page(Vec<DiffLine>, ScrollHandle, Counts);
        impl gpui_kit::Render for Page {
            fn render(
                &mut self,
                window: &mut Window,
                _: &mut gpui_kit::Context<Page>,
            ) -> impl IntoElement {
                self.2.borrow_mut().push(window.kept_counts().0);
                let diff = Diff::new("diff", self.0.clone())
                    .path("limits.ts")
                    .scroller(self.1.clone())
                    .comes();
                let page = gpui_kit::div().id("page").size_full();
                page.overflow_y_scroll().track_scroll(&self.1).child(diff)
            }
        }
        let mut app = app();
        let lines: Vec<DiffLine> = (1..400)
            .map(|new| DiffLine::Added {
                new,
                text: format!("export const limit{new} = 20"),
                changed: Vec::new(),
            })
            .collect();
        // How many strips were drawn by the time the page was each time it was.
        let counts = Counts::default();
        let drawn = counts.clone();
        let (_, cx) = app.add_window_view(|_, _| Page(lines, ScrollHandle::new(), drawn));
        let shown = cx.update(|window, _| f32::from(window.viewport_size().height));
        let shown = (shown / (STRIP as f32 * LINE)).ceil() as usize;
        for _ in 0..40 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(16));
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        let counts = counts.borrow();
        let each: Vec<usize> = counts.windows(2).map(|two| two[1] - two[0]).collect();
        let most = each.iter().max().copied().unwrap_or_default();
        assert!((1..=2 * AT_ONCE).contains(&most), "{each:?} of {shown}");
        // Each as it comes, in its colours, and once those are in.
        assert!(
            each.iter().sum::<usize>() >= 2 * shown,
            "{each:?} of {shown}"
        );
        assert!(
            each.iter().rev().take(4).all(|drawn| *drawn == 0),
            "{each:?}"
        );
    }

    /// A line's words are drawn apart while their ink comes in, and as the line's once it has: they are the same to what is selected
    /// in the view, which else has all it holds drawn again to know where they go.
    #[test]
    fn a_lines_words_are_the_same_once_their_ink_has_come_in() {
        use crate::harness::app;
        use althar_kit::text::selection::{Selection, selectable};
        use gpui_kit::{AppContext as _, VisualTestContext};
        use std::{cell::Cell, rc::Rc};
        struct Picks(gpui_kit::Entity<Selection>, Vec<DiffLine>);
        impl gpui_kit::Render for Picks {
            fn render(
                &mut self,
                _: &mut Window,
                _: &mut gpui_kit::Context<Picks>,
            ) -> impl IntoElement {
                selectable(&self.0, Diff::new("diff", self.1.clone()).path("limits.ts"))
            }
        }
        let mut app = app();
        let lines: Vec<DiffLine> = (1..120)
            .map(|new| DiffLine::Added {
                new,
                text: format!("export const limit{new} = 20"),
                changed: Vec::new(),
            })
            .collect();
        // Kept, as a screen is: what comes in is drawn alone.
        struct Screen(gpui_kit::Entity<Picks>);
        impl gpui_kit::Render for Screen {
            fn render(
                &mut self,
                _: &mut Window,
                _: &mut gpui_kit::Context<Screen>,
            ) -> impl IntoElement {
                self.0.clone().kept()
            }
        }
        let (screen, cx) = app.add_window_view(|_, cx| {
            Screen(cx.new(|cx| Picks(cx.new(|_| Selection::new()), lines)))
        });
        let view = screen.read_with(cx, |screen, _| screen.0.clone());
        let told = Rc::new(Cell::new(0));
        let counts = told.clone();
        let selection = view.read_with(cx, |view, _| view.0.clone());
        cx.update(|_, cx| {
            cx.observe(&selection, move |_, _| counts.set(counts.get() + 1))
                .detach();
        });
        let strips = |cx: &mut VisualTestContext| cx.update(|window, _| window.kept_counts().0);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let before = strips(cx);
        for _ in 0..30 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(16));
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        assert!(strips(cx) > before, "drawn again as their ink has come in");
        assert_eq!(told.get(), 0);
    }

    #[test]
    fn reads_a_line_as_the_web_writes_it() {
        let line: DiffLine =
            serde_json::from_str(r#"{ "kind": "added", "new": 3, "text": "a", "changed": ["a"] }"#)
                .unwrap();
        assert_eq!(
            line,
            DiffLine::Added {
                new: 3,
                text: "a".into(),
                changed: vec!["a".into()]
            }
        );
    }

    #[test]
    fn folds_a_long_unchanged_stretch_keeping_lines_beside_the_change() {
        let mut lines: Vec<DiffLine> = (1..=10).map(|n| context(n, n)).collect();
        lines.push(added(11));
        lines.extend((12..=21).map(|n| context(n - 1, n)));
        let rows = folded(&lines, 3, &BTreeSet::new(), &BTreeSet::new());
        // the stretch that opens the file keeps only the side facing the change
        assert_eq!(rows[0], Row::Fold { at: 0, count: 7 });
        assert_eq!(rows[1], Row::Line { at: 7 });
        assert!(rows.contains(&Row::Line { at: 10 }));
        assert_eq!(rows.last(), Some(&Row::Fold { at: 14, count: 7 }));
        // opened, a fold shows its lines
        let opened = BTreeSet::from([0]);
        let rows = folded(&lines, 3, &opened, &BTreeSet::new());
        assert_eq!(rows[0], Row::Line { at: 0 });
    }

    #[test]
    fn a_fold_of_one_line_shows_it() {
        let mut lines = vec![added(1)];
        lines.extend((2..=8).map(|n| context(n, n)));
        lines.push(added(9));
        let rows = folded(&lines, 3, &BTreeSet::new(), &BTreeSet::new());
        assert!(rows.iter().all(|row| matches!(row, Row::Line { .. })));
    }

    #[test]
    fn a_hunk_after_skipped_lines_marks_the_gap() {
        let lines = vec![
            DiffLine::Hunk {
                text: "@@ -10,6 +10,8 @@ checkout".into(),
            },
            context(10, 10),
        ];
        let rows = folded(&lines, 3, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!(
            rows[0],
            Row::Gap {
                at: 0,
                place: "checkout".into()
            }
        );
        let lines = vec![
            DiffLine::Hunk {
                text: "@@ -1,6 +1,8 @@".into(),
            },
            context(1, 1),
        ];
        let rows = folded(&lines, 3, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!(rows, vec![Row::Line { at: 1 }]);
    }

    #[test]
    fn places_a_note_under_its_line_or_the_one_before() {
        let lines = vec![context(1, 1), removed(2), added(2), context(3, 3)];
        assert_eq!(note_at(&lines, 2, false), 2);
        assert_eq!(note_at(&lines, 2, true), 1);
        assert_eq!(note_at(&lines, 9, false), 3);
        assert_eq!(note_at(&lines, 0, false), 0);
    }

    #[test]
    fn splits_the_two_sides() {
        let lines = vec![context(1, 1), removed(2), added(2)];
        let sides = sides_of(&lines);
        assert_eq!(sides.old, "line 1\nremoved 2");
        assert_eq!(sides.new, "line 1\nadded 2");
        assert_eq!(sides.old_at, vec![Some(0), Some(1), None]);
        assert_eq!(sides.new_at, vec![Some(0), None, Some(1)]);
    }

    #[test]
    fn marks_every_occurrence_of_a_changed_word() {
        let painted = paint("a b a", None, &["a".into()]);
        let marked: Vec<(bool, String)> = painted
            .iter()
            .map(|p| {
                (
                    p.marked,
                    p.stretches.iter().map(|s| s.text.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            marked,
            vec![
                (true, "a".into()),
                (false, " b ".into()),
                (true, "a".into())
            ]
        );
    }

    fn hunk(text: &str) -> DiffLine {
        DiffLine::Hunk { text: text.into() }
    }

    fn rows_of(lines: &[DiffLine], keep: usize) -> Vec<Row> {
        folded(lines, keep, &BTreeSet::new(), &BTreeSet::new())
    }

    #[test]
    fn reads_every_kind_of_line_from_json() {
        let lines: Vec<DiffLine> = serde_json::from_str(
            r#"[{ "kind": "hunk", "text": "@@ -1 +1 @@" },
                { "kind": "context", "old": 1, "new": 1, "text": "c" },
                { "kind": "removed", "old": 2, "text": "r" }]"#,
        )
        .unwrap();
        assert_eq!(lines[0], hunk("@@ -1 +1 @@"));
        assert_eq!(lines[1], context(1, 1).with_text("c"));
        // a removed line without `changed` has none
        assert_eq!(
            lines[2],
            DiffLine::Removed {
                old: 2,
                text: "r".into(),
                changed: Vec::new()
            }
        );
    }

    trait WithText {
        fn with_text(self, text: &str) -> Self;
    }

    impl WithText for DiffLine {
        fn with_text(self, text: &str) -> Self {
            match self {
                DiffLine::Context { old, new, .. } => DiffLine::Context {
                    old,
                    new,
                    text: text.into(),
                },
                other => other,
            }
        }
    }

    #[test]
    fn marks_where_lines_are_skipped_with_the_function_git_names_and_drops_a_header_opening_the_file()
     {
        let lines = vec![
            hunk("@@ -1,2 +1,2 @@"),
            context(1, 1),
            removed(2),
            added(2),
            hunk("@@ -40,3 +40,3 @@ function checkout() {"),
            context(40, 40),
        ];
        assert_eq!(
            rows_of(&lines, 3),
            vec![
                Row::Line { at: 1 },
                Row::Line { at: 2 },
                Row::Line { at: 3 },
                Row::Gap {
                    at: 4,
                    place: "function checkout() {".into()
                },
                Row::Line { at: 5 },
            ]
        );
    }

    #[test]
    fn marks_a_gap_before_the_first_hunk_past_the_top_and_reads_an_unparsable_header_as_from_the_top()
     {
        let lines = vec![hunk("@@ -12,3 +12,4 @@"), context(12, 12)];
        assert_eq!(
            rows_of(&lines, 3),
            vec![
                Row::Gap {
                    at: 0,
                    place: String::new()
                },
                Row::Line { at: 1 }
            ]
        );
        let lines = vec![hunk("Binary files differ"), context(1, 1)];
        assert_eq!(rows_of(&lines, 3), vec![Row::Line { at: 1 }]);
    }

    #[test]
    fn draws_the_strips_a_view_shows_and_those_of_their_stretch() {
        let places: Vec<(usize, f32, f32)> = (0..20)
            .map(|k| (k, k as f32 * 100., k as f32 * 100. + 100.))
            .collect();
        let of = |range: std::ops::RangeInclusive<usize>| range.collect::<BTreeSet<usize>>();
        assert_eq!(near(&places, (810., 1190.), None), of(8..=11));
        assert_eq!(
            near(&places, (800., 1200.), None),
            of(8..=11),
            "not those it only touches"
        );
        assert_eq!(near(&places, (810., 1190.), Some(5)), of(5..=14));
    }

    fn whole_file() -> Vec<DiffLine> {
        let mut lines: Vec<DiffLine> = (1..=6).map(|n| context(n, n)).collect();
        lines.push(DiffLine::Added {
            new: 7,
            text: "const retries = 3".into(),
            changed: vec![String::new(), "retries".into(), "3".into()],
        });
        lines.extend((8..=13).map(|n| context(n - 1, n)));
        lines
    }

    #[test]
    fn folds_the_unchanged_lines_but_those_beside_a_change_and_opens_a_fold_in_place() {
        let lines = whole_file();
        let mut expected = vec![Row::Fold { at: 0, count: 4 }];
        expected.extend((4..=8).map(|at| Row::Line { at }));
        expected.push(Row::Fold { at: 9, count: 4 });
        assert_eq!(rows_of(&lines, 2), expected);
        // opening the second fold shows its four lines and leaves the first
        let rows = folded(&lines, 2, &BTreeSet::from([9]), &BTreeSet::new());
        let tail: Vec<Row> = (9..=12).map(|at| Row::Line { at }).collect();
        assert_eq!(rows[rows.len() - 4..], tail[..]);
        assert_eq!(rows[0], Row::Fold { at: 0, count: 4 });
    }

    #[test]
    fn marks_every_changed_stretch_in_a_line_passing_over_an_empty_one() {
        let changed = ["".to_owned(), "retries".to_owned(), "3".to_owned()];
        let marked: Vec<String> = paint("const retries = 3", None, &changed)
            .into_iter()
            .filter(|piece| piece.marked)
            .map(|piece| piece.stretches.iter().map(|s| s.text.as_str()).collect())
            .collect();
        assert_eq!(marked, vec!["retries", "3"]);
    }

    fn notes_file() -> Vec<DiffLine> {
        let mut lines = vec![hunk("@@ -1,20 +1,20 @@")];
        lines.extend((1..=9).map(|n| context(n, n)));
        lines.push(DiffLine::Removed {
            old: 10,
            text: "gone ten".into(),
            changed: Vec::new(),
        });
        lines.extend((10..=19).map(|n| context(n + 1, n)));
        lines
    }

    #[test]
    fn keeps_the_line_a_note_is_about_out_of_the_folds_with_the_lines_beside_it() {
        let lines = notes_file();
        let at = note_at(&lines, 4, false);
        let rows = folded(&lines, 1, &BTreeSet::new(), &BTreeSet::from([at]));
        assert_eq!(
            rows,
            vec![
                Row::Fold { at: 1, count: 2 },
                Row::Line { at: 3 },
                Row::Line { at: 4 },
                Row::Line { at: 5 },
                Row::Fold { at: 6, count: 3 },
                Row::Line { at: 9 },
                Row::Line { at: 10 },
                Row::Line { at: 11 },
                Row::Fold { at: 12, count: 9 },
            ]
        );
    }

    #[test]
    fn puts_a_note_under_the_line_before_where_the_line_is_not_in_the_new_file() {
        let lines = notes_file();
        assert_eq!(note_at(&lines, 19, false), 20);
        assert_eq!(note_at(&lines, 40, false), 20);
        assert_eq!(note_at(&lines, 10, false), 11);
        assert_eq!(note_at(&[removed(1)], 1, false), 0);
    }

    #[test]
    fn holds_each_side_with_where_each_line_is_in_them() {
        let lines = vec![
            context(1, 1).with_text("one"),
            DiffLine::Removed {
                old: 2,
                text: "two".into(),
                changed: Vec::new(),
            },
            DiffLine::Added {
                new: 2,
                text: "deux".into(),
                changed: Vec::new(),
            },
            DiffLine::Added {
                new: 3,
                text: "zwei".into(),
                changed: Vec::new(),
            },
            context(3, 4).with_text("three"),
        ];
        let sides = sides_of(&lines);
        assert_eq!(sides.old, "one\ntwo\nthree");
        assert_eq!(sides.new, "one\ndeux\nzwei\nthree");
        assert_eq!(sides.old_at, vec![Some(0), Some(1), None, None, Some(2)]);
        assert_eq!(sides.new_at, vec![Some(0), None, Some(1), Some(2), Some(3)]);
    }

    #[test]
    fn runs_the_hunks_together_on_each_side_leaving_their_headers_out() {
        let lines = vec![
            hunk("@@ -1,2 +1,2 @@"),
            context(1, 1).with_text("a"),
            DiffLine::Removed {
                old: 2,
                text: "b".into(),
                changed: Vec::new(),
            },
            DiffLine::Added {
                new: 2,
                text: "B".into(),
                changed: Vec::new(),
            },
            hunk("@@ -40,2 +40,2 @@ function far() {"),
            context(40, 40).with_text("y"),
            DiffLine::Added {
                new: 41,
                text: "z".into(),
                changed: Vec::new(),
            },
        ];
        let sides = sides_of(&lines);
        assert_eq!(sides.old, "a\nb\ny");
        assert_eq!(sides.new, "a\nB\ny\nz");
        assert_eq!(
            sides.old_at,
            vec![None, Some(0), Some(1), None, None, Some(2), None]
        );
        assert_eq!(
            sides.new_at,
            vec![None, Some(0), None, Some(1), None, Some(2), Some(3)]
        );
    }

    #[test]
    fn leaves_a_side_that_has_no_lines_empty() {
        let only = |new: u32, text: &str| DiffLine::Added {
            new,
            text: text.into(),
            changed: Vec::new(),
        };
        let sides = sides_of(&[only(1, "only"), only(2, "added")]);
        assert_eq!(sides.old, "");
        assert_eq!(sides.new, "only\nadded");
        assert_eq!(sides.old_at, vec![None, None]);
    }

    #[test]
    fn marks_the_changed_words_over_their_colours_a_mark_holding_whole_pieces() {
        use althar_kit::code::{Ink, Style};
        let keyword = Style {
            ink: Some(Ink::Keyword),
            ..Style::PLAIN
        };
        let string = Style {
            ink: Some(Ink::String),
            ..Style::PLAIN
        };
        let runs = [
            Run {
                end: 5,
                style: keyword,
            },
            Run {
                end: 10,
                style: Style::PLAIN,
            },
            Run {
                end: 15,
                style: string,
            },
        ];
        let painted = paint("const a = \"one\"", Some(&runs), &["\"one\"".into()]);
        let marked: Vec<_> = painted.iter().filter(|p| p.marked).collect();
        assert_eq!(marked.len(), 1);
        assert_eq!(
            marked[0].stretches,
            vec![Stretch {
                text: "\"one\"".into(),
                style: string
            }]
        );
        // the colours and the text itself stay as they were
        let text: String = painted
            .iter()
            .flat_map(|p| p.stretches.iter().map(|s| s.text.as_str()))
            .collect();
        assert_eq!(text, "const a = \"one\"");
        // a mark that cuts a token cuts its stretch in pieces of the same style
        let runs = [Run {
            end: 5,
            style: keyword,
        }];
        let painted = paint("a b a", Some(&runs), &["b".into()]);
        assert_eq!(painted.len(), 3);
        assert!(
            painted
                .iter()
                .flat_map(|p| &p.stretches)
                .all(|s| s.style == keyword)
        );
    }
}

#[cfg(test)]
mod key_tests {
    //! A line's number chosen from the keyboard (`Diff.tsx`' `onKeyDown`; the web's own is played by `PicksLinesByKey`).

    use std::cell::RefCell;

    use gpui_kit::{ParentElement as _, VisualTestContext};

    use super::*;
    use crate::harness::{app, click, frame, inside, keys, open};

    type Picks = Rc<RefCell<Vec<(usize, bool)>>>;

    /// `count` unchanged lines.
    fn whole_file(count: u32) -> DiffLines {
        (1..=count)
            .map(|at| DiffLine::Context {
                old: at,
                new: at,
                text: format!("line {at}"),
            })
            .collect()
    }

    /// `count` unchanged lines in a view 60 px high, what they pick, and what scrolls them.
    fn lines(
        app: &mut gpui_kit::TestAppContext,
        count: u32,
    ) -> (&mut VisualTestContext, Picks, ScrollHandle) {
        let (picks, scroll) = (Picks::default(), ScrollHandle::new());
        let picked = Rc::new(Cell::new(None::<DiffPick>));
        let (said, scrolls) = (picks.clone(), scroll.clone());
        let cx = open(app, move |_, _| {
            let lines = whole_file(count);
            let (said, now) = (said.clone(), picked.clone());
            div()
                .id("view")
                .h(px(60.))
                .w(px(400.))
                .overflow_y_scroll()
                .track_scroll(&scrolls)
                .child(
                    Diff::new("diff", lines)
                        .scroller(scrolls.clone())
                        .picked(picked.get())
                        .on_pick(move |at, extend, window, _| {
                            said.borrow_mut().push((at, extend));
                            now.set(Some(match (now.get(), extend) {
                                (Some(was), true) => DiffPick {
                                    from: was.from.min(at),
                                    to: was.to.max(at),
                                },
                                _ => DiffPick { from: at, to: at },
                            }));
                            window.refresh();
                        }),
                )
                .into_any_element()
        });
        (cx, picks, scroll)
    }

    /// How many buttons a screen reader is offered, once what shows is drawn for it.
    fn offered(cx: &mut VisualTestContext) -> usize {
        cx.update(|window, cx| window.read_accessibility_tree(cx));
        frame(cx);
        let tree = cx.update(|window, cx| window.read_accessibility_tree(cx));
        let nodes = tree.expect("what a screen reader is given").nodes;
        (nodes.iter())
            .filter(|(_, node)| node.role() == Role::Button)
            .count()
    }

    /// The arrows go from number to number and pick nothing; Enter picks the one gone to, and Shift takes the lines with it.
    #[test]
    fn the_arrows_go_through_the_numbers_and_shift_picks() {
        let mut app = app();
        let (cx, picks, _) = lines(&mut app, 6);
        click(inside(8., 10.), cx);
        assert_eq!(*picks.borrow(), [(0, false)]);
        keys("down down", cx);
        assert_eq!(picks.borrow().len(), 1);
        keys("enter", cx);
        assert_eq!(picks.borrow()[1..], [(2, false)]);
        keys("shift-down shift-down", cx);
        assert_eq!(picks.borrow()[2..], [(3, true), (4, true)]);
        // Past the last, and before the first, it stays.
        keys("down down shift-down", cx);
        assert_eq!(picks.borrow().len(), 4);
        keys("up up up up up up up enter", cx);
        assert_eq!(picks.borrow()[4..], [(0, false)]);
    }

    /// A number given the focus with no press or key (a screen reader's, a script's) is where the arrows go on from.
    #[test]
    fn the_arrows_go_on_from_a_number_that_was_given_the_focus() {
        let mut app = app();
        let (cx, picks, _) = lines(&mut app, 6);
        // What takes focus is kept with the words painted.
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, cx| {
            let third = (althar_kit::observe::dom(window).into_iter())
                .find(|one| (one.attrs.iter()).any(|(name, at)| name == "data-at" && at == "2"))
                .and_then(|one| one.interactive.as_ref()?.focus.clone())
                .expect("a number takes focus");
            window.focus(&third, cx);
        });
        frame(cx);
        frame(cx);
        keys("down enter", cx);
        assert_eq!(*picks.borrow(), [(3, false)]);
    }

    /// With nothing picked, Shift starts from the line it leaves; and the line gone to is brought into view, one in a strip
    /// not drawn yet too.
    #[test]
    fn shift_starts_from_the_line_left_and_the_line_shows() {
        let mut app = app();
        let count = 206;
        let (cx, picks, scroll) = lines(&mut app, count);
        click(inside(8., 10.), cx);
        for _ in 1..count {
            keys("down", cx);
        }
        frame(cx);
        assert!(scroll.offset().y < px(-60.), "{:?}", scroll.offset());
        let end = scroll.offset().y;
        keys("enter", cx);
        assert_eq!(picks.borrow().last(), Some(&(count as usize - 1, false)));
        assert_eq!(scroll.offset().y, end);
    }

    /// A line far down a long diff is there in the frame it is scrolled to, where its number says, and only the stretches
    /// that show are drawn, for a screen reader too.
    #[test]
    fn the_lines_scrolled_to_are_there_and_no_others() {
        let mut app = app();
        let (cx, picks, scroll) = lines(&mut app, 1000);
        for at in [500, 20, 999] {
            scroll.set_offset(gpui_kit::point(px(0.), px(-(at as f32 * LINE) - PAD)));
            cx.update(|window, _| window.refresh_whole());
            frame(cx);
            let drawn = offered(cx);
            assert!((1..=2 * CHUNK).contains(&drawn), "{drawn} at {at}");
            click(inside(8., 30.), cx);
            let (picked, _) = *picks.borrow().last().expect("a line was picked");
            assert!(picked.abs_diff(at) <= 2, "{picked} at {at}");
        }
    }

    /// What reads the page whole is offered every line of a diff the web doesn't part.
    #[test]
    fn what_reads_the_page_whole_has_all_of_a_diff_that_is_not_too_long() {
        let mut app = app();
        let count = CHUNK as u32;
        let (cx, _, _) = lines(&mut app, count);
        let drawn = offered(cx);
        assert!(drawn >= count as usize, "{drawn} of {count}");
    }

    /// A long diff in a view that scrolls it, as the changes' dialog has it.
    struct Long {
        lines: DiffLines,
        scroll: ScrollHandle,
    }

    impl gpui_kit::Render for Long {
        fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Long>) -> impl IntoElement {
            let diff = Diff::new("diff", self.lines.clone())
                .scroller(self.scroll.clone())
                .cut();
            div()
                .id("view")
                .h(px(60.))
                .w(px(400.))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(diff)
        }
    }

    /// As a long diff scrolls, a strip is drawn as it comes to be near the view, and put where it comes to be from then on:
    /// not drawn again as those over it go.
    #[test]
    fn a_strip_is_drawn_once_as_the_diff_scrolls() {
        let mut app = app();
        let scroll = ScrollHandle::new();
        let shown = scroll.clone();
        let (_, cx) = app.add_window_view(|_, _| Long {
            lines: whole_file(1000),
            scroll: shown,
        });
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let drawn = |cx: &mut VisualTestContext| cx.update(|window, _| window.kept_counts().0);
        // Frame after frame, never at rest between two.
        let wheel = |cx: &mut VisualTestContext| {
            let turned = gpui_kit::ScrollEvent {
                position: gpui_kit::point(px(40.), px(30.)),
                delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-40.))),
                ..Default::default()
            };
            cx.update(|window, cx| {
                window.dispatch_event(gpui_kit::InputEvent::to_platform_input(turned), cx);
                window.draw(cx).clear(cx);
            });
        };
        for _ in 0..4 {
            wheel(cx);
        }
        let (before, from) = (drawn(cx), scroll.offset().y);
        for _ in 0..40 {
            wheel(cx);
        }
        let gone = f32::from(from - scroll.offset().y);
        assert_eq!(gone, 1600.);
        let strips = (gone / (STRIP as f32 * LINE)).ceil() as usize;
        let anew = drawn(cx) - before;
        assert!(anew <= strips * 2, "{anew} drawn, and {strips} came");
        // Whole frames are drawn to tell, so it is asked apart from what is counted.
        for at in 0..12 {
            wheel(cx);
            let stale = cx.update(|window, cx| window.stale_in_frame(cx));
            assert_eq!(stale, None, "nothing is stale, {at} on");
        }
    }
}
