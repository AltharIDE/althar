//! Parts of a frame drawn again from what the last frame drew of them.
//!
//! A [`Kept`] element is drawn anew only when what it is drawn from isn't the same: its key, which its maker says holds
//! everything it reads that isn't an entity; an entity it read, as anything in it notified; the text style, the clip, the
//! place it is drawn in. Otherwise its layout nodes are kept as they were laid out, so the layout around it neither knows
//! nor changes, and its hitboxes, listeners, primitives and accessibility nodes are copied from the last frame.
//!
//! It is a view of its own to what is inside it: a hover, a transition or a caret there draws it alone, and what is around
//! it, itself kept elsewhere, is not drawn. Moved, as a row of a list that scrolls, it is drawn where it comes to be.
//!
//! What is drawn from the last frame may hold parts kept in it. They aren't visited, so the frame carries a record of where
//! each is in it ([`Records`]), moved along with the copy: any of them can be drawn from there once what is around it is
//! drawn anew. [`crate::Entity::cached`] keeps its views by the same records.

use crate::{
    AnyElement, App, AppContext as _, Bounds, ContentMask, Corners, Element, ElementId, Entity,
    EntityId, FocusId, GlobalElementId, HitboxId, InspectorElementId, IntoElement, LayoutId,
    PaintScale, Pixels, Point, Render, TextStyle, Window,
    window::{InputModality, PaintIndex, PrepaintStateIndex},
};
use gpui_util::collections::{FxHashMap, FxHashSet};
use smallvec::SmallVec;
use std::{any::TypeId, cell::RefCell, ops::Range, rc::Rc, sync::OnceLock, time::Instant};

/// `draw`'s element, drawn again only when `key` isn't the one it was last drawn from, or something it read changed.
///
/// `key` holds all that `draw` reads and that isn't an entity of GPUI's: what it closes over, and what that says now. An
/// entity it reads is seen to change by its `notify`; a global isn't, and neither is state shared some other way.
/// `id` is its own among what is beside it, as an element's.
pub fn kept<K, E>(
    id: impl Into<ElementId>,
    key: K,
    draw: impl FnOnce(&mut Window, &mut App) -> E + 'static,
) -> Kept<K>
where
    K: PartialEq + 'static,
    E: IntoElement,
{
    Kept {
        id: id.into(),
        view: None,
        key: Some(key),
        draw: Some(Box::new(|window, cx| draw(window, cx).into_any_element())),
    }
}

impl<V: Render> Entity<V> {
    /// The view, drawn again only when it is notified, or something it read is ([`kept`]). Unlike [`Self::cached`] it takes
    /// its own size. What it reads that isn't an entity has to notify it as it changes.
    pub fn kept(self) -> Kept<()> {
        self.kept_by(())
    }

    /// [`Self::kept`], and drawn again when `key` isn't the one it was last drawn with: what what holds it says of it.
    pub fn kept_by<K: PartialEq + 'static>(self, key: K) -> Kept<K> {
        let id = self.entity_id();
        Kept {
            id: ElementId::View(id),
            view: Some(id),
            key: Some(key),
            draw: Some(Box::new(move |window, cx| {
                self.update(cx, |view, cx| view.render(window, cx).into_any_element())
            })),
        }
    }
}

type Draw = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// See [`kept`].
pub struct Kept<K> {
    id: ElementId,
    /// The view it draws, where it is one's; otherwise it is a view of its own.
    view: Option<EntityId>,
    key: Option<K>,
    draw: Option<Draw>,
}

/// What a kept part is to the views around it, where it stands for no other.
struct Own;

/// What a kept part was last drawn from, and what it left.
pub struct Held<K> {
    own: Option<Entity<Own>>,
    key: Option<K>,
    record: RecordId,
    text_style: TextStyle,
    rem_size: Pixels,
    layout: LayoutId,
    /// The layout nodes it asked for.
    nodes: Rc<[LayoutClaim]>,
    /// The element states read as its layout was asked for, which keep for as long as it does.
    states: Rc<[(GlobalElementId, TypeId)]>,
    accessed: FxHashSet<EntityId>,
    /// What it read as its layout was asked for.
    laid: Reads,
    drawn: Option<Drawn>,
    /// What was read by what it put over the window (`deferred`), which is drawn after it.
    over: Over,
    /// What it was last painted by, and whether that was something else the time before: then it is drawn anew until that
    /// stays, rather than drawn from the last frame and found to be otherwise in each.
    painted: Option<Painted>,
    restless: bool,
}

/// What is read by what a part puts over the window, drawn once the rest is: it is as much the part's as what is in its place.
#[derive(Clone, Default)]
pub(crate) struct Over(Rc<RefCell<(FxHashSet<EntityId>, Reads)>>);

impl Over {
    pub(crate) fn add(&self, accessed: &FxHashSet<EntityId>, reads: &Reads) {
        let mut over = self.0.borrow_mut();
        over.0.extend(accessed.iter().copied());
        over.1.add(reads);
    }
}

/// What a part's prepaint and paint went by, beside what the part is.
pub(crate) struct Drawn {
    pub(crate) place: Place,
    pub(crate) painted: Painted,
    pub(crate) reads: Reads,
    /// The layout nodes asked for as it was prepainted: a list's rows, laid out one by one.
    pub(crate) nodes: Rc<[LayoutClaim]>,
}

/// Where a part is, and what it is drawn through there.
#[derive(Clone, PartialEq)]
pub(crate) struct Place {
    bounds: Bounds<Pixels>,
    offset: Point<Pixels>,
    content_mask: ContentMask<Pixels>,
    rounded_mask: Option<(Bounds<Pixels>, Corners<Pixels>)>,
    text_style: TextStyle,
    rem_size: Pixels,
    paint_scale: PaintScale,
    opacity: (u32, u32),
}

/// What is only known as a part is painted: how opaque what is around it is, and whether something turns, tints or cuts it.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Painted {
    /// By bits, so that a NaN is itself.
    pub(crate) opacity: (u32, u32),
    pub(crate) through: crate::scene::PaintedThrough,
}

/// What a part read as it was drawn that says nothing as it changes.
#[derive(Clone, Default)]
pub(crate) struct Reads {
    /// What it asked whether the pointer is over, and the answer: known again once a frame is prepainted.
    hovers: Vec<(HitboxId, bool)>,
    /// What it asked of the window, and the answers: they are known again before anything is drawn.
    asked: Vec<(Asked, bool)>,
    /// Whether each of the rest is still what it was: how far a box is scrolled, which whoever holds its handle can change.
    still: Vec<Rc<dyn Fn() -> bool>>,
}

/// What is asked of a window as something is drawn, whose answer changes with no word to who asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Whether an element has the focus, holds what has it, or is in what has it.
    Is(FocusId),
    Contains(FocusId),
    Within(FocusId),
    /// Whether the person last pressed a key, or touched the screen.
    Keyboard,
    Touch,
}

impl Reads {
    pub(crate) fn add(&mut self, other: &Reads) {
        self.hovers.extend_from_slice(&other.hovers);
        self.asked.extend_from_slice(&other.asked);
        self.still.extend(other.still.iter().cloned());
    }
}

impl Place {
    pub(crate) fn of(bounds: Bounds<Pixels>, window: &Window) -> Place {
        Place {
            bounds,
            offset: window.element_offset(),
            content_mask: window.content_mask(),
            rounded_mask: window.rounded_mask,
            text_style: window.text_style(),
            rem_size: window.rem_size(),
            paint_scale: window.paint_scale(),
            opacity: window.opacity_bits(),
        }
    }
}

/// A layout node an element asked for, and under which path.
pub(crate) type LayoutClaim = (crate::PathHash, LayoutId);

/// Which part a record is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RecordId(u64);

/// Where a kept part is in a frame.
#[derive(Clone)]
pub(crate) struct Record {
    id: RecordId,
    prepaint: Range<PrepaintStateIndex>,
    /// None until it is painted.
    paint: Option<Range<PaintIndex>>,
    /// Where it was painted in the last frame, while what it was copied with isn't painted yet.
    was: Option<Range<PaintIndex>>,
}

/// The kept parts of a frame, each before those in it.
#[derive(Default)]
pub(crate) struct Records {
    all: Vec<Record>,
    by_id: FxHashMap<RecordId, usize>,
}

impl Records {
    pub(crate) fn len(&self) -> usize {
        self.all.len()
    }

    pub(crate) fn clear(&mut self) {
        self.all.clear();
        self.by_id.clear();
    }

    /// Forgets the records from `len` on, and says which of them were copied from the last frame.
    pub(crate) fn truncate(&mut self, len: usize) -> SmallVec<[RecordId; 4]> {
        let mut copied = SmallVec::new();
        for record in self.all.drain(len..) {
            self.by_id.remove(&record.id);
            if record.was.is_some() {
                copied.push(record.id);
            }
        }
        copied
    }

    fn get(&self, id: RecordId) -> Option<&Record> {
        self.by_id.get(&id).map(|at| &self.all[*at])
    }

    fn get_mut(&mut self, id: RecordId) -> Option<&mut Record> {
        self.by_id.get(&id).map(|at| &mut self.all[*at])
    }

    fn add(&mut self, record: Record) {
        self.by_id.insert(record.id, self.all.len());
        self.all.push(record);
    }

    /// Takes the records of `from` in `range`, prepainted where they were in a stretch that began at `was` and begins at
    /// `now`; or none, and those parts are drawn anew, where the copy isn't the stretch it is of.
    pub(crate) fn copy(
        &mut self,
        from: &Records,
        range: Range<usize>,
        was: &PrepaintStateIndex,
        now: &PrepaintStateIndex,
    ) {
        for record in &from.all[range] {
            self.add(Record {
                id: record.id,
                prepaint: record.prepaint.start.moved(was, now)
                    ..record.prepaint.end.moved(was, now),
                paint: None,
                was: record.paint.clone(),
            });
        }
    }

    /// The records in `range` were copied with a stretch painted from `was` in the last frame, and now from `now`.
    pub(crate) fn painted(&mut self, range: Range<usize>, was: &PaintIndex, now: &PaintIndex) {
        for record in &mut self.all[range] {
            if let Some(paint) = record.was.take() {
                record.paint = Some(paint.start.moved(was, now)..paint.end.moved(was, now));
            }
        }
    }

    /// The records in `range` say nothing of where they are: their parts are drawn anew the next time.
    pub(crate) fn lose(&mut self, range: Range<usize>) {
        for record in &mut self.all[range] {
            (record.paint, record.was) = (None, None);
        }
    }
}

/// What a window keeps from frame to frame of what is kept in it.
#[derive(Default)]
pub(crate) struct Keeping {
    next: u64,
    /// The parts copied from the last frame into a stretch then thrown away, to be prepainted again: their listeners went
    /// with it, so they are drawn anew.
    pub(crate) spent: SmallVec<[RecordId; 4]>,
    /// The entities notified since the last frame, views or not.
    pub(crate) notified: FxHashSet<EntityId>,
    /// The parts that turned out, as they were painted from the last frame, to have to be drawn anew.
    pub(crate) again: SmallVec<[EntityId; 2]>,
    /// How many parts were drawn anew, and how many from the last frame, since the window opened.
    pub(crate) counts: (usize, usize),
    /// Whether what is prepainted now had something kept in it drawn anew where it was moved to, for each part open.
    moved_in: Vec<bool>,
    /// What each part being drawn read, the innermost last.
    reads: RefCell<Vec<Reads>>,
    /// What each part being prepainted puts over the window, the innermost last.
    overs: Vec<Over>,
}

impl Keeping {
    /// Has what is put over the window now be from `overs`; what it was from before.
    pub(crate) fn put_from(&mut self, overs: impl IntoIterator<Item = Over>) -> Vec<Over> {
        std::mem::replace(&mut self.overs, overs.into_iter().collect())
    }
}

impl Window {
    /// How many kept parts ([`kept`]) this window has drawn anew, and how many from the last frame.
    pub fn kept_counts(&self) -> (usize, usize) {
        self.keeping.counts
    }

    /// Whether the frame is drawn whole: nothing in it from the last one.
    pub(crate) fn draws_whole(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if self.painted_text.is_some() {
            return true;
        }
        self.refreshing
    }

    pub(crate) fn new_record(&mut self) -> RecordId {
        self.keeping.next += 1;
        RecordId(self.keeping.next)
    }

    /// Whether the view `view`, which read `accessed` as it was drawn, has to be drawn anew for what was notified.
    pub(crate) fn has_changed(&self, view: EntityId, accessed: &FxHashSet<EntityId>) -> bool {
        self.dirty_views.contains(&view)
            || match self.keeping.notified.len() < accessed.len() {
                true => (self.keeping.notified.iter()).any(|entity| accessed.contains(entity)),
                false => accessed
                    .iter()
                    .any(|entity| self.keeping.notified.contains(entity)),
            }
    }

    /// Whether the last frame has the part `id` whole, to draw it from.
    pub(crate) fn has_record(&self, id: RecordId) -> bool {
        !self.keeping.spent.contains(&id)
            && (self.rendered_frame.records.get(id)).is_some_and(|record| record.paint.is_some())
    }

    /// Prepaints the part `id` as the last frame has it.
    pub(crate) fn prepaint_from_record(&mut self, id: RecordId) {
        let Some(record) = self.rendered_frame.records.get(id) else {
            debug_assert!(false, "a part with no record is drawn anew");
            return;
        };
        self.reuse_prepaint(record.prepaint.clone());
    }

    /// Paints the part `id` as the last frame has it.
    pub(crate) fn paint_from_record(&mut self, id: RecordId) {
        let Some(record) = self.next_frame.records.get(id) else {
            debug_assert!(false, "a part prepainted has its record");
            return;
        };
        let records = record.prepaint.start.records_index..record.prepaint.end.records_index;
        let Some(was) = record.was.clone() else {
            return;
        };
        self.reuse_paint(was, records);
    }

    /// Prepaints the part `id` anew.
    pub(crate) fn prepaint_recorded<R>(
        &mut self,
        id: RecordId,
        prepaint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let start = self.prepaint_index();
        self.next_frame.records.add(Record {
            id,
            prepaint: start.clone()..start,
            paint: None,
            was: None,
        });
        let result = prepaint(self);
        let end = self.prepaint_index();
        if let Some(record) = self.next_frame.records.get_mut(id) {
            record.prepaint.end = end;
        }
        result
    }

    /// Paints the part `id` anew.
    pub(crate) fn paint_recorded(&mut self, id: RecordId, paint: impl FnOnce(&mut Self)) {
        let start = self.paint_index();
        paint(self);
        let end = self.paint_index();
        if let Some(record) = self.next_frame.records.get_mut(id) {
            record.paint = Some(start..end);
        }
    }

    /// What a part is painted by now.
    pub(crate) fn painted_by(&self) -> Painted {
        Painted {
            opacity: self.opacity_bits(),
            through: self.next_frame.scene.paints_through(),
        }
    }

    /// Runs `draw`, and what it read.
    pub(crate) fn reading<R>(&mut self, draw: impl FnOnce(&mut Self) -> R) -> (R, Reads) {
        self.keeping.reads.get_mut().push(Reads::default());
        let result = draw(self);
        let reads = self.keeping.reads.get_mut().pop().unwrap_or_default();
        self.has_read(&reads);
        (result, reads)
    }

    /// Prepaints a part, `over` hearing what it puts over the window.
    pub(crate) fn putting_over<R>(
        &mut self,
        over: &Over,
        prepaint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.keeping.overs.push(over.clone());
        let result = prepaint(self);
        self.keeping.overs.pop();
        result
    }

    /// The parts being prepainted, for what is put over the window from them.
    pub(crate) fn puts_over(&self) -> SmallVec<[Over; 2]> {
        self.keeping.overs.iter().cloned().collect()
    }

    /// Whether anything read by what was put over the window changed.
    pub(crate) fn has_changed_over(&self, over: &Over) -> bool {
        let over = over.0.borrow();
        (over.0.iter()).any(|entity| self.keeping.notified.contains(entity)) || !self.still(&over.1)
    }

    /// What is drawn now read `reads`, through what is in it.
    pub(crate) fn has_read(&mut self, reads: &Reads) {
        if let Some(around) = self.keeping.reads.get_mut().last_mut() {
            around.add(reads);
        }
    }

    /// Whether the pointer is over `hitbox` was asked, and answered.
    pub(crate) fn asked_hover(&self, hitbox: HitboxId, over: bool) {
        if self.invalidator.is_painting()
            && let Some(reads) = self.keeping.reads.borrow_mut().last_mut()
        {
            reads.hovers.push((hitbox, over));
        }
    }

    /// Answers `asked`, for what is drawn by it to be drawn anew once the answer is another.
    pub(crate) fn asked_focus(&self, asked: Asked) -> bool {
        let answer = self.answer(asked);
        if !self.invalidator.not_drawing()
            && let Ok(mut reads) = self.keeping.reads.try_borrow_mut()
            && let Some(reads) = reads.last_mut()
            && reads.asked.last() != Some(&(asked, answer))
        {
            reads.asked.push((asked, answer));
        }
        answer
    }

    fn answer(&self, asked: Asked) -> bool {
        let tree = &self.rendered_frame.dispatch_tree;
        let focus = self.focus;
        match asked {
            Asked::Is(id) => focus == Some(id),
            Asked::Contains(id) => focus.is_some_and(|focus| tree.focus_contains(id, focus)),
            Asked::Within(id) => focus.is_some_and(|focus| tree.focus_contains(focus, id)),
            Asked::Keyboard => self.last_input_modality == InputModality::Keyboard,
            Asked::Touch => self.last_input_modality == InputModality::Touch,
        }
    }

    /// Something is drawn by what `still` says is as it was: a kept part drawn from it is drawn anew once it isn't.
    pub(crate) fn drawn_by(&mut self, still: impl Fn() -> bool + 'static) {
        if let Some(reads) = self.keeping.reads.get_mut().last_mut() {
            reads.still.push(Rc::new(still));
        }
    }

    /// Whether everything a part read is as it was, but for the pointer.
    pub(crate) fn still(&self, reads: &Reads) -> bool {
        (reads.asked.iter()).all(|(asked, answer)| self.answer(*asked) == *answer)
            && reads.still.iter().all(|still| still())
    }

    /// Whether the pointer is over what it was over, of what a part asked of it.
    pub(crate) fn hovers_as(&self, reads: &Reads, over: &Over) -> bool {
        self.hovers_as_read(reads) && self.hovers_as_read(&over.0.borrow().1)
    }

    fn hovers_as_read(&self, reads: &Reads) -> bool {
        (reads.hovers.iter()).all(|(hitbox, over)| hitbox.is_hovered_now(self) == *over)
    }

    /// The parts that turned out to have to be drawn anew, as the frame was painted.
    pub(crate) fn take_drawn_again(&mut self) -> SmallVec<[EntityId; 2]> {
        std::mem::take(&mut self.keeping.again)
    }

    /// Has the view `view` drawn anew before the frame shows.
    pub(crate) fn draw_again(&mut self, view: EntityId) {
        self.keeping.again.push(view);
    }
}

impl<K: PartialEq + 'static> Held<K> {
    /// Whether what `kept` would draw is what was drawn, as far as is known before it is laid out.
    fn stands(&self, view: EntityId, key: &K, window: &Window) -> bool {
        !window.draws_whole()
            && !self.restless
            && self.key.as_ref() == Some(key)
            && !window.has_changed(view, &self.accessed)
            && !window.has_changed_over(&self.over)
            && window.still(&self.laid)
            && self.rem_size == window.rem_size()
            && self.text_style == window.text_style()
            && (self.drawn.as_ref()).is_some_and(|drawn| window.still(&drawn.reads))
            && window.has_record(self.record)
    }
}

/// A kept part between its layout and its prepaint.
#[doc(hidden)]
pub struct Laid {
    layout: LayoutId,
    /// Drawn anew; none where it stands as it was.
    element: Option<AnyElement>,
}

impl<K: PartialEq + 'static> Kept<K> {
    /// Draws the part anew, and asks for its layout.
    fn draw(
        &mut self,
        view: EntityId,
        window: &mut Window,
        cx: &mut App,
    ) -> (AnyElement, LayoutId, FxHashSet<EntityId>, Reads) {
        let draw = self.draw.take().expect("a part is drawn once a frame");
        window.keeping.counts.0 += 1;
        let (((element, layout), accessed), reads) = window.reading(|window| {
            cx.detect_accessed_entities(|cx| {
                window.with_rendered_view(view, |window| {
                    let mut element = draw(window, cx);
                    let layout = element.request_layout(window, cx);
                    (element, layout)
                })
            })
        });
        (element, layout, accessed, reads)
    }
}

impl<K: PartialEq + 'static> Element for Kept<K> {
    type RequestLayoutState = Laid;
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Laid) {
        let id = id.expect("a kept part has an id");
        let laid = window.with_element_state(id, |held: Option<Held<K>>, window| {
            let restless = held.as_ref().is_some_and(|held| held.restless);
            let painted =
                (held.as_ref()).and_then(|held| Some(held.drawn.as_ref()?.painted.clone()));
            let own = match (self.view, held.as_ref().and_then(|held| held.own.clone())) {
                (Some(_), _) => None,
                (None, Some(own)) => Some(own),
                (None, None) => Some(cx.new(|_| Own)),
            };
            let view = self
                .view
                .or(own.as_ref().map(Entity::entity_id))
                .expect("it is a view, or stands for one");
            // Notified, it is heard only if the frame read it.
            cx.entities.extend_accessed([view]);
            let key = self.key.take().expect("a part is laid out once a frame");
            if let Some(mut held) = held
                && held.stands(view, &key, window)
                && !window.is_inspector_picking(cx)
                && window.keep_layout(&held.nodes)
            {
                window.keep_element_states(&held.states);
                window.has_read(&held.laid);
                cx.entities.extend_accessed(held.accessed.iter().copied());
                held.key = Some(key);
                let laid = Laid {
                    layout: held.layout,
                    element: None,
                };
                return (laid, held);
            }
            let (nodes, states) = (window.layout_claims(), window.element_states_read());
            let (element, layout, accessed, laid) = self.draw(view, window, cx);
            let held = Held {
                own,
                key: Some(key),
                record: window.new_record(),
                text_style: window.text_style(),
                rem_size: window.rem_size(),
                layout,
                nodes: window.layout_claims_from(nodes),
                states: window.element_states_from(states),
                accessed,
                laid,
                drawn: None,
                over: Over::default(),
                restless,
                painted,
            };
            let laid = Laid {
                layout,
                element: Some(element),
            };
            (laid, held)
        });
        (laid.layout, laid)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Laid,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let id = id.expect("a kept part has an id");
        window.with_element_state(id, |held: Option<Held<K>>, window| {
            let mut held = held.expect("it was laid out");
            let view = (self.view)
                .or(held.own.as_ref().map(Entity::entity_id))
                .expect("it is a view, or stands for one");
            window.set_view_id(view);
            let place = Place::of(bounds, window);
            let mut element = laid.element.take();
            if element.is_none() {
                if let Some(drawn) = &held.drawn
                    && drawn.place == place
                {
                    window.keeping.counts.1 += 1;
                    window.prepaint_from_record(held.record);
                    window.keep_layout(&drawn.nodes);
                    window.has_read(&drawn.reads);
                    return (None, held);
                }
                // Moved, or cut otherwise: drawn anew, on the layout it kept.
                let input = window.laid_out_with(laid.layout);
                window.let_go_of_layout(&held.nodes);
                let (nodes, states) = (window.layout_claims(), window.element_states_read());
                let (drawn, layout, accessed, reads) = self.draw(view, window, cx);
                held.laid = reads;
                window.lay_out_in_place(laid.layout, layout, input, cx);
                held.layout = layout;
                held.nodes = window.layout_claims_from(nodes);
                held.states = window.element_states_from(states);
                held.accessed = accessed;
                held.record = window.new_record();
                held.over = Over::default();
                for moved in &mut window.keeping.moved_in {
                    *moved = true;
                }
                element = Some(drawn);
            }
            let mut element = element.expect("it is drawn anew");
            window.keeping.moved_in.push(false);
            let nodes = window.layout_claims();
            let (((), accessed), reads) = window.reading(|window| {
                cx.detect_accessed_entities(|cx| {
                    window.with_rendered_view(view, |window| {
                        window.putting_over(&held.over, |window| {
                            window.prepaint_recorded(held.record, |window| {
                                element.prepaint(window, cx);
                            });
                        });
                    });
                })
            });
            held.accessed.extend(accessed);
            // The layout nodes it asked for aren't all it has now: they can't be kept for it.
            if window.keeping.moved_in.pop() == Some(true) {
                held.key = None;
            }
            held.drawn = Some(Drawn {
                place,
                painted: Painted::default(),
                reads,
                nodes: window.layout_claims_from(nodes),
            });
            (Some(element), held)
        })
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _laid: &mut Laid,
        element: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let id = id.expect("a kept part has an id");
        window.with_element_state(id, |held: Option<Held<K>>, window| {
            let mut held = held.expect("it was prepainted");
            let view = (self.view)
                .or(held.own.as_ref().map(Entity::entity_id))
                .expect("it is a view, or stands for one");
            let painted = window.painted_by();
            match element {
                Some(element) => {
                    let (((), accessed), reads) = window.reading(|window| {
                        cx.detect_accessed_entities(|cx| {
                            window.with_rendered_view(view, |window| {
                                window.paint_recorded(held.record, |window| {
                                    element.paint(window, cx);
                                });
                            });
                        })
                    });
                    held.accessed.extend(accessed);
                    if let Some(drawn) = &mut held.drawn {
                        drawn.painted = painted.clone();
                        drawn.reads.add(&reads);
                    }
                    held.restless &= held.painted.as_ref() != Some(&painted);
                    held.painted = Some(painted);
                }
                None => {
                    window.paint_from_record(held.record);
                    // What it was painted by is known only now: painted by something else, it is drawn anew.
                    let same = (held.drawn.as_ref()).is_some_and(|drawn| drawn.painted == painted);
                    let over = (held.drawn.as_ref())
                        .is_some_and(|drawn| window.hovers_as(&drawn.reads, &held.over));
                    held.restless |= !same;
                    if !(same && over) {
                        held.key = None;
                        window.draw_again(view);
                    }
                }
            }
            ((), held)
        })
    }
}

/// How long each phase of a frame took, and how much of it was drawn anew: said as `GPUI_MEASUREMENTS` asks for how long
/// a frame took.
pub(crate) struct Phases(Option<([Instant; 4], usize, (usize, usize))>);

impl Phases {
    pub(crate) fn begin(window: &Window) -> Phases {
        static SAID: OnceLock<bool> = OnceLock::new();
        let said = *SAID.get_or_init(|| {
            std::env::var("GPUI_MEASUREMENTS").is_ok_and(|said| said == "1" || said == "true")
        });
        Phases(said.then(|| ([Instant::now(); 4], 0, window.keeping.counts)))
    }

    pub(crate) fn next(&mut self) {
        if let Some((at, phase, _)) = &mut self.0 {
            *phase += 1;
            at[*phase] = Instant::now();
        }
    }

    pub(crate) fn end(mut self, window: &Window) {
        self.next();
        let Some((at, _, (anew, kept))) = self.0 else {
            return;
        };
        let (now, whole) = (window.keeping.counts, window.refreshing);
        eprintln!(
            "frame phases: asked {:?}, laid out {:?}, painted {:?}; {} parts anew, {} kept{}",
            at[1] - at[0],
            at[2] - at[1],
            at[3] - at[2],
            now.0 - anew,
            now.1 - kept,
            if whole { ", whole" } else { "" },
        );
    }
}

/// What a frame shows and hears, as far as a test can compare it with another's.
#[cfg(any(test, feature = "test-support"))]
struct Seen(Vec<(&'static str, Vec<String>)>);

#[cfg(any(test, feature = "test-support"))]
impl Window {
    fn seen(&self) -> Seen {
        fn said<T: std::fmt::Debug>(all: &[T]) -> Vec<String> {
            all.iter().map(|one| format!("{one:?}")).collect()
        }
        let frame = &self.rendered_frame;
        let scene = &frame.scene;
        let mut hears = said(
            &(frame.hitboxes.iter())
                .map(|hitbox| (hitbox.bounds, hitbox.content_mask, hitbox.behavior))
                .collect::<Vec<_>>(),
        );
        hears.push(format!(
            "{} pointer listeners, {} tooltips, {} deferred, {} controls, {} tab stops, focus {:?}",
            frame.mouse_listeners.len(),
            frame.tooltip_requests.len(),
            frame.deferred_draws.len(),
            frame.window_control_hitboxes.len(),
            frame.tab_stops.tab_stop_count(),
            frame.focus,
        ));
        Seen(vec![
            ("quad", said(&scene.quads)),
            ("shadow", said(&scene.shadows)),
            ("underline", said(&scene.underlines)),
            ("glyph", said(&scene.monochrome_sprites)),
            ("glyph", said(&scene.subpixel_sprites)),
            ("picture", said(&scene.polychrome_sprites)),
            ("hitbox", hears),
            ("node", self.a11y.said()),
        ])
    }

    /// Draws the frame twice: from the last one where it can be, and then whole, and says the first thing that isn't the
    /// same. None where nothing is stale, or what differs moves by the clock: it isn't in two whole frames in turn either.
    pub fn stale_in_frame(&mut self, cx: &mut App) -> Option<String> {
        self.draw(cx).clear(cx);
        let kept = self.seen();
        self.refresh_whole();
        self.draw(cx).clear(cx);
        let whole = self.seen();
        for ((what, kept), (_, whole)) in kept.0.iter().zip(&whole.0) {
            let differs =
                (0..kept.len().max(whole.len())).find(|at| kept.get(*at) != whole.get(*at));
            if let Some(at) = differs {
                self.refresh_whole();
                self.draw(cx).clear(cx);
                let again = self.seen();
                let again = again.0.iter().find(|(kind, all)| {
                    kind == what && all.get(at) == whole.get(at) && all.len() == whole.len()
                });
                if again.is_none() {
                    return None;
                }
                return Some(format!(
                    "{what} {at} of {} is {:?}, and drawn whole, of {}, {:?}",
                    kept.len(),
                    kept.get(at),
                    whole.len(),
                    whole.get(at)
                ));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        self as gpui, Context, FocusHandle, InteractiveElement, Modifiers, ParentElement, Role,
        SharedString, StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext,
        deferred, div, point, px, rgb, size,
    };
    use std::cell::Cell;

    /// Rows, each kept by its words, under a line of the view's own.
    struct Rows {
        words: Vec<SharedString>,
        drawn: Rc<RefCell<Vec<usize>>>,
        above: Pixels,
        faded: f32,
        counted: Entity<usize>,
        over: bool,
        /// A row with something over the window that reads this.
        popped: Option<Entity<usize>>,
        focus: FocusHandle,
    }

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = self.words.iter().enumerate().map(|(at, words)| {
                let (drawn, text) = (self.drawn.clone(), words.clone());
                let (counted, focus) = (self.counted.clone(), self.focus.clone());
                let popped = self.popped.clone();
                kept(("row", at), words.clone(), move |_, cx: &mut App| {
                    drawn.borrow_mut().push(at);
                    let count = (at == 1).then(|| format!("{}", counted.read(cx)));
                    div()
                        .id("inside")
                        .role(Role::Button)
                        .aria_label(text.clone())
                        .w_full()
                        .p(px(4.))
                        .bg(rgb(0x222222))
                        .hover(|style| style.bg(rgb(0x880000)))
                        .on_click(|_, _, _| {})
                        .child(text)
                        .children(count)
                        .children(
                            (at == 2).then(|| deferred(Popped(popped.clone())).into_any_element()),
                        )
                        .children((at == 0).then(|| {
                            div()
                                .id("keys")
                                .size(px(8.))
                                .track_focus(&focus)
                                .tab_index(0)
                        }))
                })
            });
            div()
                .size_full()
                .opacity(self.faded)
                .child(div().h(self.above).w(px(30.)).bg(rgb(0x111111)))
                .children(rows)
                .children(self.over.then(|| {
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .bg(rgb(0x0000ff))
                }))
        }
    }

    /// Reads its count as it is prepainted, once it is over the window.
    struct Popped(Option<Entity<usize>>);

    impl IntoElement for Popped {
        type Element = crate::Canvas<Pixels>;
        fn into_element(self) -> Self::Element {
            crate::canvas(
                move |_, _, cx| px(self.0.map_or(0., |count| *count.read(cx) as f32)),
                |bounds, wide, window, _| {
                    let bounds = Bounds::new(bounds.origin, size(px(20.) + wide, px(20.)));
                    window.paint_quad(crate::fill(bounds, rgb(0x00ff00)));
                },
            )
        }
    }

    fn rows(cx: &mut TestAppContext) -> (Entity<Rows>, &mut VisualTestContext) {
        let (rows, cx) = cx.add_window_view(|_, cx| Rows {
            words: ["one", "two", "three"].map(SharedString::from).to_vec(),
            drawn: Rc::default(),
            above: px(10.),
            faded: 1.,
            counted: cx.new(|_| 0),
            over: false,
            popped: Some(cx.new(|_| 0)),
            focus: cx.focus_handle(),
        });
        cx.simulate_resize(size(px(200.), px(300.)));
        cx.run_until_parked();
        rows.read_with(cx, |rows, _| rows.drawn.borrow_mut().clear());
        (rows, cx)
    }

    /// What was drawn anew, once a change is made and its frame drawn, which has nothing stale in it.
    fn drawn_by(
        rows: &Entity<Rows>,
        cx: &mut VisualTestContext,
        change: impl FnOnce(&mut Rows, &mut Context<Rows>),
    ) -> Vec<usize> {
        rows.update(cx, change);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let drawn = rows.read_with(cx, |rows, _| std::mem::take(&mut *rows.drawn.borrow_mut()));
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        rows.read_with(cx, |rows, _| rows.drawn.borrow_mut().clear());
        drawn
    }

    #[gpui::test]
    fn a_part_is_drawn_again_only_by_what_it_is_drawn_from(cx: &mut TestAppContext) {
        let (rows, cx) = rows(cx);
        assert!(drawn_by(&rows, cx, |_, cx| cx.notify()).is_empty());
        let one = drawn_by(&rows, cx, |rows, cx| {
            rows.words[1] = "2".into();
            cx.notify();
        });
        assert_eq!(one, [1]);
        // An entity it read says it changed: its reader alone is drawn.
        let read = drawn_by(&rows, cx, |rows, cx| {
            rows.counted.update(cx, |count, cx| {
                *count += 1;
                cx.notify();
            });
        });
        assert_eq!(read, [1]);
    }

    #[gpui::test]
    fn a_part_is_drawn_again_by_what_it_puts_over_the_window(cx: &mut TestAppContext) {
        let (rows, cx) = rows(cx);
        let read = drawn_by(&rows, cx, |rows, cx| {
            let popped = rows.popped.clone().unwrap();
            popped.update(cx, |count, cx| {
                *count += 5;
                cx.notify();
            });
        });
        assert_eq!(read, [2]);
    }

    #[gpui::test]
    fn a_refresh_draws_what_read_what_its_handler_updated(cx: &mut TestAppContext) {
        let (rows, cx) = rows(cx);
        let refreshed = |cx: &mut VisualTestContext, change: &dyn Fn(&mut Window, &mut App)| {
            cx.update(|window, cx| {
                change(window, cx);
                window.refresh();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            rows.read_with(cx, |rows, _| std::mem::take(&mut *rows.drawn.borrow_mut()))
        };
        let counted = rows.read_with(cx, |rows, _| rows.counted.clone());
        let updates =
            move |_: &mut Window, cx: &mut App| counted.update(cx, |count, _| *count += 1);
        assert_eq!(refreshed(cx, &updates), [1]);
        // Nothing GPUI can see changed: all of it is drawn.
        assert_eq!(refreshed(cx, &|_, _| {}), [0, 1, 2]);
        struct Said;
        impl crate::Global for Said {}
        let both = move |window: &mut Window, cx: &mut App| {
            updates(window, cx);
            cx.set_global(Said);
        };
        assert_eq!(refreshed(cx, &both), [0, 1, 2]);
    }

    #[gpui::test]
    fn a_part_moved_or_faded_is_drawn_where_it_is_now(cx: &mut TestAppContext) {
        let (rows, cx) = rows(cx);
        let moved = drawn_by(&rows, cx, |rows, cx| {
            rows.above = px(33.);
            cx.notify();
        });
        assert_eq!(moved, [0, 1, 2]);
        assert!(drawn_by(&rows, cx, |_, cx| cx.notify()).is_empty());
        let faded = drawn_by(&rows, cx, |rows, cx| {
            rows.faded = 0.5;
            cx.notify();
        });
        assert_eq!(faded, [0, 1, 2]);
        // One row taller moves those under it, and only those.
        let taller = drawn_by(&rows, cx, |rows, cx| {
            rows.words[1] = "two\nlines".into();
            cx.notify();
        });
        assert_eq!(taller, [1, 2]);
    }

    #[gpui::test]
    fn the_pointer_draws_the_part_it_is_over(cx: &mut TestAppContext) {
        let (rows, cx) = rows(cx);
        cx.simulate_mouse_move(point(px(150.), px(16.)), None, Modifiers::default());
        assert_eq!(drawn_by(&rows, cx, |_, _| {}), [0]);
        // Covered under a pointer that is still, it isn't hovered any more, in the same frame.
        let covered = drawn_by(&rows, cx, |rows, cx| {
            rows.over = true;
            cx.notify();
        });
        assert_eq!(covered, [0]);
    }

    #[gpui::test]
    fn focus_goes_with_a_part_drawn_from_the_last_frame(cx: &mut TestAppContext) {
        let (rows, cx) = rows(cx);
        let focus = rows.read_with(cx, |rows, _| rows.focus.clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        assert!(drawn_by(&rows, cx, |_, cx| cx.notify()).len() <= 3);
        assert!(drawn_by(&rows, cx, |_, cx| cx.notify()).is_empty());
        cx.update(|window, cx| {
            assert!(focus.is_focused(window) && focus.contains_focused(window, cx))
        });
    }

    /// A view that holds another kept in it, which holds a third.
    struct Nested {
        shown: usize,
        inner: Entity<Leaf>,
        drawn: Rc<Cell<usize>>,
    }

    struct Leaf {
        words: SharedString,
        drawn: Rc<Cell<usize>>,
    }

    impl Render for Leaf {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn.set(self.drawn.get() + 1);
            div()
                .id("leaf")
                .role(Role::Label)
                .p(px(3.))
                .child(self.words.clone())
        }
    }

    impl Render for Nested {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (inner, drawn, shown) = (self.inner.clone(), self.drawn.clone(), self.shown);
            div()
                .size_full()
                .child(kept("outer", shown, move |_, _: &mut App| {
                    drawn.set(drawn.get() + 1);
                    div()
                        .id("group")
                        .role(Role::Group)
                        .child(inner.kept())
                        .child(format!("shown {shown}"))
                }))
        }
    }

    #[gpui::test]
    fn a_part_in_another_is_drawn_from_the_frame_it_was_copied_to(cx: &mut TestAppContext) {
        let drawn: Rc<Cell<usize>> = Rc::default();
        let leaves: Rc<Cell<usize>> = Rc::default();
        let (outer_drawn, leaf_drawn) = (drawn.clone(), leaves.clone());
        let (nested, cx) = cx.add_window_view(|_, cx| Nested {
            shown: 0,
            inner: cx.new(|_| Leaf {
                words: "leaf".into(),
                drawn: leaf_drawn,
            }),
            drawn: outer_drawn,
        });
        cx.run_until_parked();
        // Three frames in which the outer part is copied whole, the inner never visited.
        for _ in 0..3 {
            nested.update(cx, |_, cx| cx.notify());
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let before = (drawn.get(), leaves.get());
        // The outer drawn anew, the inner comes from where it was copied to.
        nested.update(cx, |nested, cx| {
            nested.shown = 1;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!((drawn.get(), leaves.get()), (before.0 + 1, before.1));
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        // And the inner notified, both are.
        let before = (drawn.get(), leaves.get());
        nested.update(cx, |nested, cx| {
            nested.inner.update(cx, |leaf, cx| {
                leaf.words = "new leaf".into();
                cx.notify();
            });
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!((drawn.get(), leaves.get()), (before.0 + 1, before.1 + 1));
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }
}
