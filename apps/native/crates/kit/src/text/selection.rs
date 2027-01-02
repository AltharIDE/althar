//! Words selected in what the CSS engine draws, as a browser selects them on a page: dragged over from one place to
//! another, a word pressed twice, a paragraph pressed three times.
//!
//! What holds a conversation keeps a [`Selection`] and draws the conversation in [`selectable`]. Each run of inline
//! content the engine sets inside ([`super::inline::Inline`]) then says where it is in the document ([`Pick`]), is hit
//! by the pointer and paints what of it is selected. Left out is what `user-select: none` is said of. A
//! button's words go with those around them, and a press on it selects nothing.
//!
//! The selection is kept by the runs' own identities, so it stays on its words as the conversation is drawn again and
//! scrolls. A run selected and then scrolled out of what a list draws is kept as it last was.
//!
//! [`Selection::page`] is the document as far as it has been drawn, each stretch of words with what of it is selected:
//! what reads a selection as something richer than text (an agent's words, quoted as Markdown) reads it there.

use std::{cell::RefCell, collections::HashSet, ops::Range, rc::Rc};

use unicode_bidi::{BidiClass, bidi_class};
use unicode_segmentation::UnicodeSegmentation as _;

use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, Element, ElementId, Entity,
    FocusHandle, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, IntoElement,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Notes,
    Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, SharedString, WeakFocusHandle, Window,
    point, px, size,
};

use super::{inline::InlineLayout, words::word_breaks};
use crate::css::tree::Tree;

/// An element of the document words stand in, the same from one run of a frame to the next.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    /// Which it is, among those of its frame.
    pub key: (usize, u32),
    pub tag: SharedString,
    pub attrs: Vec<(SharedString, SharedString)>,
}

impl Standing {
    pub fn attr(&self, name: &str) -> Option<&str> {
        (self.attrs.iter())
            .find(|(own, _)| own.as_ref() == name)
            .map(|(_, value)| value.as_ref())
    }
}

/// An element of the tree a part is being drawn from: what it is is read only once something is selected.
#[derive(Clone)]
pub(crate) struct Stand {
    pub(crate) tree: Rc<Tree>,
    pub(crate) node: u32,
}

impl Stand {
    fn read(&self) -> Standing {
        let element = self.tree.node(self.node);
        Standing {
            key: self.tree.key_of(self.node),
            tag: element.tag.clone(),
            attrs: element.attrs.clone(),
        }
    }

    /// It and what it stands in, the outermost first.
    fn path(&self) -> Vec<Standing> {
        let mut path = Vec::new();
        let mut at = Some(self.node);
        while let Some(node) = at {
            let here = Stand {
                tree: self.tree.clone(),
                node,
            };
            path.push(here.read());
            at = self.tree.node(node).parent;
        }
        path.reverse();
        path
    }
}

/// A piece of a run, one for each item of its [`super::inline::Inline`].
#[derive(Clone)]
pub(crate) enum PickPiece {
    Words,
    Open(Stand),
    Close,
    /// A box in the line, by the element that stands there.
    Box(Stand),
    /// What isn't in the document: a pseudo-element.
    Aside,
}

/// Where a run of inline content is in the document.
#[derive(Clone)]
pub(crate) struct Pick {
    /// What it is found by from one frame to the next.
    pub(crate) key: ElementId,
    /// The element whose words it is.
    pub(crate) of: Stand,
    pub(crate) pieces: Rc<[PickPiece]>,
}

/// A run drawn in the frame.
#[derive(Clone)]
struct Run {
    pick: Pick,
    layout: InlineLayout,
    bounds: Bounds<Pixels>,
    /// Whether it is on the page still, and not only kept for what is selected of it.
    drawn: bool,
}

impl Run {
    /// Whether what is at `at` is a button's: the run's own, or one among its words.
    fn pressed_a_button(&self, at: Point<Pixels>) -> bool {
        let button = |stand: &Stand| stand.tree.node(stand.node).tag.as_ref() == "button";
        if !self.bounds.contains(&at) {
            return false;
        }
        if (self.pick.of.path().iter()).any(|up| up.tag.as_ref() == "button") {
            return true;
        }
        let mut open = Vec::new();
        for (piece, range) in self.pick.pieces.iter().zip(self.layout.items()) {
            match piece {
                PickPiece::Open(stand) => open.push(button(stand)),
                PickPiece::Close => {
                    open.pop();
                }
                PickPiece::Words
                    if open.contains(&true)
                        && (self.layout.bounds_of(range).iter())
                            .any(|bounds| bounds.contains(&at)) =>
                {
                    return true;
                }
                _ => {}
            }
        }
        false
    }
}

/// A place in a run's text.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    run: ElementId,
    at: usize,
}

/// What a drag selects by: letters, words (pressed twice) or paragraphs (three times).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum By {
    #[default]
    Letter,
    Word,
    Paragraph,
}

/// The document as far as it has been drawn ([`Selection::page`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Element {
        standing: Standing,
        children: Vec<Said>,
    },
    /// Words, and what of them is selected, in bytes.
    Words {
        text: SharedString,
        selected: Option<Range<usize>>,
        /// Which run of inline content they are in: another's are a line apart, or a box's in a line.
        run: usize,
    },
}

/// What is selected in a conversation. See the module's doc.
#[derive(Default)]
pub struct Selection {
    /// What the last frame drew, in the order it was drawn, and what is kept of those before.
    runs: Vec<Run>,
    /// What this one has drawn so far.
    next: Vec<Run>,
    /// Whether a frame is being drawn of all of it: else what is drawn is a part of it, drawn alone.
    drawing: bool,
    /// Emptied as a frame of all of it begins, for the words of what is copied to be told again.
    notes: Notes,
    /// What was first pressed, as far as it selects alone (a letter's edge, a word, a paragraph).
    anchor: Option<(Place, Place)>,
    /// Where the pointer has it now.
    head: Option<(Place, Place)>,
    /// Where across the window Shift with ↑ and ↓ started, to go down through a short line and on from there.
    across: Option<Pixels>,
    /// Moved by the keys, it is to be brought in sight.
    shows: bool,
    by: By,
    dragging: bool,
    /// Whether all there is was selected, drawn or not: what is drawn from then on is too.
    all: bool,
    /// Asked to copy all there is, once the next frame has drawn it.
    copying: bool,
    /// All there is, drawn for the copy ([`whole`]).
    whole: Option<ClipboardItem>,
    /// What is selected, stretch by stretch, in the document's order: worked out as either changes.
    marked: Vec<Leaf>,
    /// What takes the keys as the words are pressed.
    keys: Option<FocusHandle>,
    /// What among the words takes the focus as it is pressed and is no control ([`words_in`]).
    holders: Vec<WeakFocusHandle>,
}

/// What of a run's words, by their range, is selected.
type Chosen<'a> = dyn FnMut(usize, &Range<usize>) -> Option<Range<usize>> + 'a;

/// A stretch of a run's text.
#[derive(Clone)]
struct Leaf {
    run: usize,
    range: Range<usize>,
}

impl Selection {
    pub fn new() -> Selection {
        Selection::default()
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        match (&self.anchor, &self.head) {
            (Some(anchor), Some(head)) => anchor.0 == head.1 && anchor.1 == head.0,
            _ => true,
        }
    }

    /// `focus` takes the keys as the words are pressed, for the keys that copy and quote them.
    pub fn keyed(&mut self, focus: &FocusHandle) {
        self.keys = Some(focus.clone());
    }

    /// Whether the keys are the words' own: to a page, whose words take no focus, nothing has it.
    pub fn has_keys(&self, window: &Window) -> bool {
        (self.keys.as_ref()).is_some_and(|keys| keys.is_focused(window))
    }

    /// Whether the pointer is still selecting.
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.clears(cx);
    }

    /// [`Self::clear`], and whether anything was selected.
    fn clears(&mut self, cx: &mut Context<Self>) -> bool {
        self.dragging = false;
        self.all = false;
        self.across = None;
        if self.anchor.take().is_some() | self.head.take().is_some() {
            self.runs.retain(|run| run.drawn);
            self.mark();
            cx.notify();
            return true;
        }
        false
    }

    /// Selects all there is.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let leaves = self.leaves();
        let (Some(first), Some(last)) = (leaves.first(), leaves.last()) else {
            return;
        };
        let place = |leaf: &Leaf, at: usize| Place {
            run: self.runs[leaf.run].pick.key.clone(),
            at,
        };
        let (from, to) = (place(first, first.range.start), place(last, last.range.end));
        self.by = By::Letter;
        self.across = None;
        self.all = true;
        self.anchor = Some((from.clone(), from));
        self.head = Some((to.clone(), to));
        self.mark();
        cx.notify();
    }

    /// The document as far as it has been drawn, with what of it is selected.
    pub fn page(&self) -> Vec<Said> {
        let selected = &self.marked;
        let mut root = Vec::new();
        self.build(&mut root, &mut |run, range| {
            let selected = selected.iter().find(|leaf| {
                leaf.run == run && leaf.range.start < range.end && range.start < leaf.range.end
            });
            selected.map(|leaf| {
                leaf.range.start.max(range.start) - range.start
                    ..leaf.range.end.min(range.end) - range.start
            })
        });
        root
    }

    /// The words selected, plain, as a browser copies them: a line for each block, a blank one after a paragraph or
    /// a heading, and a tab between a row's cells.
    pub fn text(&self) -> String {
        let mut text = String::new();
        let mut last: Option<usize> = None;
        // Those with a box in a line: a long diff has thousands of runs, and none.
        let holds: Vec<usize> = (0..self.runs.len())
            .filter(|&run| {
                (self.runs[run].pick.pieces.iter()).any(|piece| matches!(piece, PickPiece::Box(_)))
            })
            .collect();
        for leaf in &self.marked {
            // A box's words are in its line; another paragraph's are a line apart.
            let apart =
                last.is_some_and(|last| last != leaf.run && !self.in_line(last, leaf.run, &holds));
            if apart {
                let left = last.is_some_and(|last| {
                    let of = &self.runs[last].pick.of;
                    let tag = of.tree.node(of.node).tag.as_ref();
                    matches!(tag, "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
                });
                let row = |run: usize| {
                    let path = self.runs[run].pick.of.path();
                    path.iter().rfind(|up| up.tag == "tr").map(|row| row.key)
                };
                // A row's cells are a tab apart, as what takes a table by its text parts them.
                let one_row = last
                    .and_then(row)
                    .is_some_and(|last| row(leaf.run) == Some(last));
                text.push_str(match (one_row, left) {
                    (true, _) => "\t",
                    (_, true) => "\n\n",
                    _ => "\n",
                });
            }
            let words = self.runs[leaf.run].layout.text();
            text.push_str(words.get(leaf.range.clone()).unwrap_or_default());
            last = Some(leaf.run);
        }
        text.replace('\u{fffc}', "")
    }

    /// The words selected as they go on the clipboard: plain, and with what they are on the page beside that.
    fn for_the_clipboard(&self) -> ClipboardItem {
        ClipboardItem::new_string_with_html(self.text(), super::rich::html(&self.page()))
    }

    /// The box around what is selected of what is on the page, in the window.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        (self.marked.iter())
            .filter(|leaf| self.runs[leaf.run].drawn)
            .flat_map(|leaf| self.runs[leaf.run].layout.letters_of(leaf.range.clone()))
            .reduce(|all, one| all.union(&one))
    }

    /// Puts the words selected on the clipboard; what of them may never have been drawn, once the next frame has drawn it,
    /// which who asks has the window draw.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        // Between two ends on the page, all of it is there too.
        let there = |ends: &(Place, Place)| {
            (self.runs.iter()).any(|run| run.drawn && run.pick.key == ends.0.run)
        };
        let whole = [&self.anchor, &self.head]
            .iter()
            .all(|end| end.as_ref().is_some_and(there));
        if self.all || !(self.is_empty() || whole) {
            self.copying = true;
            cx.notify();
            return;
        }
        if !self.text().is_empty() {
            cx.write_to_clipboard(self.for_the_clipboard());
        }
    }

    /// Copies the words selected where `event` is the key that does, for whoever hears the keys: whether it did.
    pub fn copied(selection: &Entity<Selection>, event: &KeyDownEvent, cx: &mut App) -> bool {
        let stroke = &event.keystroke;
        let copies = stroke.key == "c"
            && stroke.modifiers.secondary(cx)
            && stroke.modifiers.number_of_modifiers() == 1
            && !selection.read(cx).is_empty();
        if copies {
            selection.update(cx, |selection, cx| selection.copy(cx));
        }
        copies
    }

    /// Extends what is selected where `event` is Shift with a key that does, as a browser does on a page, for whoever
    /// hears the keys: whether it did.
    pub fn extended(selection: &Entity<Selection>, event: &KeyDownEvent, cx: &mut App) -> bool {
        let Some(step) = Step::of(event, cx) else {
            return false;
        };
        selection.update(cx, |selection, cx| selection.step(step, cx))
    }

    /// What of the run `key` is selected: where to paint it.
    fn ranges_of(&self, key: &ElementId) -> Vec<Range<usize>> {
        (self.marked.iter())
            .filter(|leaf| self.runs[leaf.run].pick.key == *key)
            .map(|leaf| leaf.range.clone())
            .collect()
    }

    /// Whether one of two runs is set in a line of the other's, or both are in one line of a third's.
    /// `holds` are the runs with a box in a line.
    fn in_line(&self, one: usize, two: usize, holds: &[usize]) -> bool {
        let boxed = |outer: usize, inner: usize| {
            if !holds.contains(&outer) {
                return false;
            }
            let path = self.runs[inner].pick.of.path();
            (self.runs[outer].pick.pieces.iter()).any(|piece| match piece {
                PickPiece::Box(stand) => {
                    let key = stand.tree.key_of(stand.node);
                    path.iter().any(|above| above.key == key)
                }
                _ => false,
            })
        };
        boxed(one, two)
            || boxed(two, one)
            || (holds.iter()).any(|&run| boxed(run, one) && boxed(run, two))
    }

    /// Builds the document out of the runs; `selected` says what of a run's words, by their range, is selected.
    fn build(&self, root: &mut Vec<Said>, selected: &mut Chosen<'_>) {
        // One is found again past those after it, as a box in a line is, its words set after the line's, and past none of
        // another drawing: rows copied from the last frame stand in that frame's document and those drawn again in this one's,
        // wherever the two part from each other, so one between two others keeps its place between them. Of the outermost,
        // each a drawing of its own, none is.
        fn inside<'a>(
            within: &'a mut Vec<Said>,
            standing: &Standing,
            apart: bool,
        ) -> &'a mut Vec<Said> {
            let mut found = None;
            for (at, said) in within.iter().enumerate().rev() {
                let Said::Element { standing: own, .. } = said else {
                    continue;
                };
                if own.key == standing.key {
                    found = Some(at);
                }
                if found.is_some() || apart || own.key.0 != standing.key.0 {
                    break;
                }
            }
            let at = found.unwrap_or_else(|| {
                within.push(Said::Element {
                    standing: standing.clone(),
                    children: Vec::new(),
                });
                within.len() - 1
            });
            match &mut within[at] {
                Said::Element {
                    standing: own,
                    children,
                } => {
                    // A box is known by its place first, and by what it is once what is in it is drawn.
                    if own.tag != standing.tag || own.attrs.is_empty() {
                        *own = standing.clone();
                    }
                    children
                }
                Said::Words { .. } => unreachable!("only an element was looked for"),
            }
        }
        fn down<'a>(root: &'a mut Vec<Said>, path: &[Standing]) -> &'a mut Vec<Said> {
            (path.iter().enumerate())
                .fold(root, |within, (depth, up)| inside(within, up, depth == 0))
        }
        for (index, run) in self.runs.iter().enumerate() {
            let words = run.layout.text();
            let ranges = run.layout.items();
            let mut path = run.pick.of.path();
            for (piece, range) in run.pick.pieces.iter().zip(ranges) {
                match piece {
                    PickPiece::Open(stand) => path.push(stand.read()),
                    PickPiece::Close => {
                        path.pop();
                    }
                    PickPiece::Aside => {}
                    PickPiece::Box(stand) => {
                        let within = down(root, &path);
                        inside(within, &stand.read(), path.is_empty());
                    }
                    PickPiece::Words => {
                        let within = down(root, &path);
                        let Some(text) = words.get(range.clone()) else {
                            continue;
                        };
                        within.push(Said::Words {
                            text: text.to_owned().into(),
                            selected: selected(index, &range),
                            run: index,
                        });
                    }
                }
            }
        }
    }

    /// Every stretch of words, in the document's order.
    fn leaves(&self) -> Vec<Leaf> {
        // Built with each stretch's number in place of what is selected of it, then read in order.
        let mut made: Vec<Leaf> = Vec::new();
        let mut root = Vec::new();
        self.build(&mut root, &mut |run, range| {
            made.push(Leaf {
                run,
                range: range.clone(),
            });
            Some(made.len() - 1..made.len())
        });
        fn walk(all: &[Said], order: &mut Vec<usize>) {
            for said in all {
                match said {
                    Said::Element { children, .. } => walk(children, order),
                    Said::Words { selected, .. } => {
                        order.extend(selected.as_ref().map(|number| number.start))
                    }
                }
            }
        }
        let mut order = Vec::new();
        walk(&root, &mut order);
        let mut made: Vec<Option<Leaf>> = made.into_iter().map(Some).collect();
        (order.into_iter())
            .filter_map(|number| made[number].take())
            .collect()
    }

    /// Works out what is selected.
    fn mark(&mut self) {
        self.marked = match self.is_empty() {
            true => Vec::new(),
            false if self.all => self.leaves(),
            false => self.selected(),
        };
    }

    /// Where among `leaves` a place is: which of them it is in, and its index there.
    fn spot(&self, leaves: &[Leaf], place: &Place) -> Option<(usize, usize)> {
        let mut found = None;
        for (number, leaf) in leaves.iter().enumerate() {
            if self.runs[leaf.run].pick.key == place.run && leaf.range.start <= place.at {
                found = Some((number, place.at.min(leaf.range.end)));
            }
        }
        // Before its run's first words: at them.
        found.or_else(|| {
            (leaves.iter().enumerate())
                .find(|(_, leaf)| self.runs[leaf.run].pick.key == place.run)
                .map(|(number, leaf)| (number, leaf.range.start))
        })
    }

    fn selected(&self) -> Vec<Leaf> {
        let (Some(anchor), Some(head)) = (&self.anchor, &self.head) else {
            return Vec::new();
        };
        let leaves = self.leaves();
        let spot = |place: &Place| self.spot(&leaves, place);
        let ends: Vec<(usize, usize)> = [&anchor.0, &anchor.1, &head.0, &head.1]
            .into_iter()
            .filter_map(spot)
            .collect();
        let (Some(&from), Some(&to)) = (ends.iter().min(), ends.iter().max()) else {
            return Vec::new();
        };
        (leaves.into_iter().enumerate())
            .filter(|(number, _)| (from.0..=to.0).contains(number))
            .filter_map(|(number, leaf)| {
                let start = if number == from.0 {
                    from.1
                } else {
                    leaf.range.start
                };
                let end = if number == to.0 { to.1 } else { leaf.range.end };
                (start < end).then_some(Leaf {
                    run: leaf.run,
                    range: start..end,
                })
            })
            .collect()
    }

    /// The run nearest `at`, and the index in it nearest: of those on its level the nearest across, else the nearest
    /// above or below.
    fn nearest(&self, at: Point<Pixels>) -> Option<Place> {
        let far =
            |low: Pixels, high: Pixels, at: Pixels| f32::from((low - at).max(at - high)).max(0.);
        let run = (self.runs.iter()).filter(|run| run.drawn).min_by(|a, b| {
            let distance = |run: &Run| {
                let bounds = run.bounds;
                (
                    far(bounds.top(), bounds.bottom(), at.y),
                    far(bounds.left(), bounds.right(), at.x),
                    // Of one inside another, the inner.
                    f32::from(bounds.size.width) * f32::from(bounds.size.height),
                )
            };
            distance(a)
                .partial_cmp(&distance(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        Some(Place {
            run: run.pick.key.clone(),
            at: run.layout.index_at(at)?,
        })
    }

    /// The end that stays as the keys extend it, and the one they move.
    fn ends(&self, leaves: &[Leaf]) -> Option<(Place, Place)> {
        let (anchor, head) = (self.anchor.as_ref()?, self.head.as_ref()?);
        let at = |place: &Place| self.spot(leaves, place);
        let mut ends = [&anchor.0, &anchor.1, &head.0, &head.1];
        ends.sort_by_key(|place| at(place));
        let on = at(&head.1) >= at(&anchor.1);
        Some(match on {
            true => (ends[0].clone(), ends[3].clone()),
            false => (ends[3].clone(), ends[0].clone()),
        })
    }

    /// The runs with words, in the document's order.
    fn in_order(leaves: &[Leaf]) -> Vec<usize> {
        let mut order: Vec<usize> = Vec::new();
        for leaf in leaves {
            if !order.contains(&leaf.run) {
                order.push(leaf.run);
            }
        }
        order
    }

    /// The box of the edge `place` is at, on the page.
    fn edge(&self, place: &Place) -> Option<Bounds<Pixels>> {
        let run = (self.runs.iter()).find(|run| run.drawn && run.pick.key == place.run)?;
        let text = run.layout.text();
        let (before, after) = (text.get(..place.at)?, text.get(place.at..)?);
        let next = after.graphemes(true).next().map_or(0, str::len);
        let thin = |bounds: Bounds<Pixels>, x: Pixels| {
            Bounds::new(point(x, bounds.top()), size(px(0.), bounds.size.height))
        };
        (run.layout.bounds_of(place.at..place.at + next).first())
            .map(|bounds| thin(*bounds, bounds.left()))
            .or_else(|| {
                let last = before.graphemes(true).next_back().map_or(0, str::len);
                (run.layout.bounds_of(place.at - last..place.at).last())
                    .map(|bounds| thin(*bounds, bounds.right()))
            })
    }

    /// Where a step takes the end the keys move.
    fn stepped(&self, from: &Place, step: Step, leaves: &[Leaf]) -> Option<Place> {
        let order = Self::in_order(leaves);
        let here = (order.iter()).position(|&run| self.runs[run].pick.key == from.run)?;
        let text = |at: usize| self.runs[order[at]].layout.text();
        let place = |run: usize, at: usize| Place {
            run: self.runs[order[run]].pick.key.clone(),
            at,
        };
        let end = |run: usize| place(run, text(run).len());
        let on = step.on;
        // Past a run's edge, the next one's.
        let past = || match on {
            true => (here + 1 < order.len()).then(|| place(here + 1, 0)),
            false => here.checked_sub(1).map(end),
        };
        Some(match step.by {
            Far::Letter => {
                let words = text(here);
                let (before, after) = words.split_at_checked(from.at)?;
                let far = match on {
                    true => after.graphemes(true).next().map(|one| from.at + one.len()),
                    false => (before.graphemes(true).next_back()).map(|one| from.at - one.len()),
                };
                far.map(|at| place(here, at)).or_else(past)?
            }
            Far::Word => {
                let to = |words: &str, at: usize| -> Option<usize> {
                    let is_word = |word: &(usize, &str)| word.1.chars().any(char::is_alphanumeric);
                    let mut words = words.split_word_bound_indices().filter(is_word);
                    match on {
                        true => (words.map(|(from, word)| from + word.len())).find(|to| *to > at),
                        false => words.rfind(|(from, _)| *from < at).map(|(from, _)| from),
                    }
                };
                let words = text(here);
                (to(&words, from.at).map(|at| place(here, at)))
                    .or_else(|| {
                        // Into the next run with a word.
                        let mut runs: Vec<usize> = match on {
                            true => (here + 1..order.len()).collect(),
                            false => (0..here).rev().collect(),
                        };
                        runs.drain(..).find_map(|run| {
                            let words = text(run);
                            let start = if on { 0 } else { words.len() };
                            to(&words, start).map(|at| place(run, at))
                        })
                    })
                    .unwrap_or_else(|| match on {
                        true => end(order.len() - 1),
                        false => place(0, 0),
                    })
            }
            Far::Line => {
                let edge = self.edge(from)?;
                let x = self.across.unwrap_or(edge.left());
                let found = (0..200).find_map(|further| {
                    let by = px(1. + 4. * further as f32);
                    let y = if on {
                        edge.bottom() + by
                    } else {
                        edge.top() - by
                    };
                    let near = self.nearest(point(x, y))?;
                    let there = self.edge(&near)?.center().y;
                    match on {
                        true => there > edge.bottom(),
                        false => there < edge.top(),
                    }
                    .then_some(near)
                });
                // On the last line, or the first: to its end.
                match found {
                    Some(near) => near,
                    None => self.stepped(from, Step { by: Far::Edge, on }, leaves)?,
                }
            }
            Far::Edge => {
                let y = self.edge(from)?.center().y;
                let x = if on { px(1e6) } else { px(-1e6) };
                Place {
                    run: from.run.clone(),
                    at: self.runs[order[here]].layout.index_at(point(x, y))?,
                }
            }
            Far::All => match on {
                true => end(order.len() - 1),
                false => place(0, 0),
            },
        })
    }

    /// Moves the end the keys move: whether there was a selection for them to.
    fn step(&mut self, step: Step, cx: &mut Context<Self>) -> bool {
        // As on a page, whose words aren't written in: only what is selected already is extended.
        if self.is_empty() || self.dragging {
            return false;
        }
        let leaves = self.leaves();
        let Some((stays, moves)) = self.ends(&leaves) else {
            return false;
        };
        let across = match step.by {
            Far::Line => (self.across).or_else(|| Some(self.edge(&moves)?.left())),
            _ => None,
        };
        self.across = across;
        if let Some(to) = self.stepped(&moves, step, &leaves) {
            self.by = By::Letter;
            self.all = false;
            self.anchor = Some((stays.clone(), stays));
            self.head = Some((to.clone(), to));
            self.shows = true;
            self.mark();
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            if !self.is_empty() {
                cx.write_to_primary(self.for_the_clipboard());
            }
            cx.notify();
        }
        true
    }

    /// How far what `shown` is of has to scroll for the end the keys moved to be in it, where they just did.
    fn out_of_sight(&mut self, shown: Bounds<Pixels>) -> Option<Pixels> {
        if !std::mem::take(&mut self.shows) {
            return None;
        }
        let edge = self.edge(&self.head.as_ref()?.0)?;
        match edge {
            edge if edge.top() < shown.top() => Some(shown.top() - edge.top()),
            edge if edge.bottom() > shown.bottom() => Some(shown.bottom() - edge.bottom()),
            _ => None,
        }
    }

    /// `place` as far as it selects alone: itself, the word it is in, or its paragraph.
    fn around(&self, place: Place, by: By) -> (Place, Place) {
        let Some(run) = self.runs.iter().find(|run| run.pick.key == place.run) else {
            return (place.clone(), place);
        };
        let text = run.layout.text();
        let (from, to) = match by {
            By::Letter => (place.at, place.at),
            By::Word => word_around(&text, place.at),
            By::Paragraph => (0, text.len()),
        };
        let at = |at: usize| Place {
            run: place.run.clone(),
            at,
        };
        (at(from), at(to))
    }

    fn press(&mut self, at: Point<Pixels>, clicks: usize, extend: bool, cx: &mut Context<Self>) {
        let Some(place) = self.nearest(at) else {
            return;
        };
        // On a button's words, the press is the button's.
        if (self.runs.iter()).any(|run| run.drawn && run.pressed_a_button(at)) {
            self.clear(cx);
            return;
        }
        self.by = match clicks {
            0 | 1 => By::Letter,
            2 => By::Word,
            _ => By::Paragraph,
        };
        self.all = false;
        self.across = None;
        let around = self.around(place, self.by);
        if !(extend && self.anchor.is_some()) {
            self.anchor = Some(around.clone());
        }
        self.head = Some(around);
        self.dragging = true;
        self.mark();
        cx.notify();
    }

    fn drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(place) = self.nearest(at) else {
            return;
        };
        let around = Some(self.around(place, self.by));
        if around != self.head {
            self.head = around;
            self.mark();
            cx.notify();
        }
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        self.dragging = false;
        // With nothing selected, where it was pressed stays, for a press with Shift to select from.
        if !self.is_empty() {
            // The middle button pastes them, on the systems that have it do so.
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            cx.write_to_primary(self.for_the_clipboard());
        }
        cx.notify();
    }

    /// Takes the frame's runs, keeping those the selection reaches past what it drew.
    fn take_frame(&mut self) {
        let mut next = std::mem::take(&mut self.next);
        if self.anchor.is_some() {
            let keys: HashSet<ElementId> = next.iter().map(|run| run.pick.key.clone()).collect();
            let drawn = |run: &Run| keys.contains(&run.pick.key);
            let first = self.runs.iter().position(drawn);
            let mut before = Vec::new();
            let mut after = Vec::new();
            for (at, run) in self.runs.iter().enumerate() {
                if drawn(run) {
                    continue;
                }
                let kept = Run {
                    drawn: false,
                    ..run.clone()
                };
                match first {
                    Some(first) if at > first => after.push(kept),
                    _ => before.push(kept),
                }
            }
            before.append(&mut next);
            before.append(&mut after);
            next = before;
        }
        self.runs = next;
        self.mark();
    }
}

/// How far a key moves an end of what is selected.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Far {
    Letter,
    Word,
    Line,
    /// To the line's start or end.
    Edge,
    /// To the start or the end of all there is.
    All,
}

/// What Shift with a key does to what is selected: how far, and whether on or back.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    by: Far,
    on: bool,
}

impl Step {
    fn of(event: &KeyDownEvent, cx: &App) -> Option<Step> {
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if !held.shift {
            return None;
        }
        let on = matches!(key, "right" | "down" | "end");
        // A Mac moves by words with Option, and to an edge with Command; elsewhere Ctrl does the first, and Home and End
        // the second.
        let mac = cfg!(target_os = "macos");
        let (alone, secondary) = (
            held.number_of_modifiers() == 1,
            held.number_of_modifiers() == 2 && held.secondary(cx),
        );
        let words = held.number_of_modifiers() == 2 && if mac { held.alt } else { secondary };
        let by = match key {
            "left" | "right" if alone => Far::Letter,
            "left" | "right" if words => Far::Word,
            "left" | "right" if mac && secondary => Far::Edge,
            "up" | "down" if alone => Far::Line,
            "up" | "down" if mac && secondary => Far::All,
            "home" | "end" if alone && !mac => Far::Edge,
            "home" | "end" if alone || (secondary && !mac) => Far::All,
            _ => return None,
        };
        Some(Step { by, on })
    }
}

/// The word `at` is in, or the space between two.
fn word_around(text: &str, at: usize) -> (usize, usize) {
    let kind = |letter: char| match letter {
        letter if letter.is_alphanumeric() || letter == '_' => 0,
        letter if letter.is_whitespace() => 1,
        // An accent, a vowel sign or a tone of its own is of the word its letter is.
        letter if bidi_class(letter) == BidiClass::NSM => 0,
        _ => 2,
    };
    let after = text.get(at..).unwrap_or_default();
    let before = text.get(..at).unwrap_or_default();
    // At a word's end, that word.
    let here = match (before.chars().next_back(), after.chars().next()) {
        (Some(before), Some(after)) if kind(before) == 0 && kind(after) != 0 => kind(before),
        (_, Some(after)) => kind(after),
        (Some(before), None) => kind(before),
        (None, None) => return (at, at),
    };
    let from = (before.char_indices().rev())
        .take_while(|(_, letter)| kind(*letter) == here)
        .last()
        .map_or(at, |(from, _)| from);
    let to = (after.char_indices())
        .find(|(_, letter)| kind(*letter) != here)
        .map_or(text.len(), |(to, _)| at + to);
    // In a script that puts no space between words, the one of them.
    let breaks = word_breaks(&text[from..to]);
    let next = match at < to {
        true => breaks.partition_point(|end| from + end <= at),
        false => breaks.len(),
    };
    let start = next.checked_sub(1).map_or(from, |last| from + breaks[last]);
    (start, breaks.get(next).map_or(to, |end| from + end))
}

thread_local! {
    /// What the words being drawn are selected in, the innermost last.
    static WITHIN: RefCell<Vec<Entity<Selection>>> = const { RefCell::new(Vec::new()) };
}

/// What the words being drawn are selected in, the innermost last.
pub(crate) fn around() -> Vec<Entity<Selection>> {
    WITHIN.with_borrow(Vec::clone)
}

/// Runs `f` with the words it draws selected in `around`.
pub(crate) fn within_all<R>(around: &[Entity<Selection>], f: impl FnOnce() -> R) -> R {
    let before = WITHIN.replace(around.to_vec());
    let made = f();
    WITHIN.set(before);
    made
}

/// The selection the words being drawn are in, if any.
pub(crate) fn within() -> Option<Entity<Selection>> {
    WITHIN.with_borrow(|within| within.last().cloned())
}

/// Whether a press began a selection among the words being drawn: those it goes over are read from what was drawn of them.
pub fn begun(cx: &App) -> bool {
    within().is_some_and(|selection| selection.read(cx).anchor.is_some())
}

/// Says that what has `focus`, being drawn, holds words and does nothing: a table or a block of code that scrolls, which
/// the keys reach. A press on it takes the focus, which else has a press be a control's, and selects its words all the
/// same, as on a page.
pub fn words_in(focus: &FocusHandle, cx: &mut App) {
    let Some(selection) = within() else { return };
    let holder = focus.downgrade();
    if !selection.read(cx).holders.contains(&holder) {
        selection.update(cx, |selection, _| {
            selection.holders.retain(|one| one.upgrade().is_some());
            selection.holders.push(holder);
        });
    }
}

/// Notes a run as it is placed.
pub(crate) fn placed(
    pick: &Pick,
    layout: &InlineLayout,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(selection) = within() else { return };
    let run = Run {
        pick: pick.clone(),
        layout: layout.clone(),
        bounds,
        drawn: true,
    };
    place(&selection, run.clone(), cx);
    // What is selected is read for where it is as it scrolls.
    if !selection.read(cx).is_empty() {
        window.stands_here();
    }
    let notes = selection.read(cx).notes.clone();
    window.note(&notes, move |cx| place(&selection, run.clone(), cx));
}

fn place(selection: &Entity<Selection>, run: Run, cx: &mut App) {
    let strange = selection.update(cx, |selection, _| {
        if selection.drawing {
            selection.next.push(run);
            return false;
        }
        // In a part drawn alone: it takes its own place among those of the last frame.
        match (selection.runs.iter_mut()).find(|was| was.pick.key == run.pick.key) {
            Some(was) => *was = run,
            None => return true,
        }
        selection.mark();
        false
    });
    if strange {
        // Words that weren't there: where they go among the rest is known as all of it is drawn.
        let selection = selection.clone();
        cx.defer(move |cx| selection.update(cx, |_, cx| cx.notify()));
    }
}

/// Draws all of a conversation drawn in part, by `draw`, where what is selected reaches past what is drawn and is being
/// copied: its words are read from what `draw` places, which is shown nowhere. Asked as the conversation is drawn, in its [`selectable`].
pub fn whole(window: &mut Window, cx: &mut App, draw: impl FnOnce(&mut Window, &mut App)) {
    let Some(selection) = within().filter(|selection| selection.read(cx).copying) else {
        return;
    };
    let drawn = cx.new(|_| Selection {
        drawing: true,
        // What is drawn in part itself draws all of it here too ([`copying_all`]).
        copying: true,
        ..Selection::new()
    });
    WITHIN.with_borrow_mut(|within| within.push(drawn.clone()));
    draw(window, cx);
    WITHIN.with_borrow_mut(|within| within.pop());
    let ends = {
        let selection = selection.read(cx);
        (!selection.all).then(|| (selection.anchor.clone(), selection.head.clone()))
    };
    let copied = drawn.update(cx, |drawn, cx| {
        drawn.take_frame();
        match ends {
            None => drawn.select_all(cx),
            // From one end to the other, what was never drawn between them too.
            Some((anchor, head)) => {
                let there = |end: &Option<(Place, Place)>| {
                    (end.as_ref())
                        .is_some_and(|end| (drawn.runs.iter()).any(|run| run.pick.key == end.0.run))
                };
                // One gone from the page meanwhile: what was drawn of it is copied.
                if !(there(&anchor) && there(&head)) {
                    return None;
                }
                (drawn.anchor, drawn.head) = (anchor, head);
                drawn.mark();
            }
        }
        Some(drawn.for_the_clipboard())
    });
    selection.update(cx, |selection, _| selection.whole = copied);
}

/// Whether all of what is being drawn is selected and being copied: what draws only what shows of itself draws all of it
/// then, for its words to be read.
pub fn copying_all(cx: &App) -> bool {
    within().is_some_and(|selection| selection.read(cx).copying)
}

/// The boxes of what of a run is selected, to paint under its words.
pub(crate) fn boxes(pick: &Pick, layout: &InlineLayout, cx: &App) -> Vec<Bounds<Pixels>> {
    let Some(selection) = within() else {
        return Vec::new();
    };
    (selection.read(cx).ranges_of(&pick.key).into_iter())
        .flat_map(|range| layout.bounds_of(range))
        .collect()
}

/// `child`, whose words the pointer selects in `selection`.
pub fn selectable(selection: &Entity<Selection>, child: impl IntoElement) -> Selectable {
    Selectable {
        selection: selection.clone(),
        child: child.into_any_element(),
        focus: None,
    }
}

/// See [`selectable`].
pub struct Selectable {
    selection: Entity<Selection>,
    child: AnyElement,
    focus: Option<FocusHandle>,
}

impl Selectable {
    /// The focus the child itself takes as it is pressed, as a dialog does. Taking it prevents the press's default, as
    /// what is done with the words selected does, and the words are selected all the same.
    pub fn focus(mut self, focus: &FocusHandle) -> Selectable {
        self.focus = Some(focus.clone());
        self
    }

    fn within<R>(&mut self, draw: impl FnOnce(&mut AnyElement) -> R) -> R {
        WITHIN.with_borrow_mut(|within| within.push(self.selection.clone()));
        let drawn = draw(&mut self.child);
        WITHIN.with_borrow_mut(|within| within.pop());
        drawn
    }
}

/// How far past the edge the pointer scrolls at the most, in px a frame.
const FASTEST: f32 = 24.;

impl Selectable {
    /// Scrolls what it is in while words are being selected and the pointer is held past its edge, faster the further
    /// it is, as a browser does.
    fn follow_the_pointer(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut App) {
        if !self.selection.read(cx).dragging {
            return;
        }
        let shown = hitbox.bounds.intersect(&hitbox.content_mask.bounds);
        // Scrolled or squeezed out of sight while it is held, there is no place in it to scroll at.
        if shown.size.width < px(1.) || shown.size.height < px(1.) {
            return;
        }
        let pointer = window.mouse_position();
        let past = match pointer.y {
            y if y < shown.top() => shown.top() - y,
            y if y > shown.bottom() => shown.bottom() - y,
            _ => return,
        };
        let step = (f32::from(past) / 4.).clamp(-FASTEST, FASTEST);
        let view = window.current_view();
        let selection = self.selection.clone();
        window.on_next_frame(move |window, cx| {
            if !selection.read(cx).dragging || window.mouse_position() != pointer {
                return;
            }
            let inside = Point {
                x: pointer.x.clamp(shown.left(), shown.right() - px(1.)),
                y: pointer.y.clamp(shown.top(), shown.bottom() - px(1.)),
            };
            let scrolled = ScrollEvent {
                position: inside,
                delta: ScrollDelta::Pixels(point(px(0.), px(step))),
                ..Default::default()
            };
            window.dispatch_event(PlatformInput::Scroll(scrolled), cx);
            // The scroll was said to be inside, which the window then takes for where the pointer is: it is held where
            // it was, past the edge, and selects to there.
            let held = MouseMoveEvent {
                position: pointer,
                pressed_button: Some(MouseButton::Left),
                modifiers: window.modifiers(),
            };
            window.dispatch_event(PlatformInput::MouseMove(held), cx);
            cx.notify(view);
        });
    }
}

impl Selectable {
    /// Scrolls what it is in for the end the keys moved to be in sight, as a browser does.
    fn follow_the_keys(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut App) {
        let shown = hitbox.bounds.intersect(&hitbox.content_mask.bounds);
        let past = (self.selection).update(cx, |selection, _| selection.out_of_sight(shown));
        let Some(by) = past else { return };
        let view = window.current_view();
        window.on_next_frame(move |window, cx| {
            let pointer = window.mouse_position();
            let scrolled = ScrollEvent {
                position: shown.center(),
                delta: ScrollDelta::Pixels(point(px(0.), by)),
                ..Default::default()
            };
            window.dispatch_event(PlatformInput::Scroll(scrolled), cx);
            // The scroll was said to be inside, which the window then takes for where the pointer is: it is where it was.
            let still = MouseMoveEvent {
                position: pointer,
                pressed_button: None,
                modifiers: window.modifiers(),
            };
            window.dispatch_event(PlatformInput::MouseMove(still), cx);
            cx.notify(view);
        });
    }
}

impl Element for Selectable {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.within(|child| child.request_layout(window, cx)), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        self.selection.update(cx, |selection, _| {
            selection.next.clear();
            selection.notes.empty();
            selection.drawing = true;
        });
        self.within(|child| {
            window.within_hitbox(Some(&hitbox), |window| child.prepaint(window, cx))
        });
        self.selection.update(cx, |selection, cx| {
            selection.take_frame();
            selection.drawing = false;
            if std::mem::take(&mut selection.copying) {
                let whole = selection.whole.take();
                cx.write_to_clipboard(whole.unwrap_or_else(|| selection.for_the_clipboard()));
            }
        });
        hitbox
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.selection.read(cx).is_empty() {
            crate::editing::selected(&self.selection, cx);
        }
        // Drawn again as what is selected changes.
        let view = window.current_view();
        let selection = self.selection.clone();
        window.on_mouse_event({
            let (hitbox, focus) = (hitbox.clone(), self.focus.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                if !phase.bubble() || event.button != MouseButton::Left {
                    return;
                }
                // Pressed on what is done with the words selected, they stay (`preventDefault`).
                let focused = (focus.as_ref()).is_some_and(|focus| focus.is_focused(window))
                    || (selection.read(cx).holders.iter())
                        .filter_map(WeakFocusHandle::upgrade)
                        .any(|holder| holder.is_focused(window));
                if window.default_prevented() && !focused {
                    return;
                }
                let ours = hitbox.is_hovered(window);
                // A press elsewhere in the window, with nothing selected here, draws nothing of this.
                let moved = selection.update(cx, |selection, cx| match ours {
                    true => {
                        selection.press(
                            event.position,
                            event.click_count,
                            event.modifiers.shift,
                            cx,
                        );
                        true
                    }
                    false => selection.clears(cx),
                });
                if moved {
                    cx.notify(view);
                }
            }
        });
        let selection = self.selection.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase.bubble() && event.pressed_button == Some(MouseButton::Left) {
                // Held down on something else, a card or the window's edge, the pointer selects nothing here.
                let selects = selection.update(cx, |selection, cx| {
                    if selection.dragging {
                        selection.drag(event.position, cx);
                    }
                    selection.dragging
                });
                if selects {
                    cx.notify(view);
                }
            }
        });
        let selection = self.selection.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            // Heard first, wherever it is let go.
            if phase.capture() && event.button == MouseButton::Left {
                let dragging = selection.read(cx).dragging;
                if dragging {
                    selection.update(cx, |selection, cx| selection.settle(cx));
                    cx.notify(view);
                }
            }
        });
        let selection = self.selection.clone();
        window.on_key_event(move |event: &KeyDownEvent, phase, _, cx| {
            let stroke = &event.keystroke;
            let copies = stroke.key == "c" && stroke.modifiers.secondary(cx);
            if phase.bubble() && copies && !selection.read(cx).is_empty() {
                selection.update(cx, |selection, cx| selection.copy(cx));
                cx.notify(view);
                cx.stop_propagation();
            }
        });
        self.follow_the_pointer(hitbox, window, cx);
        self.follow_the_keys(hitbox, window, cx);
        self.within(|child| child.paint(window, cx));
    }
}
/// Out of every part being drawn, after a panic in one ([`crate::panicked`]).
pub(crate) fn forget() {
    WITHIN.take();
}

#[cfg(test)]
mod tests {
    use super::word_around;

    /// What a double press takes: the word pressed, or the one just before, with its accents, and in Thai one word of a
    /// line that has no space.
    #[test]
    fn a_word_is_as_far_as_a_browser_has_it() {
        let taken = |text: &'static str, word: &str, by: usize| {
            let at = text.find(word).expect("it is in the text") + by;
            let (from, to) = word_around(text, at);
            &text[from..to]
        };
        assert_eq!(taken("Retry the call.", "the", 1), "the");
        assert_eq!(taken("Retry the call.", "call", 4), "call");
        assert_eq!(
            taken("re\u{301}sume\u{301} it", "re", 0),
            "re\u{301}sume\u{301}"
        );
        assert_eq!(taken("เขียนบันทึกการ ใหม่", "บันทึก", 3), "บันทึก");
        assert_eq!(taken("เขียนบันทึกการ ใหม่", "เขียน", 0), "เขียน");
        assert_eq!(taken("เขียนบันทึกการ", "การ", 9), "การ");
    }
}
