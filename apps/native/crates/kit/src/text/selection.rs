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

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    ops::Range,
    rc::Rc,
};

use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, Element, ElementId, Entity,
    FocusHandle, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, IntoElement,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, SharedString, Window, point, px,
};

use super::inline::InlineLayout;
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
    /// What was first pressed, as far as it selects alone (a letter's edge, a word, a paragraph).
    anchor: Option<(Place, Place)>,
    /// Where the pointer has it now.
    head: Option<(Place, Place)>,
    by: By,
    dragging: bool,
    /// Whether all there is was selected, drawn or not: what is drawn from then on is too.
    all: bool,
    /// Asked to copy all there is, once the next frame has drawn it.
    copying: bool,
    /// All there is, drawn for the copy ([`whole`]).
    whole: Option<String>,
    /// What is selected, stretch by stretch, in the document's order: worked out as either changes.
    marked: Vec<Leaf>,
    /// What takes the keys as the words are pressed.
    keys: Option<FocusHandle>,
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
        self.dragging = false;
        self.all = false;
        if self.anchor.take().is_some() | self.head.take().is_some() {
            self.runs.retain(|run| run.drawn);
            self.mark();
            cx.notify();
        }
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

    /// The words selected, plain, as a browser copies them: a line for each block, and a blank one after a paragraph or
    /// a heading.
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
                text.push_str(if left { "\n\n" } else { "\n" });
            }
            let words = self.runs[leaf.run].layout.text();
            text.push_str(words.get(leaf.range.clone()).unwrap_or_default());
            last = Some(leaf.run);
        }
        text.replace('\u{fffc}', "")
    }

    /// The box around what is selected of what is on the page, in the window.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        (self.marked.iter())
            .filter(|leaf| self.runs[leaf.run].drawn)
            .flat_map(|leaf| self.runs[leaf.run].layout.letters_of(leaf.range.clone()))
            .reduce(|all, one| all.union(&one))
    }

    /// Puts the words selected on the clipboard; all there is once the next frame has drawn what isn't drawn, which who
    /// asks has the window draw.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        if self.all {
            self.copying = true;
            cx.notify();
            return;
        }
        let text = self.text();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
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
        // `apart` for the outermost: rows copied from the last frame stand in that frame's document and those drawn
        // again in this one's, so one between two others keeps its place between them.
        fn inside<'a>(
            within: &'a mut Vec<Said>,
            standing: &Standing,
            apart: bool,
        ) -> &'a mut Vec<Said> {
            let same = |said: &Said| matches!(said, Said::Element { standing: own, .. } if own.key == standing.key);
            let found = match apart {
                true => (within.last()).is_some_and(same).then(|| within.len() - 1),
                false => within.iter().rposition(same),
            };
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

    fn selected(&self) -> Vec<Leaf> {
        let (Some(anchor), Some(head)) = (&self.anchor, &self.head) else {
            return Vec::new();
        };
        let leaves = self.leaves();
        let spot = |place: &Place| {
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
        };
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
        if self.is_empty() {
            (self.anchor, self.head) = (None, None);
            self.mark();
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

/// The word `at` is in, or the space between two.
fn word_around(text: &str, at: usize) -> (usize, usize) {
    let kind = |letter: char| match letter {
        letter if letter.is_alphanumeric() || letter == '_' => 0,
        letter if letter.is_whitespace() => 1,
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
    (from, to)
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

/// Notes a run as it is placed.
pub(crate) fn placed(pick: &Pick, layout: &InlineLayout, bounds: Bounds<Pixels>, cx: &mut App) {
    let Some(selection) = within() else { return };
    let run = Run {
        pick: pick.clone(),
        layout: layout.clone(),
        bounds,
        drawn: true,
    };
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
        cx.defer(move |cx| selection.update(cx, |_, cx| cx.notify()));
    }
}

/// `part`, a kept part of what is drawn in a [`selectable`] ([`crate::css::kept`]), whose words go on being selected with
/// those around it while it is copied from the last frame. `drawn` is set each time the part is drawn anew.
pub fn kept_words(
    id: impl Into<ElementId>,
    drawn: Rc<Cell<bool>>,
    part: impl IntoElement,
) -> KeptWords {
    KeptWords {
        id: id.into(),
        drawn,
        part: part.into_any_element(),
    }
}

/// See [`kept_words`]. It is laid out as the part is, with no box of its own.
pub struct KeptWords {
    id: ElementId,
    drawn: Rc<Cell<bool>>,
    part: AnyElement,
}

impl Element for KeptWords {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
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
        self.drawn.set(false);
        (self.part.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let selection = within().filter(|selection| selection.read(cx).drawing);
        let before = (selection.as_ref()).map_or(0, |selection| selection.read(cx).next.len());
        self.part.prepaint(window, cx);
        let (Some(selection), Some(id)) = (selection, id) else {
            return;
        };
        let drawn = self.drawn.get();
        window.with_element_state(id, |keys: Option<Rc<[ElementId]>>, _| {
            let keys = match keys {
                Some(keys) if !drawn => {
                    selection.update(cx, |selection, _| {
                        let was = (selection.runs.iter())
                            .filter(|run| keys.contains(&run.pick.key))
                            .cloned()
                            .collect::<Vec<_>>();
                        selection.next.extend(was);
                    });
                    keys
                }
                _ => (selection.read(cx).next[before..].iter())
                    .map(|run| run.pick.key.clone())
                    .collect(),
            };
            ((), keys)
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.part.paint(window, cx);
    }
}

/// Draws all of a conversation drawn in part, by `draw`, where all of it is selected and being copied: its words are read
/// from what `draw` places, which is shown nowhere. Asked as the conversation is drawn, in its [`selectable`].
pub fn whole(window: &mut Window, cx: &mut App, draw: impl FnOnce(&mut Window, &mut App)) {
    let Some(selection) = within().filter(|selection| selection.read(cx).copying) else {
        return;
    };
    let drawn = cx.new(|_| Selection {
        drawing: true,
        ..Selection::new()
    });
    WITHIN.with_borrow_mut(|within| within.push(drawn.clone()));
    draw(window, cx);
    WITHIN.with_borrow_mut(|within| within.pop());
    let text = drawn.update(cx, |drawn, cx| {
        drawn.take_frame();
        drawn.select_all(cx);
        drawn.text()
    });
    selection.update(cx, |selection, _| selection.whole = Some(text));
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
                let text = whole.unwrap_or_else(|| selection.text());
                cx.write_to_clipboard(ClipboardItem::new_string(text));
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
                let focused = (focus.as_ref()).is_some_and(|focus| focus.is_focused(window));
                if window.default_prevented() && !focused {
                    return;
                }
                let ours = hitbox.is_hovered(window);
                selection.update(cx, |selection, cx| match ours {
                    true => selection.press(
                        event.position,
                        event.click_count,
                        event.modifiers.shift,
                        cx,
                    ),
                    false => selection.clear(cx),
                });
                cx.notify(view);
            }
        });
        let selection = self.selection.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase.bubble() && event.pressed_button == Some(MouseButton::Left) {
                selection.update(cx, |selection, cx| {
                    if selection.dragging {
                        selection.drag(event.position, cx);
                    }
                });
                cx.notify(view);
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
        self.within(|child| child.paint(window, cx));
    }
}
