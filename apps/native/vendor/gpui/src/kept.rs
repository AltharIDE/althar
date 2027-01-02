//! Parts of a frame drawn again from what the last frame drew of them.
//!
//! A [`Kept`] element is drawn anew only when what it is drawn from isn't the same: its key, which its maker says holds
//! everything it reads that isn't an entity; an entity it read, as anything in it notified; the text style, the clip, the
//! place it is drawn in. Otherwise its layout nodes are kept as they were laid out, so the layout around it neither knows
//! nor changes, and its hitboxes, listeners, primitives and accessibility nodes are copied from the last frame.
//!
//! It is a view of its own to what is inside it: a hover, a transition or a caret there draws it alone. What it is in, kept
//! too, stays: the frame is copied up to it, it is drawn anew in its place, and the rest is copied after it, as long as it
//! takes the room it did. So a frame costs what changed in it, however much is around it. Moved, as a row of a list that
//! scrolls, a part is drawn where it comes to be; or, where its maker says it travels ([`Kept::travels`]), what was drawn of
//! it is put there, and it is drawn there itself once it rests, or before anything but the wheel is heard.
//!
//! What is drawn from the last frame may hold parts kept in it. They aren't visited, so the frame carries a record of where
//! each is in it ([`Records`]), moved along with the copy. What each was drawn from is in its [`Facts`], which it shares
//! with the parts it is in. [`crate::Entity::cached`] keeps its views by the same.

use crate::{
    AnyElement, App, AppContext as _, Bounds, ContentMask, Corners, Element, ElementId, Entity,
    EntityId, FocusId, GlobalElementId, HitboxId, InspectorElementId, InteractiveElementState,
    IntoElement, LayoutId, PaintScale, Pixels, Point, Render, ScaledPixels, Task, TextStyle,
    TextStyleRefinement, Window,
    arena::Arena,
    elements::scrollbars::DrawnScrollbars,
    key_dispatch::{DispatchNodeId, ReusedSubtree},
    looped::Carried,
    px,
    scene::Rounding,
    window::{
        ElementArenaScope, ElementStateBox, Frame, InputModality, PaintIndex, PrepaintStateIndex,
    },
};
use gpui_util::collections::{FxHashMap, FxHashSet};
use smallvec::SmallVec;
use std::{
    any::{Any, TypeId},
    cell::{Cell, RefCell},
    mem,
    ops::Range,
    rc::{Rc, Weak},
    sync::OnceLock,
    time::{Duration, Instant},
};

/// `draw`'s element, drawn again only when `key` isn't the one it was last drawn from, or something it read changed.
///
/// `key` holds all that `draw` reads and that isn't an entity of GPUI's: what it closes over, and what that says now. An
/// entity it reads is seen to change by its `notify`; a global isn't, and neither is state shared some other way.
/// `id` is its own among what is beside it, as an element's.
///
/// `draw` can be called again with nothing around it drawn, for what it read or what is in it: it finds what it needs in
/// what it closes over, not in what was set around it as it was first drawn.
pub fn kept<K, E>(
    id: impl Into<ElementId>,
    key: K,
    draw: impl Fn(&mut Window, &mut App) -> E + 'static,
) -> Kept<K>
where
    K: PartialEq + 'static,
    E: IntoElement,
{
    Kept {
        id: id.into(),
        view: None,
        key: Some(key),
        draw: Rc::new(move |window, cx| draw(window, cx).into_any_element()),
        stays: false,
        travels: false,
        held: None,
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
            draw: Rc::new(move |window, cx| {
                self.update(cx, |view, cx| view.render(window, cx).into_any_element())
            }),
            stays: false,
            travels: false,
            held: None,
        }
    }
}

type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// See [`kept`].
pub struct Kept<K> {
    id: ElementId,
    /// The view it draws, where it is one's; otherwise it is a view of its own.
    view: Option<EntityId>,
    key: Option<K>,
    draw: Draw,
    stays: bool,
    travels: bool,
    held: Option<HeldStates>,
}

impl<K> Kept<K> {
    /// What the elements of the view it draws keep from frame to frame is in `states` while the view isn't drawn, and theirs
    /// again once it is, as long as whoever has `states` holds it: for a screen left and come back to. Let go of by default,
    /// with the first frame they aren't in. What is no longer in the view as it is drawn goes as ever.
    pub fn holding(mut self, states: &HeldStates) -> Self {
        self.held = self.view.map(|_| states.clone());
        self
    }

    /// While `stays`, it is as it was last drawn, whatever says that it changed: for what stands behind something the person
    /// is at, by one who draws the window whole once they rest. Let go, it is drawn again if anything did.
    pub fn stays(mut self, stays: bool) -> Self {
        self.stays = stays;
        self
    }

    /// While `travels`, it is put where it comes to be as it was last drawn, as what it is in scrolls, by whole device pixels,
    /// under the same clip: for a row, which is otherwise drawn again in each frame of that. It is drawn up to [`REACH`]
    /// past the clip meanwhile, to have what comes into sight. What is moved so is drawn there itself before anything but
    /// the wheel is heard, and once it has rested, so what its elements keep of where they are is right whenever that is
    /// read. An element that says otherwise as it is drawn how it stands in the window, in its look or to something that
    /// hears it at once, has to say so ([`Window::stands_here`]): what it is in is then drawn wherever it comes to be.
    pub fn travels(mut self, travels: bool) -> Self {
        self.travels = travels;
        self
    }
}

/// How far past what shows of it a part that travels is drawn, each way.
const REACH: Pixels = px(600.);
/// Scrolled faster than this, in px a second, what goes by under a pointer isn't lit by it: a row would be for less time than
/// it takes to be lit and go out again. It is slow again at a part of that, so none is lit and not by turns.
const FAST: f32 = 250.;
const SLOW: f32 = 0.6 * FAST;

/// How far past what shows of it what a box holds is drawn, for it to scroll there with nothing drawn ([`OfABox`]).
const AHEAD: Pixels = px(2000.);
/// How long after a box is first drawn what it holds is drawn so.
const READY: Duration = Duration::from_millis(250);
/// How long a view moves something, asking for each frame of it, before that is taken to go on for ever.
const FOR_EVER: Duration = Duration::from_secs(1);

/// What a window's views had moved when it was last asked ([`Window::stirs`]).
struct Stirred {
    asked: usize,
    /// How many times on end one had.
    for_long: u32,
}
/// For how long after something travelled a part drawn is taken to be about to, and is drawn past what shows of it.
const MOVING: Duration = Duration::from_millis(200);
/// How long what travelled has to rest to be drawn where it is.
const RESTS: Duration = Duration::from_millis(80);
/// How many parts that travelled are drawn where they are in a frame, once they rest, and how long after another: nobody waits
/// for it, and all in one would hold up what moves by then.
const LANDS: usize = 2;
const LANDED: Duration = Duration::from_millis(16);
/// How many parts out of sight are drawn in a frame, once what laid them out otherwise rests, and how long after another.
const BEHIND: usize = 6;
const NEXT: Duration = Duration::from_millis(16);

/// How a part goes from where the last frame drew it to where this one has it.
#[derive(Clone, Copy)]
pub(crate) struct Travel {
    pub(crate) by: Point<Pixels>,
    /// What it shows in there.
    pub(crate) cut: ContentMask<Pixels>,
    /// The same, in device pixels.
    pub(crate) drawn: Point<ScaledPixels>,
    pub(crate) shows: Bounds<ScaledPixels>,
    /// Where it was drawn, cut by nothing, and is drawn past what shows from now on: what it was in then, and is now.
    pub(crate) starts: Option<(ContentMask<Pixels>, ContentMask<Pixels>)>,
}

type StateKey = (GlobalElementId, TypeId);

/// The states of a view's elements while it isn't drawn ([`Kept::holding`]).
#[derive(Clone, Default)]
pub struct HeldStates(Rc<RefCell<FxHashMap<StateKey, ElementStateBox>>>);

/// The views whose states a window holds, each for as long as somebody has them.
#[derive(Default)]
pub(crate) struct Holding(FxHashMap<EntityId, HeldBy>);

struct HeldBy {
    states: Weak<RefCell<FxHashMap<StateKey, ElementStateBox>>>,
    /// Whether the view is in the frame being drawn.
    drawn: bool,
    /// Whether it is in the last one.
    shown: bool,
}

impl Holding {
    fn hold(&mut self, view: EntityId, states: &HeldStates) {
        let states = Rc::downgrade(&states.0);
        let shown = self.0.get(&view).is_some_and(|held| held.shown);
        self.0.insert(
            view,
            HeldBy {
                states,
                drawn: true,
                shown,
            },
        );
    }

    /// `view` is in the frame, copied or drawn anew.
    fn drawn(&mut self, view: EntityId) {
        if let Some(held) = self.0.get_mut(&view) {
            held.drawn = true;
        }
    }

    /// The state `key` names, where a view it is in was held with it.
    pub(crate) fn take(&self, key: &StateKey) -> Option<ElementStateBox> {
        if self.0.is_empty() {
            return None;
        }
        key.0.up().find_map(|id| match id {
            ElementId::View(view) => {
                let states = self.0.get(view)?.states.upgrade()?;
                let state = states.borrow_mut().remove(key);
                state
            }
            _ => None,
        })
    }

    /// Takes in what the frame `was` leaves of the views that aren't in `now`, and lets go of what those that are had no use
    /// for.
    pub(crate) fn end_frame(&mut self, now: &mut Frame, was: &mut Frame) {
        self.0.retain(|_, held| held.states.strong_count() > 0);
        let mut left = Vec::new();
        let mut hidden = false;
        for held in self.0.values_mut() {
            hidden |= held.shown && !held.drawn;
            held.shown = mem::take(&mut held.drawn);
            let Some(states) = held.states.upgrade().filter(|_| held.shown) else {
                continue;
            };
            let mut states = mem::take(&mut *states.borrow_mut());
            if states.is_empty() {
                continue;
            }
            // Asked to be kept by a list, for its rows out of sight.
            for key in &now.accessed_element_states {
                if let Some(state) = states.remove(key) {
                    now.element_states.insert(key.clone(), state);
                }
            }
            left.push(states);
        }
        if hidden {
            for (key, state) in was.element_states.drain() {
                let hidden = key.0.up().find_map(|id| match id {
                    ElementId::View(view) => self.0.get(view).filter(|held| !held.shown),
                    _ => None,
                });
                if let Some(states) = hidden.and_then(|held| held.states.upgrade())
                    && !state.passing
                    && !points_only(&state)
                {
                    states.borrow_mut().insert(key, state);
                }
            }
        }
        // What is let go of can ask something of whoever holds the rest.
        drop(left);
    }
}

/// Whether it is what a pointer does to an element, that hasn't scrolled: nothing of it is there once it is hidden, and
/// most of a screen's states are that.
fn points_only(state: &ElementStateBox) -> bool {
    (state
        .inner
        .downcast_ref::<Option<InteractiveElementState>>())
    .and_then(Option::as_ref)
    .is_some_and(|state| state.scroll_offset.is_none())
}

/// What a kept part is to the views around it, where it stands for no other.
struct Own;

/// What an element keeps of its part from frame to frame.
pub struct Held<K> {
    key: K,
    facts: Rc<Facts>,
}

/// What a part was last drawn from, and what it left.
pub(crate) struct Facts {
    view: EntityId,
    /// Which it is in a frame.
    record: RecordId,
    /// What it is to the views around it, where it is no view's, for as long as it is kept.
    _own: Option<Entity<Own>>,
    /// Whether it stays as it is ([`Kept::stays`]), and whether something said that it changed since.
    stays: Cell<bool>,
    owes: Cell<bool>,
    /// Whether it travels ([`Kept::travels`]), and whether something in it stands where it was drawn.
    travels: Cell<bool>,
    stands: Cell<bool>,
    /// Whether something in it keeps to its place in the window however what it is in scrolls ([`Window::sticks_here`]).
    sticks: Cell<bool>,
    /// Whether it is drawn anew for being elsewhere.
    moved_from: Cell<bool>,
    /// Whether it is out of sight, and as it was drawn where it was laid out otherwise ([`Window::hides_at`]).
    hidden: Cell<bool>,
    /// Whether that would be seen if a scroll brought it into sight.
    unfit: Cell<bool>,
    /// Draws it, where it can be drawn with nothing around it drawn.
    draw: RefCell<Option<Draw>>,
    /// What it was built of, while it is sized ([`Built`]).
    built: RefCell<Option<Built>>,
    /// What of a box that scrolls it is, where it is no part anyone asked for.
    of_a_box: RefCell<Option<OfABox>>,
    last: RefCell<Last>,
    /// What it was last drawn in: none where that wasn't known.
    drawn_in: RefCell<Option<DrawnIn>>,
}

/// What a part is in.
enum DrawnIn {
    /// Another, which is drawn anew with it where it asks for that.
    Part(Weak<Facts>),
    /// The window, which draws what is in none in every frame.
    Window,
}

/// What a part was built of, held from frame to frame while it is sized: each of them lays it out otherwise, and has it
/// prepainted and painted on that from the same elements ([`crate::Element::again`]), as building them takes longer than all
/// the rest. It is built again once what sizes it rests ([`Window::holds`]).
struct Built {
    /// None while it is drawn, or where it can't be drawn again.
    element: Option<AnyElement>,
    layout: LayoutId,
    /// How much of what it read it read as it was built: what it was hovered by, asked and watched.
    reads: [usize; 3],
    /// Whether it was drawn again of these since.
    again: bool,
    /// Where they are, and so dropped last.
    _arena: Rc<RefCell<Arena>>,
}

/// How much is taken at a time for what a part is built of ([`Built`]).
const ROOM: usize = 32 * 1024;

/// What a box that scrolls is made of, as far as it moves ([`crate::StatefulInteractiveElement::slides`]).
enum OfABox {
    Content(Content),
    Bars(Bars),
    Stuck(StuckAt),
}

/// Something in what it holds that keeps to a place as that goes by: CSS's `position: sticky`.
struct StuckAt {
    keeps: Keeps,
    /// How far what the box holds has gone since it was drawn.
    gone: Point<Pixels>,
    holder: Weak<Facts>,
}

/// How far from where it is laid out what sticks is drawn, once what it is in has gone so far since.
pub type Keeps = Rc<dyn Fn(Point<Pixels>) -> Point<Pixels>>;

/// What sticks, between its prepaint and its paint ([`Window::prepaint_stuck`]).
pub struct Stuck(Option<Rc<Facts>>);

/// All it holds, which goes with it as it was drawn.
struct Content {
    offset: Rc<RefCell<Point<Pixels>>>,
    /// How far it had scrolled as it was drawn, or was put last, in whole pixels of the device.
    at: Point<Pixels>,
    /// The furthest it scrolls each way.
    max: Point<Pixels>,
    /// The part the box is in, and so what it holds.
    holder: Weak<Facts>,
    /// The same as `at` for what says where it stands in it, from draw to draw.
    gone: Rc<Gone>,
}

/// How far a box had scrolled in the last frame, and in the one being drawn.
#[derive(Default)]
struct Gone {
    shown: Cell<Point<Pixels>>,
    next: Cell<Point<Pixels>>,
}

/// The boxes something was drawn in, and how far each had scrolled then ([`Window::stands_in`]).
#[derive(Clone, Default)]
pub struct StandsIn(SmallVec<[(Rc<Gone>, Point<Pixels>); 1]>);

impl StandsIn {
    /// How far it had gone, in the last frame, from where it was drawn, with what the boxes hold ([`crate::StatefulInteractiveElement::slides`]).
    pub fn gone(&self) -> Point<Pixels> {
        (self.0.iter()).fold(Point::default(), |by, (gone, drawn)| {
            by + (gone.shown.get() - *drawn)
        })
    }
}

/// Its scrollbars, which are drawn anew as it goes.
struct Bars {
    offset: Rc<RefCell<Point<Pixels>>>,
    at: Point<Pixels>,
    draw: DrawBars,
}

/// It, how far it is scrolled, and the furthest it can be.
pub(crate) type ContentOfABox = (Rc<Facts>, (Rc<RefCell<Point<Pixels>>>, Point<Pixels>));

/// Lays out a box's scrollbars where it is scrolled to.
pub(crate) type DrawBars = Rc<dyn Fn(&mut Window, &mut App) -> Option<DrawnScrollbars>>;

/// How a part was last drawn.
#[derive(Default)]
struct Last {
    /// Whether it was, and nothing has shown since that it has to be anew.
    sound: bool,
    /// The frame it was drawn anew in.
    frame: usize,
    id: Option<GlobalElementId>,
    text_style: TextStyle,
    /// What that is put together of.
    text_styles: Vec<TextStyleRefinement>,
    rem_size: Pixels,
    layout: Option<LayoutId>,
    /// The layout nodes it asked for, but for those of the parts in it; and those it asked for as it was prepainted, a
    /// list's rows, laid out one by one.
    nodes: Rc<[LayoutClaim]>,
    later: Rc<[LayoutClaim]>,
    /// Where each of its nodes, and of the parts in it, was laid out.
    shape: Rc<[[f32; 4]]>,
    /// What was around it that GPUI doesn't know of ([`Surroundings`]).
    around: Option<Rc<dyn Any>>,
    /// Whether what it is in had drawn its own box yet, as it was prepainted and painted ([`Window::stack_content`]).
    opened: (bool, bool),
    /// The element states read as its layout was asked for, but for the parts' in it, which keep for as long as it does.
    states: Rc<[(GlobalElementId, TypeId)]>,
    /// What it read, but for what the parts in it did; what it put over the window (`deferred`) reads for it.
    accessed: FxHashSet<EntityId>,
    reads: Reads,
    /// The parts in it: first those laid out with it, `with` of them, and then those it laid out as it was prepainted.
    inside: Vec<Rc<Facts>>,
    with: usize,
    place: Option<Place>,
    /// What it is painted by, and for how many frames more it is drawn anew since that changed: until it stays, rather than
    /// copied and found to be otherwise in each.
    painted: Painted,
    restless: u8,
    /// Where all it draws was drawn, past what showed of it, if it was; and how it travelled in this frame, until it is
    /// painted.
    drawn_in: Option<Bounds<Pixels>>,
    travelled: Option<Travel>,
    /// Whether it went so from what is drawn ahead of what shows to what isn't, or the other way.
    crossed: bool,
}

/// Where a part is, and what it is drawn through there.
#[derive(Clone, PartialEq)]
struct Place {
    bounds: Bounds<Pixels>,
    offset: Point<Pixels>,
    content_mask: ContentMask<Pixels>,
    /// What it shows in, in a part drawn past that ([`Window::cut`]).
    cut: Option<ContentMask<Pixels>>,
    rounded_mask: Option<(Bounds<Pixels>, Corners<Pixels>)>,
    text_style: TextStyle,
    rem_size: Pixels,
    paint_scale: PaintScale,
    /// The corner it is put on whole pixels from, from its own ([`Window::with_paint_from`]): the same wherever both go.
    from: Option<Point<Pixels>>,
    /// What moves its hitboxes.
    carried: Option<Rc<Carried>>,
    opacity: (f32, f32),
    /// Whether it hears the pointer ([`Window::with_pointer_events`]).
    pointer_events: bool,
}

/// What is only known as a part is painted, as what is around it is hovered or pressed: how opaque that is, what turns,
/// tints or cuts what is in it, and how its text is set.
#[derive(Clone, Default, PartialEq)]
struct Painted {
    opacity: (f32, f32),
    rotation: crate::TransformationMatrix,
    /// How far what is scaled is drawn from there, and whether what isn't is ([`Window::with_paint_corner`]).
    shifts: (Option<Point<Pixels>>, bool),
    content_mask: ContentMask<Pixels>,
    rounded_mask: Option<(Bounds<Pixels>, Corners<Pixels>)>,
    text_style: TextStyle,
    through: crate::scene::PaintedThrough,
}

/// What a part read as it was drawn that says nothing as it changes.
#[derive(Default)]
struct Reads {
    /// What it asked whether the pointer is over, and the answer: known again once a frame is prepainted.
    hovers: Vec<(HitboxId, bool)>,
    /// What it asked of the window, and the answers: they are known again before anything is drawn.
    asked: Vec<(Asked, bool)>,
    /// Whether each of the rest is still what it was: how far a box is scrolled, which whoever holds its handle can change.
    still: Vec<Rc<dyn Fn() -> bool>>,
}

impl Reads {
    fn len(&self) -> [usize; 3] {
        [self.hovers.len(), self.asked.len(), self.still.len()]
    }

    fn truncate(&mut self, [hovers, asked, still]: [usize; 3]) {
        self.hovers.truncate(hovers);
        self.asked.truncate(asked);
        self.still.truncate(still);
    }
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
    /// Whether what has the focus shows that it does ([`Window::focus_is_visible`]).
    Visible,
    /// Whether this is what has the focus, if anything ([`Window::focused`]).
    Has(Option<FocusId>),
    /// Whether these keys are held, and the pointer is here.
    Held(crate::Modifiers),
    Pointer(Point<Pixels>),
    /// Whether the window is this large, and stands here on its display.
    Viewport(crate::Size<Pixels>),
    Stands(Bounds<Pixels>),
}

/// What is around a part that GPUI doesn't know of, for an app whose elements read what the ones above them say as they
/// are drawn, as a stylesheet's do: a part is drawn anew once it isn't the same, and where a part is drawn with nothing
/// around it drawn, it is set around it again. See [`App::set_surroundings`].
pub trait Surroundings: 'static {
    /// What is around what is being drawn now.
    fn now(&self, cx: &App) -> Rc<dyn Any>;
    /// Whether what is around a part `now` is what `was`, to what the part read of it as it was drawn: from then on `now` is
    /// what is around it, and is what [`within`](Surroundings::within) is given for it.
    fn same(&self, was: &dyn Any, now: &dyn Any) -> bool;
    /// Whether it is to a part in that one too, which had `inside` around it: as [`same`](Surroundings::same) says, from
    /// then on `inside` is in `now`.
    fn same_inside(&self, inside: &dyn Any, was: &dyn Any, now: &dyn Any) -> bool {
        let _ = (inside, was, now);
        true
    }
    /// Runs `draw` as inside `around`.
    fn within(&self, around: &dyn Any, cx: &mut App, draw: &mut dyn FnMut(&mut App));
}

impl App {
    /// Has the kept parts of every window ([`kept`]) drawn by `surroundings` too.
    pub fn set_surroundings(&mut self, surroundings: impl Surroundings) {
        self.surroundings = Some(Rc::new(surroundings));
    }
}

/// A layout node an element asked for, and under which path.
pub(crate) type LayoutClaim = (crate::PathHash, LayoutId);

/// What of a part has to be drawn anew.
enum Change {
    /// It has.
    Own,
    /// These parts in it, or none: the rest is as it was. With each, whether it is laid out apart from this one, in a list's
    /// row, which nothing lays out again unless it is asked for.
    Inside(Vec<(Rc<Facts>, bool)>),
}

/// Which part a record is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RecordId(u64);

/// Where a kept part is in a frame.
#[derive(Clone)]
struct Record {
    id: RecordId,
    /// The dispatch node it is in.
    under: Option<DispatchNodeId>,
    /// The hitbox it stands in, by where it is among its frame's.
    within: Option<usize>,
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

    /// The records from `from` on say nothing of where they are: their parts are drawn anew the next time.
    fn lose(&mut self, from: usize) {
        for record in &mut self.all[from..] {
            (record.paint, record.was) = (None, None);
        }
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

    fn add(&mut self, record: Record) -> usize {
        self.by_id.insert(record.id, self.all.len());
        self.all.push(record);
        self.all.len() - 1
    }
}

/// A stretch of the last frame being copied into this one, around the parts in it drawn anew.
#[derive(Default)]
pub(crate) struct Copying {
    /// The nodes of the last frame's dispatch tree whose copies are open.
    pub(crate) open: Vec<DispatchNodeId>,
    pub(crate) subtrees: Vec<ReusedSubtree>,
    /// The dispatch node the stretch is in.
    under: Option<DispatchNodeId>,
    /// The last frame's hitboxes copied so far, by where they are there, each stretch with where it begins in this one, and
    /// the one of this frame that the stretch stands in ([`Window::within_hitbox`]).
    pub(crate) hitboxes: Vec<(Range<usize>, usize)>,
    within: Option<usize>,
    /// Whether a piece of it wasn't the one it is a copy of.
    broken: bool,
    /// Records whose stretch ends in a later piece: which, and where it ended.
    ends: Vec<(usize, PrepaintStateIndex)>,
}

impl Copying {
    /// Where the last frame's node `id` is in this one.
    pub(crate) fn node(&self, id: DispatchNodeId) -> DispatchNodeId {
        (self.subtrees.iter())
            .find(|subtree| subtree.holds(id))
            .map(|subtree| subtree.refresh_node_id(id))
            // What isn't in the stretch is what it is in.
            .or(self.under)
            .unwrap_or(id)
    }

    /// Where the hitbox a copy stands in is in this frame, which was `within` of the last: one copied with it, or else what
    /// all of the stretch stands in now.
    pub(crate) fn hitbox(&self, within: Option<usize>) -> Option<usize> {
        let copied = within.and_then(|at| {
            let (was, now) = (self.hitboxes.iter()).find(|(was, _)| was.contains(&at))?;
            Some(at - was.start + now)
        });
        copied.or(self.within)
    }
}

/// What a window keeps from frame to frame of what is kept in it.
#[derive(Default)]
pub(crate) struct Keeping {
    next: u64,
    /// Which frame is drawn now.
    frame: usize,
    /// The parts copied from the last frame into a stretch then thrown away, to be prepainted again: their listeners went
    /// with it, so they are drawn anew.
    pub(crate) spent: SmallVec<[RecordId; 4]>,
    /// The entities notified since the last frame, views or not.
    pub(crate) notified: FxHashSet<EntityId>,
    /// The parts that turned out, as they were painted from the last frame, to have to be drawn anew.
    pub(crate) again: SmallVec<[EntityId; 2]>,
    /// Those that turned out to be under the pointer now, or not to be any more: the next frame's to draw.
    lit: SmallVec<[EntityId; 2]>,
    /// How many parts were drawn anew, and how many from the last frame, since the window opened.
    counts: (usize, usize),
    /// How many were drawn again of what they were built of ([`Built`]).
    drawn_again: usize,
    /// Which were drawn anew in this frame, and why, where the frame's phases are said ([`Phases`]).
    why: Vec<String>,
    /// Why what a box holds didn't go with it, where it didn't.
    refused: Cell<Option<&'static str>>,
    /// The parts being drawn, the innermost last.
    open: RefCell<Vec<Rc<Facts>>>,
    /// Whether those are only some of them: what is drawn is drawn with nothing around it.
    cut: bool,
    /// The parts drawn anew in a frame copied around them, until they are painted.
    alone: Vec<Alone>,
    /// Where in the frame's element states those of parts are, as what holds the parts asks for its layout.
    states: Vec<Range<usize>>,
    /// Whether the frame can't be shown, and is drawn whole in its place.
    pub(crate) unsound: bool,
    /// What moved what is copied now, until it ended.
    pub(crate) ended: Option<Rc<Carried>>,
    /// Who asked that the frame be drawn again in its place ([`Window::refresh_before_shown`]), and whom that was said of.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) asked_anew: Vec<&'static std::panic::Location<'static>>,
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) said_anew: Vec<&'static std::panic::Location<'static>>,
    /// How what is being copied goes from where it was.
    pub(crate) travel: Option<Travel>,
    /// The parts put where they weren't drawn, when the last was, and what draws them there once they rest.
    adrift: Vec<Weak<Facts>>,
    travelled_at: Option<Instant>,
    /// The frame that was, and whether it goes fast ([`FAST`]).
    travelled_in: usize,
    goes_fast: bool,
    resting: Option<Task<()>>,
    /// When a wheel was last turned.
    pub(crate) wheeled_at: Option<Instant>,
    /// Where the pointer was last moved to meanwhile, for what hears that to be told once they rest.
    pub(crate) moved: Option<crate::MouseMoveEvent>,
    /// The boxes that are scrolled otherwise in the frame being drawn than in the last.
    gone: Vec<Rc<Gone>>,
    /// The parts out of sight laid out otherwise than they were drawn, when the last was, and what draws them a few at a
    /// time once that rests.
    behind: Vec<Weak<Facts>>,
    hidden_at: Option<Instant>,
    /// How many times a view asked for its next frame ([`Window::request_animation_frame`]), as it moves something.
    pub(crate) asked: Cell<usize>,
    /// When one of them was last laid out as large as it wasn't.
    sized_at: Option<Instant>,
    /// Whether what is painted is held, to be drawn again ([`Built`]); and where its phases are said, what couldn't be.
    holds: bool,
    /// Whether all of them are being drawn as they are laid out, what is in them too.
    catches_all: bool,
    /// Whether what travelled is being drawn where it is ([`Window::lands`]): nothing in it goes along then.
    landing: bool,
    /// How large the window was in the last frame.
    drawn_in: crate::Size<Pixels>,
    catching_up: Option<Task<()>>,
    /// The content of the box being prepainted, where it is a part of its own, for that box to prepaint.
    pub(crate) content: Option<ContentOfABox>,
    /// Whether a button of the pointer is down: what it holds may follow what scrolls under it.
    pub(crate) pressing: bool,
}

/// A part drawn anew in a frame copied around it.
struct Alone {
    part: Rc<Facts>,
    /// Where it was, and is.
    place: Place,
    /// None while it is prepainted, or painted, and of a box's ([`OfABox`]).
    element: Option<AnyElement>,
    bars: Option<DrawnScrollbars>,
    prepainted: bool,
    /// Whether it has another layout node than what it is in holds for it.
    moved: bool,
}

impl Keeping {
    /// Ends the frame.
    pub(crate) fn finish(&mut self, drawn_in: crate::Size<Pixels>) {
        self.frame += 1;
        self.drawn_in = drawn_in;
        self.landing = false;
        self.notified.clear();
        self.spent.clear();
        self.alone.clear();
        self.states.clear();
    }

    /// Whether `facts` is drawn alone this frame.
    fn is_alone(&self, record: RecordId) -> bool {
        self.alone.iter().any(|alone| alone.part.record == record)
    }
}

impl Place {
    /// What it stands by at `now`: nothing moves it any more there, where what did ends with it where it was laid out.
    fn carried_at(&self, now: &Place) -> Option<Rc<Carried>> {
        match (&self.carried, &now.carried) {
            (Some(was), None) if was.ends_at_rest() => None,
            (was, _) => was.clone(),
        }
    }

    fn of(bounds: Bounds<Pixels>, window: &Window) -> Place {
        Place {
            bounds,
            offset: window.element_offset(),
            content_mask: window.content_mask(),
            cut: window.cut,
            rounded_mask: window.rounded_mask,
            text_style: window.text_style(),
            rem_size: window.rem_size(),
            paint_scale: window.paint_scale(),
            // As near as layout has it: what is left of a sum of floats isn't another place.
            from: (window.paint_from)
                .map(|from| (from - bounds.origin).map(|by| px((by.0 * 256.).round() / 256.))),
            carried: window.carried.clone(),
            opacity: window.opacities(),
            pointer_events: window.pointer_events,
        }
    }
}

/// What a part draws past its own box is a shadow at most.
const SHADOW: Pixels = px(64.);

/// Whether what is in `bounds`, and drawn a little past it, is cut the same by both: one of them can end elsewhere far from it,
/// as what scrolls it grows.
fn cut_the_same(
    one: &ContentMask<Pixels>,
    other: &ContentMask<Pixels>,
    bounds: Bounds<Pixels>,
) -> bool {
    let around = bounds.dilate(SHADOW);
    let [one, other] = [one, other].map(|cut| cut.bounds.intersect(&around));
    // Far from what both show, none of it is drawn by either, however far that is.
    one == other || (one.is_empty() && other.is_empty())
}

/// [`cut_the_same`], by the round corners that come near it.
fn rounded_the_same(
    one: &Option<(Bounds<Pixels>, Corners<Pixels>)>,
    other: &Option<(Bounds<Pixels>, Corners<Pixels>)>,
    bounds: Bounds<Pixels>,
) -> bool {
    let near = |(clip, radii): &(Bounds<Pixels>, Corners<Pixels>)| {
        Rounding {
            bounds: clip.scale(1.),
            corner_radii: radii.scale(1.),
        }
        .corners_in(bounds.dilate(SHADOW).scale(1.))
    };
    one == other || matches!((one, other), (Some(one), Some(other)) if near(one) == near(other))
}

impl Place {
    /// Whether what was drawn at `self` stands at `now` as it is.
    fn stands_at(&self, now: &Place) -> bool {
        cut_the_same(&self.content_mask, &now.content_mask, self.bounds)
            && rounded_the_same(&self.rounded_mask, &now.rounded_mask, self.bounds)
            && Place {
                content_mask: self.content_mask,
                rounded_mask: self.rounded_mask,
                ..now.clone()
            } == Place {
                carried: self.carried_at(now),
                ..self.clone()
            }
    }
}

impl Painted {
    /// Whether what was painted by `self` of a part at `place` is as it would be by `now`, on a display of `scale`.
    fn stands_by(
        &self,
        now: &Painted,
        place: Option<&Place>,
        window: crate::Size<Pixels>,
        scale: f32,
    ) -> bool {
        // Past the window nothing shows, and what a motion holds is cut by nothing there.
        let shows = Bounds::new(Point::default(), window);
        let in_window = |mask: &ContentMask<Pixels>| ContentMask {
            bounds: mask.bounds.intersect(&shows),
        };
        self == now
            || place.is_some_and(|place| {
                let bounds = place.bounds;
                // Turned or scaled, it isn't where its box says.
                place.paint_scale.is_identity()
                    && self.rotation == crate::TransformationMatrix::unit()
                    && cut_the_same(
                        &in_window(&self.content_mask),
                        &in_window(&now.content_mask),
                        bounds,
                    )
                    && rounded_the_same(&self.rounded_mask, &now.rounded_mask, bounds)
                    && (self.through).same_in(&now.through, bounds.dilate(SHADOW).scale(scale))
                    && Painted {
                        content_mask: self.content_mask,
                        rounded_mask: self.rounded_mask,
                        through: self.through.clone(),
                        ..now.clone()
                    } == *self
            })
    }
}

impl Facts {
    pub(crate) fn new(view: Option<EntityId>, window: &mut Window, cx: &mut App) -> Rc<Facts> {
        window.keeping.next += 1;
        let own = view.is_none().then(|| cx.new(|_| Own));
        Rc::new(Facts {
            view: view
                .or(own.as_ref().map(Entity::entity_id))
                .expect("it is a view, or stands for one"),
            record: RecordId(window.keeping.next),
            _own: own,
            stays: Cell::default(),
            owes: Cell::default(),
            travels: Cell::default(),
            stands: Cell::default(),
            sticks: Cell::default(),
            moved_from: Cell::default(),
            hidden: Cell::default(),
            unfit: Cell::default(),
            draw: RefCell::default(),
            built: RefCell::default(),
            of_a_box: RefCell::default(),
            last: RefCell::default(),
            drawn_in: RefCell::default(),
        })
    }

    /// Whether it can be drawn with nothing around it drawn: it is known how, and where.
    fn can_be_alone(&self) -> bool {
        self.draw.borrow().is_some() && self.last.borrow().place.is_some()
    }

    /// Forgets how it was drawn, as it is drawn anew.
    fn begin(&self, window: &Window) {
        self.owes.set(false);
        self.stands.set(false);
        *self.built.borrow_mut() = None;
        self.sticks.set(false);
        self.hidden.set(false);
        self.unfit.set(false);
        let mut last = self.last.borrow_mut();
        let (painted, restless) = (mem::take(&mut last.painted), last.restless);
        let (id, around) = (last.id.take(), last.around.take());
        *last = Last {
            around,
            sound: true,
            frame: window.keeping.frame,
            id,
            text_style: window.text_style(),
            text_styles: window.text_style_stack.clone(),
            rem_size: window.rem_size(),
            painted,
            restless,
            ..Last::default()
        };
    }

    fn is_stuck(&self) -> bool {
        matches!(&*self.of_a_box.borrow(), Some(OfABox::Stuck(_)))
    }

    /// How far what sticks goes as what it is in goes `by`.
    fn stuck_by(&self, by: Point<Pixels>) -> Point<Pixels> {
        match &*self.of_a_box.borrow() {
            Some(OfABox::Stuck(stuck)) => {
                by + (stuck.keeps)(stuck.gone + by) - (stuck.keeps)(stuck.gone)
            }
            _ => by,
        }
    }

    /// It has to be drawn anew the next time, whatever it reads.
    fn spoil(&self) {
        self.last.borrow_mut().sound = false;
    }

    /// Calls `each` with it and every part in it, but for those `skip` says and what is in them.
    fn each(self: &Rc<Self>, skip: &dyn Fn(&Facts) -> bool, each: &mut dyn FnMut(&Rc<Facts>)) {
        each(self);
        // What is in it doesn't change under this.
        for part in &self.last.borrow().inside {
            if !skip(part) {
                part.each(skip, each);
            }
        }
    }

    /// Whether what is around it `now` is what `was` to every part in it.
    fn same_inside(&self, kept: &dyn Surroundings, was: &dyn Any, now: &dyn Any) -> bool {
        self.last.borrow().inside.iter().all(|part| {
            let same = match &part.last.borrow().around {
                Some(inside) => kept.same_inside(&**inside, was, now),
                None => true,
            };
            same && part.same_inside(kept, was, now)
        })
    }

    /// The layout nodes of it and what is in it.
    fn nodes(self: &Rc<Self>, skip: &dyn Fn(&Facts) -> bool) -> Vec<LayoutClaim> {
        let mut nodes = Vec::new();
        self.each(skip, &mut |part| {
            nodes.extend_from_slice(&part.last.borrow().nodes)
        });
        nodes
    }

    /// Whether it is in this part, or it is this one.
    fn holds(&self, record: RecordId) -> bool {
        self.record == record
            || self
                .last
                .borrow()
                .inside
                .iter()
                .any(|part| part.holds(record))
    }
}

/// What is told anew in each frame by what is drawn: where a list's items stand, the words that can be selected. What is
/// told it empties it to hear a frame ([`Notes::empty`]), and what tells it does so through [`Window::note`], or a part
/// copied from the last frame would be taken for gone.
///
/// A part can be drawn anew in a frame that copies what is told of it, which then holds what the part told before: what is
/// told replaces what the same teller told last, by a key of its own, and never adds to it.
#[derive(Clone, Default)]
pub struct Notes(Rc<Cell<usize>>);

impl Notes {
    /// It is emptied: what is drawn from here on tells it, and what is copied tells it again.
    pub fn empty(&self) {
        self.0.set(self.0.get() + 1);
    }
}

/// What a frame told some [`Notes`].
#[derive(Clone)]
pub(crate) struct Note {
    notes: Notes,
    /// How often they had been emptied as it was told last.
    told: Rc<Cell<usize>>,
    again: Rc<dyn Fn(&mut App)>,
}

impl Window {
    /// Says what `notes` have just been told, in the prepaint of what tells them: `again` tells it once more in a frame it is
    /// copied into, in its place among the rest, where they were emptied since. What it says of a place holds, as what
    /// moves is drawn anew.
    pub fn note(&mut self, notes: &Notes, again: impl Fn(&mut App) + 'static) {
        self.invalidator.debug_assert_prepaint();
        self.next_frame.notes.push(Note {
            told: Rc::new(Cell::new(notes.0.get())),
            notes: notes.clone(),
            again: Rc::new(again),
        });
    }

    /// Copies the last frame's notes in `range`, each told again where what it was told to was emptied since.
    fn copy_notes(&mut self, range: Range<usize>, cx: &mut App) {
        for at in range {
            let note = self.rendered_frame.notes[at].clone();
            let emptied = note.notes.0.get();
            if note.told.replace(emptied) != emptied {
                (note.again)(cx);
            }
            self.next_frame.notes.push(note);
        }
    }

    /// Which frame is being drawn. A part can be laid out twice in one, alone and then with what holds it: what it changes
    /// as it is asked for, from one frame to the next, it changes once.
    pub fn drawing_frame(&self) -> usize {
        self.keeping.frame
    }

    /// How many kept parts ([`kept`]) this window has drawn anew, and how many from the last frame.
    pub fn kept_counts(&self) -> (usize, usize) {
        self.keeping.counts
    }

    /// How many parts were drawn again of what they were built of, laid out otherwise, since the window opened.
    #[cfg(any(test, feature = "test-support"))]
    pub fn drawn_again(&self) -> usize {
        self.keeping.drawn_again
    }

    /// Whether the frame is drawn whole: nothing in it from the last one.
    fn draws_whole(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if self.painted_text.is_some() {
            return true;
        }
        self.refreshing
    }

    /// Whether the last frame has the part whole, to draw it from.
    fn has_record(&self, id: RecordId) -> bool {
        !self.keeping.spent.contains(&id)
            && (self.rendered_frame.records.get(id)).is_some_and(|record| record.paint.is_some())
    }

    /// Whether the last frame shows the part somewhere: one that was laid out and placed alone, as what is copied whole has
    /// what is out of sight, has no place there to be drawn in.
    fn is_shown(&self, facts: &Facts) -> bool {
        (self.rendered_frame.records.get(facts.record)).is_some_and(|record| record.paint.is_some())
    }

    /// What of a part has to be drawn anew for what was notified, or for what answers otherwise now.
    fn change_in(&self, facts: &Rc<Facts>) -> Change {
        let change = match self.changed_in(facts) {
            Change::Inside(_) if facts.owes.get() => Change::Own,
            change => change,
        };
        let same = matches!(&change, Change::Inside(anew) if anew.is_empty());
        if facts.stays.get() && !same && self.can_stay(facts) {
            facts.owes.set(true);
            return Change::Inside(Vec::new());
        }
        change
    }

    /// Whether the last frame has the part as it was last drawn.
    fn can_stay(&self, facts: &Facts) -> bool {
        let last = facts.last.borrow();
        last.sound && last.frame != self.keeping.frame && self.has_record(facts.record)
    }

    /// Why the part has to be drawn anew though nothing it is given is another: for the frame's phases to say.
    fn why_changed(&self, facts: &Rc<Facts>) -> &'static str {
        let last = facts.last.borrow();
        let notified = &self.keeping.notified;
        match () {
            _ if !last.sound => "spoilt",
            _ if last.frame == self.keeping.frame => "thrown away",
            _ if last.restless > 0 => "restless",
            _ if notified.contains(&facts.view) => "notified",
            _ if (last.accessed.iter()).any(|entity| notified.contains(entity)) => "what it reads",
            _ if !(last.reads.asked.iter())
                .all(|(asked, answer)| self.answer(*asked) == *answer) =>
            {
                "what it asks of the window"
            }
            _ if !last.reads.still.iter().all(|still| still()) => "what it watches",
            _ if last.place.is_some() && !self.has_record(facts.record) => "not in the last frame",
            _ => self.keeping.refused.take().unwrap_or("a part in it"),
        }
    }

    /// Has the frame's phases say that the part at `id` was drawn anew, and why.
    fn says_why(&mut self, id: &GlobalElementId, why: impl FnOnce(&Self) -> &'static str) {
        if Phases::said() {
            let why = why(self);
            let name = id.iter().rev().take(2).map(|id| id.to_string());
            let name: Vec<_> = name.collect();
            self.keeping
                .why
                .push(format!("{} ({why})", name.join(" in ")));
        }
    }

    fn changed_in(&self, facts: &Rc<Facts>) -> Change {
        let last = facts.last.borrow();
        let notified = &self.keeping.notified;
        let read = |entity: &EntityId| last.accessed.contains(entity);
        let changed = !last.sound
            // Drawn anew already, and thrown away with what it was in: the last frame has it as it was before.
            || last.frame == self.keeping.frame
            || last.restless > 0
            || notified.contains(&facts.view)
            || match notified.len() < last.accessed.len() {
                true => notified.iter().any(read),
                false => (last.accessed.iter()).any(|entity| notified.contains(entity)),
            }
            || !(last.reads.asked.iter()).all(|(asked, answer)| self.answer(*asked) == *answer)
            || !last.reads.still.iter().all(|still| still())
            // Laid out and shown nowhere, as a list's row measured, it has none.
            || (last.place.is_some() && !self.has_record(facts.record));
        if changed {
            return Change::Own;
        }
        let mut anew = Vec::new();
        for (at, part) in last.inside.iter().enumerate() {
            let apart = at >= last.with;
            if part.of_a_box.borrow().is_some() {
                match self.scrolled(part) {
                    Change::Own => return Change::Own,
                    Change::Inside(parts) => anew.extend(parts),
                }
                continue;
            }
            match self.change_in(part) {
                Change::Own if part.can_be_alone() && self.is_shown(part) => {
                    anew.push((part.clone(), apart))
                }
                Change::Own => return Change::Own,
                Change::Inside(parts) => {
                    anew.extend(
                        parts
                            .into_iter()
                            .map(|(part, within)| (part, within || apart)),
                    );
                }
            }
        }
        Change::Inside(anew)
    }

    /// What of a box that scrolls `part`, one of its, says has to be done for that: nothing, that it goes or is drawn alone,
    /// or that all it is in is drawn anew.
    fn scrolled(&self, part: &Rc<Facts>) -> Change {
        let change = self.changed_in(part);
        let of_a_box = part.of_a_box.borrow();
        match (of_a_box.as_ref(), change) {
            (Some(OfABox::Content(content)), Change::Inside(mut anew)) => {
                if self.scrolls_to(content) != content.at {
                    if self.slide_to(part).is_none() {
                        return Change::Own;
                    }
                    let last = part.last.borrow();
                    let stuck = last.inside.iter().filter(|part| part.is_stuck());
                    anew.extend(stuck.map(|part| (part.clone(), true)));
                    anew.push((part.clone(), true));
                }
                Change::Inside(anew)
            }
            (Some(OfABox::Bars(bars)), change) => {
                let stands =
                    matches!(change, Change::Inside(_)) && *bars.offset.borrow() == bars.at;
                match (stands, self.is_shown(part)) {
                    (true, _) => Change::Inside(Vec::new()),
                    (_, true) => Change::Inside(vec![(part.clone(), true)]),
                    _ => Change::Own,
                }
            }
            (_, change) => change,
        }
    }

    /// Keeps the layout nodes and the element states of a part and of those in it but `anew`, and has the window hear what
    /// they read: false, with none kept, where a node is gone.
    fn keep_part(&mut self, facts: &Rc<Facts>, anew: &[(Rc<Facts>, bool)], cx: &mut App) -> bool {
        // What a box holds goes as it is, and what it reads is read yet.
        let goes = |part: &Facts| {
            matches!(
                &*part.of_a_box.borrow(),
                Some(OfABox::Content(_) | OfABox::Stuck(_))
            )
        };
        let skip =
            |part: &Facts| !goes(part) && anew.iter().any(|(anew, _)| anew.record == part.record);
        let nodes = facts.nodes(&skip);
        if !(self.layout_engine.as_mut()).is_some_and(|engine| engine.keep(&nodes)) {
            return false;
        }
        facts.each(&skip, &mut |part| {
            let last = part.last.borrow();
            let from = self.next_frame.accessed_element_states.len();
            self.next_frame
                .accessed_element_states
                .extend_from_slice(&last.states);
            let to = self.next_frame.accessed_element_states.len();
            self.keeping.states.push(from..to);
            cx.entities
                .extend_accessed(last.accessed.iter().copied().chain([part.view]));
            self.held.drawn(part.view);
        });
        true
    }

    /// Lets go of the layout nodes of a part, and of those in it but the ones drawn alone, to be asked for again.
    fn let_go_around(&mut self, facts: &Rc<Facts>) {
        let nodes = facts.nodes(&|part| self.keeping.is_alone(part.record));
        if let Some(engine) = &mut self.layout_engine {
            engine.let_go(&nodes);
        }
    }

    /// Runs `draw`, in which what is read is read by the part `facts`.
    pub(crate) fn drawing_part<R>(
        &mut self,
        facts: &Rc<Facts>,
        cx: &mut App,
        draw: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        self.keeping.open.get_mut().push(facts.clone());
        let (result, accessed) = cx.detect_accessed_entities(|cx| {
            self.with_rendered_view(facts.view, |window| draw(window, cx))
        });
        self.keeping.open.get_mut().pop();
        facts.last.borrow_mut().accessed.extend(accessed);
        result
    }

    /// [`Self::drawing_part`], in what is around the part.
    fn drawing_inside<R>(
        &mut self,
        facts: &Rc<Facts>,
        cx: &mut App,
        draw: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        self.drawing_part(facts, cx, |window, cx| {
            window.within_surroundings(facts, cx, draw)
        })
    }

    /// Runs `draw` as inside what was around the part, whether that is drawn or not ([`Surroundings`]).
    fn within_surroundings<R>(
        &mut self,
        facts: &Rc<Facts>,
        cx: &mut App,
        draw: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        let around = facts.last.borrow().around.clone();
        let Some((surroundings, around)) = cx.surroundings.clone().zip(around) else {
            return draw(self, cx);
        };
        let (mut draw, mut result) = (Some(draw), None);
        surroundings.within(&*around, cx, &mut |cx| {
            if let Some(draw) = draw.take() {
                result = Some(draw(self, cx));
            }
        });
        result.expect("what is around a part draws it")
    }

    /// The part being drawn and all those it is in, those not drawn now with it too; none where what is being drawn is in
    /// none, or one of them isn't known.
    pub(crate) fn parts_open(&self) -> Option<Vec<EntityId>> {
        let (parts, all) = self.parts_around();
        (all && !parts.is_empty()).then_some(parts)
    }

    /// As [`Self::parts_open`], but those known where not all are: enough for the next frame, which finds one notified from
    /// those around it.
    pub(crate) fn parts_known(&self) -> Option<Vec<EntityId>> {
        let (parts, _) = self.parts_around();
        (!parts.is_empty()).then_some(parts)
    }

    /// The parts open, then those the outermost of them is in, where it is drawn with nothing around it; and whether these are
    /// all there are.
    fn parts_around(&self) -> (Vec<EntityId>, bool) {
        let open = self.keeping.open.borrow();
        let mut parts: Vec<_> = open.iter().map(|part| part.view).collect();
        if !self.keeping.cut {
            return (parts, true);
        }
        let mut outermost = open.first().cloned();
        while let Some(part) = outermost {
            outermost = match &*part.drawn_in.borrow() {
                Some(DrawnIn::Part(around)) => around.upgrade(),
                Some(DrawnIn::Window) => return (parts, true),
                None => None,
            };
            parts.extend(outermost.as_ref().map(|part| part.view));
        }
        (parts, false)
    }

    /// The part being drawn, for what it puts over the window, which reads for it.
    pub(crate) fn open_part(&self) -> Option<Rc<Facts>> {
        self.keeping.open.borrow().last().cloned()
    }

    /// Runs `draw`, of something `part` put over the window: what it reads is the part's.
    pub(crate) fn drawing_over<R>(
        &mut self,
        part: Option<&Rc<Facts>>,
        cx: &mut App,
        draw: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        let open = mem::take(self.keeping.open.get_mut());
        let cut = mem::replace(&mut self.keeping.cut, true);
        let result = match part {
            Some(part) => self.drawing_part(part, cx, draw),
            None => draw(self, cx),
        };
        self.keeping.cut = cut;
        *self.keeping.open.get_mut() = open;
        result
    }

    /// Has the part `facts` known to the one it is in.
    fn enter_part(&mut self, facts: &Rc<Facts>) {
        let cut = self.keeping.cut;
        let around = self.keeping.open.get_mut().last();
        *facts.drawn_in.borrow_mut() = match around {
            Some(around) => Some(DrawnIn::Part(Rc::downgrade(around))),
            None => (!cut).then_some(DrawnIn::Window),
        };
        if let Some(around) = around {
            let inside = &mut around.last.borrow_mut().inside;
            if !inside.iter().any(|part| Rc::ptr_eq(part, facts)) {
                inside.push(facts.clone());
            }
        }
    }

    /// Draws a part anew, and asks for its layout.
    fn lay_out_part(&mut self, facts: &Rc<Facts>, cx: &mut App) -> (AnyElement, LayoutId) {
        self.lay_out_part_in(facts, None, cx)
    }

    /// [`Self::lay_out_part`], with what it is built of in `arena`.
    fn lay_out_part_in(
        &mut self,
        facts: &Rc<Facts>,
        arena: Option<&Rc<RefCell<Arena>>>,
        cx: &mut App,
    ) -> (AnyElement, LayoutId) {
        self.keeping.counts.0 += 1;
        if self.keeping.is_alone(facts.record) {
            // Drawn already, alone, and not as it has to be.
            (self.keeping.alone).retain(|alone| alone.part.record != facts.record);
            // But for those in it that were too: whoever draws what they are in may take them as they are, with their nodes.
            self.let_go_around(facts);
        }
        facts.begin(self);
        facts.last.borrow_mut().id = Some(self.element_id_stack.global_id());
        let (nodes, states) = (
            self.layout_claims(),
            self.next_frame.accessed_element_states.len(),
        );
        let parts = self.keeping.states.len();
        let draw = facts.draw.borrow().clone().expect("a part has its drawing");
        let (element, layout) = self.drawing_inside(facts, cx, |window, cx| {
            within_arena(arena, || {
                let mut element = draw(window, cx);
                let layout = element.request_layout(window, cx);
                (element, layout)
            })
        });
        let mut last = facts.last.borrow_mut();
        last.layout = Some(layout);
        // Taken from the frame's: what is around it asked for the rest.
        last.nodes = self.take_layout_claims(nodes);
        let mut own = Vec::new();
        let mut from = states;
        for part in self.keeping.states.drain(parts..) {
            own.extend_from_slice(&self.next_frame.accessed_element_states[from..part.start]);
            from = part.end;
        }
        own.extend_from_slice(&self.next_frame.accessed_element_states[from..]);
        last.states = own.into();
        (self.keeping.states).push(states..self.next_frame.accessed_element_states.len());
        drop(last);
        (element, layout)
    }

    /// Builds a part anew that is laid out otherwise than it was drawn, in place of its layout `was`. Where it is being sized,
    /// what it is built of is held for the next frame to draw it of again ([`Built`]).
    fn build_in_place(
        &mut self,
        facts: &Rc<Facts>,
        was: LayoutId,
        sizes: bool,
        cx: &mut App,
    ) -> AnyElement {
        let engine = self.layout_engine.as_ref();
        let input = engine.and_then(|engine| engine.laid_out_with(was));
        let stood = engine.and_then(|engine| engine.stood(was));
        self.let_go_around(facts);
        let arena = sizes.then(|| Rc::new(RefCell::new(Arena::new(ROOM))));
        let (element, layout) = self.lay_out_part_in(facts, arena.as_ref(), cx);
        if let Some(arena) = arena {
            let reads = facts.last.borrow().reads.len();
            *facts.built.borrow_mut() = Some(Built {
                element: None,
                layout,
                reads,
                again: false,
                _arena: arena,
            });
            self.catches_up_with(facts, cx);
        }
        self.lay_out_in_place(was, layout, stood, input, cx);
        if layout != was {
            // What it is in keeps the nodes it asked for, which aren't what holds this one now.
            for around in self.keeping.open.get_mut() {
                around.spoil();
            }
        }
        element
    }

    /// What the part `facts` was built of in an earlier frame, ready to be drawn where it is laid out now, as `layout`: none
    /// where it isn't held, or can't be.
    fn take_built(
        &mut self,
        facts: &Rc<Facts>,
        layout: LayoutId,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let mut built = facts.built.borrow_mut();
        let held = built.as_mut()?;
        let element = held.element.take().filter(|_| held.layout == layout);
        // A part in it drawn alone takes its place as that comes to be prepainted, in the node it was held by.
        let mut moved = false;
        facts.each(&|_| false, &mut |part| {
            moved |= (self.keeping.alone.iter())
                .any(|alone| alone.part.record == part.record && alone.moved)
        });
        SAID.set(false);
        let element = element
            .filter(|_| !moved)
            .and_then(|mut element| element.again().then_some(element));
        let Some(element) = element else {
            *built = None;
            return None;
        };
        held.again = true;
        self.keeping.drawn_again += 1;
        let mut last = facts.last.borrow_mut();
        let with = last.with;
        last.frame = self.keeping.frame;
        last.inside.truncate(with);
        last.reads.truncate(held.reads);
        drop(last);
        facts.hidden.set(false);
        facts.unfit.set(false);
        self.catches_up_with(facts, cx);
        Some(element)
    }

    /// Whether something is being sized: the window, or a part in it a moment ago, or `facts` now, to `size`.
    fn is_sizing(&mut self, facts: &Facts, size: crate::Size<Pixels>, cx: &App) -> bool {
        let now = cx.background_executor().clock_now();
        let was = facts
            .last
            .borrow()
            .place
            .as_ref()
            .map(|was| was.bounds.size);
        if was.is_some_and(|was| was != size) {
            self.keeping.sized_at = Some(now);
        }
        self.keeping.drawn_in != self.viewport_size
            || (self.keeping.sized_at).is_some_and(|at| now.saturating_duration_since(at) < RESTS)
    }

    /// Whether what is painted is held to be drawn again, by the part it is in.
    pub(crate) fn holds_what_it_paints(&self) -> bool {
        self.keeping.holds
    }

    /// Prepaints a part drawn anew, in `bounds`.
    fn prepaint_part(
        &mut self,
        facts: &Rc<Facts>,
        element: &mut AnyElement,
        bounds: Bounds<Pixels>,
        cx: &mut App,
    ) {
        let place = Place::of(bounds, self);
        {
            let mut last = facts.last.borrow_mut();
            last.with = last.inside.len();
            last.opened.0 = self.next_frame.stack_opened;
        }
        let shape = self.shape_of(facts);
        let moved = facts.moved_from.take();
        let past = self
            .is_moving(facts, moved, cx)
            .then(|| self.past_the_cut(REACH));
        let around = past.map(|past| self.draw_past_the_cut(past));
        let whole = self.past_the_end(facts, bounds);
        self.content_mask_stack.extend(whole);
        self.prepaint_recorded(facts, cx, |window, cx| {
            window.within_surroundings(facts, cx, |window, cx| {
                element.prepaint(window, cx);
            });
        });
        if whole.is_some() {
            self.content_mask_stack.pop();
        }
        if let Some(around) = around {
            self.content_mask_stack.pop();
            self.cut = around;
        }
        let mut last = facts.last.borrow_mut();
        last.drawn_in = past.or(whole).map(|past| past.bounds);
        last.place = Some(place);
        last.shape = shape;
    }

    /// Prepaints a part anew by `prepaint`, with its record in the frame.
    pub(crate) fn prepaint_recorded<R>(
        &mut self,
        facts: &Rc<Facts>,
        cx: &mut App,
        prepaint: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        let nodes = self.layout_claims();
        let start = self.prepaint_index();
        self.next_frame.records.add(Record {
            id: facts.record,
            under: self.next_frame.dispatch_tree.active_node_id(),
            within: self.hitbox_within,
            prepaint: start.clone()..start,
            paint: None,
            was: None,
        });
        let result = self.drawing_part(facts, cx, prepaint);
        let end = self.prepaint_index();
        if let Some(record) = self.next_frame.records.get_mut(facts.record) {
            record.prepaint.end = end;
        }
        facts.last.borrow_mut().later = self.take_layout_claims(nodes);
        result
    }

    /// Paints a part drawn anew.
    pub(crate) fn paint_part(&mut self, facts: &Rc<Facts>, element: &mut AnyElement, cx: &mut App) {
        let holds = facts.built.borrow().is_some();
        let around = mem::replace(&mut self.keeping.holds, holds);
        let whole = (facts.last.borrow().drawn_in)
            .filter(|_| self.cut.is_some())
            .map(|bounds| ContentMask { bounds });
        self.paint_recorded(facts, Some(REACH), cx, |window, cx| {
            window.content_mask_stack.extend(whole);
            window.drawing_inside(facts, cx, |window, cx| element.paint(window, cx));
            if whole.is_some() {
                window.content_mask_stack.pop();
            }
        });
        self.keeping.holds = around;
    }

    /// Paints a part anew by `paint`, `reach` past what shows of it where it was drawn past that, with its record in the
    /// frame.
    fn paint_recorded(
        &mut self,
        facts: &Rc<Facts>,
        reach: Option<Pixels>,
        cx: &mut App,
        paint: impl FnOnce(&mut Self, &mut App),
    ) {
        let painted = self.painted_by();
        let start = self.paint_index();
        facts.last.borrow_mut().opened.1 = self.next_frame.stack_opened;
        let shows = self.shows_in(self.content_mask());
        let past = reach.filter(|_| {
            facts.last.borrow().drawn_in.is_some()
                && self.next_frame.scene.takes_cut()
                && self.rotation() == crate::TransformationMatrix::unit()
        });
        if let Some(reach) = past {
            let around = self.draw_past_the_cut(self.past_the_cut(reach));
            let clip = self.next_frame.scene.start_cut(shows);
            paint(self, cx);
            self.next_frame.scene.end_cut(clip);
            self.content_mask_stack.pop();
            self.cut = around;
        } else {
            paint(self, cx);
        }
        let end = self.paint_index();
        if let Some(record) = self.next_frame.records.get_mut(facts.record) {
            record.paint = Some(start..end);
        }
        let mut last = facts.last.borrow_mut();
        // What ends far from it can go on in every frame, as the window is sized.
        let stays = last.restless > 0
            && (last.painted).stands_by(
                &painted,
                last.place.as_ref(),
                self.viewport_size(),
                self.scale_factor(),
            );
        last.restless -= u8::from(stays);
        last.painted = painted;
    }

    /// Whether what is drawn anew now is about to be moved, as one that travels.
    fn is_moving(&self, facts: &Facts, moved: bool, cx: &App) -> bool {
        let now = cx.background_executor().clock_now();
        let lately = (self.keeping.travelled_at)
            .is_some_and(|at| now.saturating_duration_since(at) < MOVING);
        facts.travels.get() && self.cut.is_none() && !self.is_read_whole() && (moved || lately)
    }

    /// Where a part that travels is drawn, of which the content mask shows.
    fn past_the_cut(&self, reach: Pixels) -> ContentMask<Pixels> {
        let scale = match self.invalidator.is_painting() {
            true => self.paint_scale().scale,
            false => 1.,
        };
        ContentMask {
            bounds: self.content_mask().bounds.dilate(reach * scale),
        }
    }

    /// Where a part that travels, in `bounds` at the end of what is drawn ahead of what shows, is drawn: all of it, unless it is
    /// tall, or it would be drawn again in each frame for as long as it takes to come in.
    fn past_the_end(&self, facts: &Facts, bounds: Bounds<Pixels>) -> Option<ContentMask<Pixels>> {
        let (mask, around) = (self.content_mask().bounds, bounds.dilate(SHADOW));
        let ends = self.cut.is_some()
            && facts.travels.get()
            && self.paint_scale().is_identity()
            && bounds.size.height <= REACH
            && bounds.size.width <= mask.size.width
            && !mask.intersect(&around).is_empty()
            && mask.intersect(&around) != around;
        ends.then(|| ContentMask {
            bounds: mask.union(&around),
        })
    }

    /// Has what is drawn from now on drawn in `past`, and cut to the content mask as it shows; what cut it before.
    fn draw_past_the_cut(&mut self, past: ContentMask<Pixels>) -> Option<ContentMask<Pixels>> {
        let around = self.cut.replace(self.content_mask());
        self.content_mask_stack.push(past);
        around
    }

    /// Where the window draws what `cut` shows.
    fn shows_in(&self, cut: ContentMask<Pixels>) -> Bounds<ScaledPixels> {
        match self.paint_scale().is_identity() || self.paint_scale().zoomed {
            true => self.snap_bounds(cut.bounds),
            false => self.cover_bounds(cut.bounds),
        }
    }

    /// What is drawn now says how it stands in the window otherwise than by being drawn there, so no part it is in is put
    /// elsewhere as it is ([`Kept::travels`]).
    pub fn stands_here(&self) {
        for part in self.keeping.open.borrow().iter() {
            part.stands.set(true);
        }
    }

    /// The boxes what is prepainted now is in, for what remembers from frame to frame where it stands: what they hold goes as
    /// they scroll with nothing of it drawn.
    pub fn stands_in(&self) -> StandsIn {
        let open = self.keeping.open.borrow();
        let boxes = open
            .iter()
            .filter_map(|part| match &*part.of_a_box.borrow() {
                Some(OfABox::Content(content)) => Some((content.gone.clone(), content.at)),
                _ => None,
            });
        StandsIn(boxes.collect())
    }

    /// What says where it stood in the last frame is told of this one from now on, which is drawn.
    pub(crate) fn boxes_are_shown(&mut self) {
        for gone in self.keeping.gone.drain(..) {
            gone.shown.set(gone.next.get());
        }
    }

    /// A box is scrolled `at` in the frame being drawn.
    fn goes(&mut self, gone: &Rc<Gone>, at: Point<Pixels>) {
        gone.next.set(at);
        if gone.shown.get() != at {
            self.keeping.gone.push(gone.clone());
        }
    }

    /// What is drawn now keeps to a place in the window as what it is in scrolls: that is then drawn anew for each frame.
    pub fn sticks_here(&self) {
        for part in self.keeping.open.borrow().iter() {
            part.sticks.set(true);
        }
    }

    /// `offset` in whole pixels of the device, as Chromium's compositor puts what it scrolls.
    pub(crate) fn whole_offset(&self, offset: Point<Pixels>) -> Point<Pixels> {
        let scale = self.scale_factor() * self.paint_scale().scale;
        offset.map(|by| px((by.0 * scale).round() / scale))
    }

    fn scrolls_to(&self, content: &Content) -> Point<Pixels> {
        let (offset, max) = (*content.offset.borrow(), content.max);
        self.whole_offset(Point::new(
            offset.x.clamp(-max.x, px(0.)),
            offset.y.clamp(-max.y, px(0.)),
        ))
    }

    /// How what a box holds goes to where it is scrolled; none where it has to be drawn there.
    fn slide_to(&self, facts: &Rc<Facts>) -> Option<Travel> {
        let refused = match self.slides_to(facts) {
            Ok(travel) => return Some(travel),
            Err(why) => why,
        };
        // For the frame's phases to say.
        self.keeping.refused.set(Some(refused));
        None
    }

    fn slides_to(&self, facts: &Rc<Facts>) -> Result<Travel, &'static str> {
        let of_a_box = facts.of_a_box.borrow();
        let Some(OfABox::Content(content)) = &*of_a_box else {
            return Err("what scrolls is no box");
        };
        let by = self.scrolls_to(content) - content.at;
        let last = facts.last.borrow();
        let (Some(place), Some(drawn_in)) = (last.place.as_ref(), last.drawn_in) else {
            return Err("it scrolled, and isn't drawn ahead yet");
        };
        let shown = place.content_mask.bounds;
        let record = self.rendered_frame.records.get(facts.record);
        let Some((record, paint)) = record.and_then(|it| Some((it, it.paint.as_ref()?))) else {
            return Err("it scrolled, and isn't in the last frame");
        };
        let scale = self.scale_factor() * place.paint_scale.scale;
        // What sticks in it goes by whole pixels of the device too, or it would be drawn between them.
        let whole = |by: Pixels| (by.0 * scale - (by.0 * scale).round()).abs() < 1. / 128.;
        let mut stuck = last.inside.iter().filter(|part| part.is_stuck());
        let refused = match () {
            _ if self.cut.is_some() => "it scrolled, in what is drawn ahead itself",
            _ if self.keeping.pressing || self.captured_hitbox().is_some() => {
                "it scrolled as the pointer held something"
            }
            _ if self.is_read_whole() => "it scrolled as it is read",
            _ if last.restless > 0 => "it scrolled, and is painted otherwise",
            _ if !shown.is_empty() && (drawn_in + by).intersect(&shown) != shown => {
                "it scrolled past what was drawn ahead"
            }
            _ if self.shows_unfit(facts, by, shown) => {
                "it scrolled to what isn't drawn as it is laid out yet"
            }
            _ if facts.sticks.get() => "it scrolled with what keeps its place",
            _ if !record.prepaint.start.only_itself_to(&record.prepaint.end) => {
                "it scrolled with something open from it"
            }
            _ if !paint.start.only_drawn_to(&paint.end) => "it scrolled with a field in it",
            _ if !(self.rendered_frame.scene).can_move(paint.start.scene_to(&paint.end)) => {
                "it scrolled with what can't be moved"
            }
            _ if !stuck.all(|part| {
                let by = part.stuck_by(by);
                whole(by.x) && whole(by.y)
            }) =>
            {
                "what sticks in it came to its place"
            }
            _ => {
                return Ok(Travel {
                    by,
                    cut: place.content_mask,
                    drawn: by.map(|by| ScaledPixels((by.0 * scale).round())),
                    shows: Bounds::default(),
                    starts: None,
                });
            }
        };
        Err(refused)
    }

    /// Whether something in the part `facts`, `by` from where it is, shows in `shown` that was left as it was drawn out of
    /// sight, and would be seen to be ([`Self::hides_at`]).
    fn shows_unfit(&self, facts: &Rc<Facts>, by: Point<Pixels>, shown: Bounds<Pixels>) -> bool {
        let behind = self.keeping.behind.iter().filter_map(Weak::upgrade);
        let unfit: SmallVec<[RecordId; 4]> = behind
            .filter(|part| part.hidden.get() && part.unfit.get())
            .filter(|part| {
                (part.last.borrow().place.as_ref())
                    .is_some_and(|place| (place.bounds + by).dilate(SHADOW).intersects(&shown))
            })
            .map(|part| part.record)
            .collect();
        let mut within = false;
        if !unfit.is_empty() {
            self.each_within(facts, &mut |part| within |= unfit.contains(&part.record));
        }
        within
    }

    /// Prepaints by `prepaint` what is laid out in `bounds` and sticks as `keeps` says, in a box that scrolls. Where that
    /// slides ([`crate::StatefulInteractiveElement::slides`]), it is put where it comes to be as it does.
    pub fn prepaint_stuck(
        &mut self,
        bounds: Bounds<Pixels>,
        keeps: Keeps,
        cx: &mut App,
        prepaint: impl FnOnce(&mut Self, &mut App),
    ) -> Stuck {
        let holder = self
            .open_part()
            .and_then(|part| match &*part.of_a_box.borrow() {
                Some(OfABox::Content(content)) => Some(content.holder.clone()),
                _ => None,
            });
        let offset = self.element_offset() + keeps(Point::default());
        let Some(holder) = holder else {
            // In something else that box holds, or in one that is drawn as it scrolls.
            self.sticks_here();
            self.with_absolute_element_offset(offset, |window| prepaint(window, cx));
            return Stuck(None);
        };
        let facts = Facts::new(None, self, cx);
        self.with_absolute_element_offset(offset, |window| {
            window.begins_in_a_box(&facts, bounds + keeps(Point::default()), cx);
            *facts.of_a_box.borrow_mut() = Some(OfABox::Stuck(StuckAt {
                keeps,
                gone: Point::default(),
                holder,
            }));
            window.prepaint_recorded(&facts, cx, prepaint);
        });
        Stuck(Some(facts))
    }

    /// Paints by `paint` what [`Self::prepaint_stuck`] prepainted.
    pub fn paint_stuck(
        &mut self,
        stuck: &Stuck,
        cx: &mut App,
        paint: impl FnOnce(&mut Self, &mut App),
    ) {
        match &stuck.0 {
            Some(facts) => self.paint_in_a_box(facts, cx, paint),
            None => paint(self, cx),
        }
    }

    /// Calls `each` with every part in `facts`: in what a box holds, those the last frame has there.
    fn each_within(&self, facts: &Rc<Facts>, each: &mut dyn FnMut(&Rc<Facts>)) {
        let mut each = |part: &Rc<Facts>| {
            if part.record != facts.record {
                each(part);
            }
        };
        let holder = match &*facts.of_a_box.borrow() {
            Some(OfABox::Content(content)) => content.holder.upgrade(),
            Some(OfABox::Stuck(stuck)) => stuck.holder.upgrade(),
            _ => None,
        };
        let records = &self.rendered_frame.records;
        let (Some(holder), Some(record)) = (holder, records.get(facts.record)) else {
            return facts.each(&|_| false, &mut each);
        };
        let range = record.prepaint.start.records_index..record.prepaint.end.records_index;
        let mut within: FxHashSet<RecordId> = (records.all[range].iter())
            .map(|record| record.id)
            .collect();
        // What sticks in it has what is in that go with it.
        for stuck in (facts.last.borrow().inside.iter()).filter(|part| part.is_stuck()) {
            if let Some(record) = records.get(stuck.record) {
                let start = record.prepaint.start.records_index;
                for one in &records.all[start..record.prepaint.end.records_index] {
                    within.remove(&one.id);
                }
            }
        }
        holder.each(&|_| false, &mut |part| {
            if within.contains(&part.record) {
                each(part);
            }
        });
    }

    /// A part for each of what a box that scrolls is made of, for its state to keep.
    pub(crate) fn part_of_a_box(&mut self, cx: &mut App) -> Rc<Facts> {
        Facts::new(None, self, cx)
    }

    /// Prepaints by `prepaint` what a box in a part holds, scrolled by `offset` as far as `max`, whose box is `bounds`, for
    /// it to go with that as it is drawn: past what shows of it, so there is more to come into sight.
    pub(crate) fn prepaint_content<R>(
        &mut self,
        facts: &Rc<Facts>,
        bounds: Bounds<Pixels>,
        (offset, max): (&Rc<RefCell<Point<Pixels>>>, Point<Pixels>),
        cx: &mut App,
        prepaint: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        let at = self.whole_offset(*offset.borrow());
        let holder = self
            .open_part()
            .map_or_else(Weak::new, |part| Rc::downgrade(&part));
        // It scrolled, or was let rest since it was first drawn: until then it is drawn as anything is.
        let ready = match &*facts.of_a_box.borrow() {
            Some(OfABox::Content(content)) => facts.travels.get() || content.at != at,
            _ => false,
        };
        facts.travels.set(ready);
        let gone = match &*facts.of_a_box.borrow() {
            Some(OfABox::Content(content)) => content.gone.clone(),
            _ => Rc::default(),
        };
        self.goes(&gone, at);
        self.begins_in_a_box(facts, bounds, cx);
        *facts.of_a_box.borrow_mut() = Some(OfABox::Content(Content {
            offset: offset.clone(),
            at,
            max,
            holder,
            gone,
        }));
        let past = (ready && self.cut.is_none() && !self.is_read_whole()).then(|| ContentMask {
            bounds: self.content_mask().bounds.dilate(AHEAD),
        });
        let around = past.map(|past| self.draw_past_the_cut(past));
        let result = self.prepaint_recorded(facts, cx, prepaint);
        if let Some(around) = around {
            self.content_mask_stack.pop();
            self.cut = around;
        }
        facts.last.borrow_mut().drawn_in = past.map(|past| past.bounds);
        if !ready {
            self.readies(facts, cx);
        }
        result
    }

    /// Prepaints the scrollbars of a box in a part, for them to be drawn alone as it scrolls.
    pub(crate) fn prepaint_bars(
        &mut self,
        facts: &Rc<Facts>,
        bounds: Bounds<Pixels>,
        offset: &Rc<RefCell<Point<Pixels>>>,
        draw: DrawBars,
        cx: &mut App,
    ) -> Option<DrawnScrollbars> {
        self.begins_in_a_box(facts, bounds, cx);
        *facts.of_a_box.borrow_mut() = Some(OfABox::Bars(Bars {
            offset: offset.clone(),
            at: *offset.borrow(),
            draw: draw.clone(),
        }));
        self.prepaint_recorded(facts, cx, |window, cx| draw(window, cx))
    }

    fn begins_in_a_box(&mut self, facts: &Rc<Facts>, bounds: Bounds<Pixels>, cx: &mut App) {
        self.enter_part(facts);
        facts.begin(self);
        cx.entities.extend_accessed([facts.view]);
        let place = Place::of(bounds, self);
        let mut last = facts.last.borrow_mut();
        last.id = Some(self.element_id_stack.global_id());
        last.opened.0 = self.next_frame.stack_opened;
        last.place = Some(place);
    }

    /// Paints by `paint` what [`Self::prepaint_content`] or [`Self::prepaint_bars`] prepainted.
    pub(crate) fn paint_in_a_box(
        &mut self,
        facts: &Rc<Facts>,
        cx: &mut App,
        paint: impl FnOnce(&mut Self, &mut App),
    ) {
        let past = facts.last.borrow().drawn_in.is_some().then_some(AHEAD);
        self.paint_recorded(facts, past, cx, |window, cx| {
            window.drawing_part(facts, cx, paint);
        });
    }

    /// Has what a box holds drawn past what shows of it a moment after it was first drawn, for its first scroll to have it:
    /// once nothing moves, as what it is in as it opens, a frame of which that would be too much for.
    fn readies(&mut self, facts: &Rc<Facts>, cx: &mut App) {
        let facts = Rc::downgrade(facts);
        self.once_still_after(READY, cx, move |window, _| {
            if let Some(facts) = facts.upgrade()
                && !facts.travels.replace(true)
            {
                facts.spoil();
                window.draw_what_changed();
            }
        });
    }

    /// Runs `then` a moment from now, once nothing moves: neither what the scene moves once, nor what a view moves, asking
    /// for each next frame ([`Self::request_animation_frame`]). For work that no frame of a motion has the time for. What a view moves
    /// for ever is waited for no longer than a second.
    pub fn once_still(&self, cx: &App, then: impl FnOnce(&mut Window, &mut App) + 'static) {
        self.once_still_after(RESTS, cx, then);
    }

    /// Where the scene moves something once, as a dialog that opens, runs `then` as that ends, and says so; else runs nothing.
    /// For what comes in the midst of it and takes longer to draw than one of its frames: nothing waits where nothing moves.
    pub fn once_moved(&self, cx: &App, then: impl FnOnce(&mut Window, &mut App) + 'static) -> bool {
        let now = cx.background_executor().now();
        let Some(mut wait) = self.rendered_frame.scene.moves_for(now) else {
            return false;
        };
        let window = self.handle;
        cx.spawn(async move |cx| {
            let mut then = Some(then);
            loop {
                cx.background_executor().timer(wait).await;
                let done = window.update(cx, |_, window, cx| {
                    let now = cx.background_executor().now();
                    if let Some(yet) = window.rendered_frame.scene.moves_for(now) {
                        wait = yet;
                        return false;
                    }
                    // What comes in as it is shown starts as that is: nothing else moves for the time to hold up.
                    crate::executor::pressed();
                    // It may move as it comes in: what waits for all to be still looks again once it is drawn.
                    window.keeping.asked.set(window.keeping.asked.get() + 1);
                    if let Some(then) = then.take() {
                        then(window, cx);
                    }
                    true
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
        true
    }

    fn once_still_after(
        &self,
        first: Duration,
        cx: &App,
        then: impl FnOnce(&mut Window, &mut App) + 'static,
    ) {
        let (window, mut stirred) = (self.handle, self.stirred());
        cx.spawn(async move |cx| {
            let (mut wait, mut then) = (first, Some(then));
            loop {
                cx.background_executor().timer(wait).await;
                wait = RESTS;
                let done = window.update(cx, |_, window, cx| {
                    if window.stirs(&mut stirred, cx) {
                        return false;
                    }
                    if let Some(then) = then.take() {
                        then(window, cx);
                    }
                    true
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
    }

    /// How often a view had asked for its next frame by now, for [`Self::stirs`] to tell whether one has since.
    fn stirred(&self) -> Stirred {
        Stirred {
            asked: self.keeping.asked.get(),
            for_long: 0,
        }
    }

    /// Whether something moves: by the scene, or by a view that asked for its next frame since this was last asked, a rest ago.
    fn stirs(&self, was: &mut Stirred, cx: &App) -> bool {
        if (self.rendered_frame.scene).moves_once(cx.background_executor().clock_now()) {
            was.asked = self.keeping.asked.get();
            return true;
        }
        let asked = self.keeping.asked.get();
        if mem::replace(&mut was.asked, asked) == asked {
            was.for_long = 0;
            return false;
        }
        was.for_long += 1;
        RESTS * was.for_long < FOR_EVER
    }

    /// Prepaints what of a box that scrolled `record` of the last frame is.
    fn prepaint_of_a_box(&mut self, part: &Rc<Facts>, cx: &mut App) {
        let at = (self.keeping.alone.iter()).position(|alone| alone.part.record == part.record);
        let Some(mut alone) = at.map(|at| self.keeping.alone.swap_remove(at)) else {
            return;
        };
        alone.prepainted = true;
        let place = alone.place.clone();
        let draws = match &mut *part.of_a_box.borrow_mut() {
            Some(OfABox::Bars(bars)) => {
                bars.at = *bars.offset.borrow();
                Some(bars.draw.clone())
            }
            _ => None,
        };
        if let Some(draw) = draws {
            alone.bars = self.in_place_of(part, Some(&place), cx, |window, cx| {
                window.keeping.counts.0 += 1;
                let id = part.last.borrow().id.clone();
                part.begin(window);
                {
                    let mut last = part.last.borrow_mut();
                    (last.id, last.place) = (id, Some(place.clone()));
                }
                window.prepaint_recorded(part, cx, |window, cx| draw(window, cx))
            });
        } else if part.is_stuck() {
            let by = self
                .keeping
                .travel
                .map_or(Point::default(), |travel| travel.by);
            let travels = part.stuck_by(by);
            if let Some(OfABox::Stuck(stuck)) = &mut *part.of_a_box.borrow_mut() {
                stuck.gone += by;
            }
            self.slides(part, &mut alone, travels, cx);
        } else if let Some(travel) = self.slide_to(part) {
            if let Some(OfABox::Content(content)) = &mut *part.of_a_box.borrow_mut() {
                content.at = content.at + travel.by;
                let (gone, at) = (content.gone.clone(), content.at);
                self.goes(&gone, at);
            }
            self.slides(part, &mut alone, travel.by, cx);
            self.keeping.adrift.push(Rc::downgrade(part));
            self.has_moved(travel.by, cx);
        } else {
            // It could a moment ago, as the frame was asked for.
            self.keeping.unsound = true;
        }
        self.keeping.alone.push(alone);
    }

    /// Prepaints `part`, of a box, `by` from where the last frame has it.
    fn slides(&mut self, part: &Rc<Facts>, alone: &mut Alone, by: Point<Pixels>, cx: &mut App) {
        let place = alone.place.clone();
        let to = Place {
            bounds: place.bounds + by,
            offset: place.offset + by,
            ..place.clone()
        };
        let scale = self.scale_factor() * place.paint_scale.scale;
        let travel = Travel {
            by,
            cut: place.cut.unwrap_or(place.content_mask),
            drawn: by.map(|by| ScaledPixels((by.0 * scale).round())),
            shows: Bounds::default(),
            starts: None,
        };
        self.in_place_of(part, Some(&place), cx, |window, cx| {
            window.prepaint_moved(part, to.clone(), travel, cx);
        });
        alone.place = to;
    }

    /// Whether all that was drawn at `was`, in the box being prepainted, showed: cut by nothing the way that scrolls, and by
    /// the box alone the other way, as it is however far that goes.
    fn was_whole(&self, was: &Place) -> bool {
        let max = self.keeping.open.borrow().iter().rev().find_map(|part| {
            match &*part.of_a_box.borrow() {
                Some(OfABox::Content(content)) => Some(content.max),
                _ => None,
            }
        });
        let Some(max) = max.filter(|_| was.cut.is_none()) else {
            return false;
        };
        let past = |scrolls: Pixels| if scrolls > px(0.) { SHADOW } else { px(0.) };
        let around = was.bounds.extend(crate::Edges {
            left: past(max.x),
            right: past(max.x),
            top: past(max.y),
            bottom: past(max.y),
        });
        was.content_mask.bounds.intersect(&around) == around
    }

    /// How the part `facts`, drawn from the last frame, goes to `place`; none where it has to be drawn there.
    fn travel_to(&self, facts: &Rc<Facts>, place: &Place) -> Option<Travel> {
        // As the window is sized, what stands in the middle of it, or at its other end, goes along with that: no pointer is at
        // anything in it meanwhile.
        let sized = self.keeping.drawn_in != self.viewport_size;
        // So does what a box holds that is scrolled past what was drawn of it ahead, and is drawn there.
        let along = sized || self.cut.is_some();
        if !(facts.travels.get() || along)
            || self.keeping.pressing
            || self.captured_hitbox().is_some()
            || self.is_read_whole()
        {
            return None;
        }
        let last = facts.last.borrow();
        let was = last.place.as_ref()?;
        // In what is drawn past what shows of it, all in reach of a scroll was. So it goes along as what it is in is drawn again,
        // ahead or not, and was itself: each is as it starts to move, and the other is by then.
        let between = facts.travels.get()
            && was.cut.is_some() != place.cut.is_some()
            && !self.keeping.landing;
        // One that was all in sight as what it is in wasn't drawn past that yet is as it would be drawn in it.
        let first = along && place.cut.is_some() && self.was_whole(was);
        let ahead = (was.cut.is_some() && (along || between)) || first;
        let ahead = ahead.then_some(was.content_mask.bounds);
        let drawn_in = last.drawn_in.or(ahead)?;
        let by = place.bounds.origin - was.bounds.origin;
        // Neither its size nor how it is drawn changed. How it came there, by its own layout or by what scrolls it, is no
        // concern of what is in it.
        let mut there = Place {
            bounds: Bounds::new(place.bounds.origin, was.bounds.size),
            offset: place.offset,
            content_mask: place.content_mask,
            carried: was.carried_at(place),
            ..was.clone()
        };
        // What holds it goes too, with its round corners and all it shows in: far from those, they cut it nowhere.
        let clear = |place: &Place| {
            place.rounded_mask.is_none_or(|(clip, radii)| {
                let clip = Rounding {
                    bounds: clip.scale(1.),
                    corner_radii: radii.scale(1.),
                };
                let around = place.bounds.dilate(SHADOW).scale(1.);
                clip.corners_in(around).iter().all(Option::is_none)
            })
        };
        if along && clear(was) && clear(place) {
            there.rounded_mask = place.rounded_mask;
            there.cut = was.cut.and(place.cut);
        }
        if between || first {
            there.cut = place.cut;
        }
        // What the round corners around it cut of it then, they cut where it goes.
        if first && !clear(was) {
            return None;
        }
        if last.restless > 0 || there != *place {
            return None;
        }
        // In what is drawn past what shows of it, all that is to be there was drawn: one that comes to the end of that isn't drawn
        // again, and one that comes in from it was drawn whole ([`Window::past_the_end`]).
        if place.cut.is_some() {
            let needs = (place.content_mask.bounds).intersect(&place.bounds.dilate(SHADOW));
            if !first && !needs.is_empty() && (drawn_in + by).intersect(&needs) != needs {
                return None;
            }
        }
        // By whole pixels of the device, or it would be drawn between them.
        let scale = self.scale_factor() * place.paint_scale.scale;
        let whole = |by: Pixels| {
            let by = by.0 * scale;
            ((by - by.round()).abs() < 1. / 128.).then(|| ScaledPixels(by.round()))
        };
        let drawn = Point::new(whole(by.x)?, whole(by.y)?);
        // All that shows of it there was drawn.
        let shown = place.cut.unwrap_or(place.content_mask);
        let shown = shown.bounds.intersect(&place.bounds.dilate(SHADOW));
        let drawn_in = drawn_in + by;
        if !shown.is_empty() && drawn_in.intersect(&shown) != shown {
            return None;
        }
        // Nothing in it stands where it was drawn, nor was laid out otherwise since, out of sight ([`Self::hides_at`]).
        let mut stands = false;
        facts.each(&|_| false, &mut |part| {
            stands |= part.stands.get() || part.hidden.get();
        });
        let record = self.rendered_frame.records.get(facts.record)?;
        let paint = record.paint.as_ref()?;
        if stands
            || !record.prepaint.start.only_itself_to(&record.prepaint.end)
            || !paint.start.only_drawn_to(&paint.end)
        {
            return None;
        }
        let (scene, painted) = (&self.rendered_frame.scene, paint.start.scene_to(&paint.end));
        if !scene.can_move(painted.clone()) && !(first && scene.can_start_to_move(painted)) {
            return None;
        }
        Some(Travel {
            by,
            cut: place.cut.unwrap_or(place.content_mask),
            drawn,
            shows: Bounds::default(),
            starts: first.then_some((was.content_mask, place.content_mask)),
        })
    }

    /// How the part `facts`, laid out otherwise than it was drawn, goes to `place` as it is, where neither shows any of it:
    /// as a window or what divides it is sized, a list has each of its rows as wide as it, however few are in sight. It is
    /// drawn as it is laid out as it comes into sight, or once that rests ([`Self::hides`]).
    fn hides_at(&self, facts: &Rc<Facts>, place: &Place, cx: &App) -> Option<Travel> {
        if self.keeping.catches_all || self.is_read_whole() {
            return None;
        }
        let last = facts.last.borrow();
        let was = last.place.as_ref()?;
        // What scrolls comes into sight in a moment, and is moved alone, which [`Kept::travels`] is for: but beside what is sized.
        let beside = || {
            let now = cx.background_executor().clock_now();
            self.keeping.drawn_in != self.viewport_size
                || (self.keeping.sized_at)
                    .is_some_and(|at| now.saturating_duration_since(at) < RESTS)
        };
        if facts.travels.get()
            && place.bounds.size == was.bounds.size
            && (place.offset != was.offset || !beside())
        {
            return None;
        }
        let there = Place {
            bounds: place.bounds,
            offset: place.offset,
            content_mask: place.content_mask,
            rounded_mask: place.rounded_mask,
            cut: place.cut,
            ..was.clone()
        };
        if there != *place {
            return None;
        }
        let by = place.bounds.origin - was.bounds.origin;
        // In what is drawn past what shows of it, all that is in reach of a scroll is to have been drawn. One that is as it was
        // of another size, or as other round corners cut it, isn't to be seen so: what scrolls is drawn as that comes.
        let mut unfit = false;
        if place.cut.is_some() || was.cut.is_some() {
            if facts.travels.get() || place.cut.is_none() || was.cut.is_none() {
                return None;
            }
            let (around, to) = (was.bounds.dilate(SHADOW), place.bounds.dilate(SHADOW));
            let past = !was.content_mask.bounds.intersects(&around)
                && !place.content_mask.bounds.intersects(&to);
            if !past && was.content_mask.bounds.intersect(&around) != around {
                return None;
            }
            unfit = was.bounds.size != place.bounds.size || was.rounded_mask != place.rounded_mask;
        }
        // What shows, of what was drawn past that.
        let (was_in, now_in) = (
            was.cut.unwrap_or(was.content_mask),
            place.cut.unwrap_or(place.content_mask),
        );
        // What is laid out under a mask of nothing may be painted whole, as what hears no pointer is.
        let shows = |bounds: Bounds<Pixels>, mask: &ContentMask<Pixels>| {
            let within = match mask.bounds.is_empty() {
                true => Bounds::new(Point::default(), self.viewport_size),
                false => mask.bounds,
            };
            within.intersects(&bounds.dilate(SHADOW))
        };
        if shows(was.bounds, &was_in)
            || shows(was.bounds + by, &now_in)
            || shows(place.bounds, &now_in)
        {
            return None;
        }
        let record = self.rendered_frame.records.get(facts.record)?;
        let paint = record.paint.as_ref()?;
        if !record.prepaint.start.only_itself_to(&record.prepaint.end)
            || !paint.start.only_drawn_to(&paint.end)
            || !(self.rendered_frame.scene).can_move(paint.start.scene_to(&paint.end))
        {
            return None;
        }
        let scale = self.scale_factor() * place.paint_scale.scale;
        facts.unfit.set(facts.unfit.get() || unfit);
        Some(Travel {
            by,
            cut: now_in,
            drawn: by.map(|by| ScaledPixels((by.0 * scale).round())),
            shows: Bounds::default(),
            starts: None,
        })
    }

    /// The part `facts` is out of sight, and not drawn as it is laid out: it is once what did that rests.
    fn hides(&mut self, facts: &Rc<Facts>, cx: &mut App) {
        // Drawn past what showed of it, it was as it was laid out then.
        facts.last.borrow_mut().drawn_in = None;
        if !facts.hidden.replace(true) {
            self.keeping.behind.push(Rc::downgrade(facts));
        }
        self.catches_up_later(cx);
    }

    /// The part `facts` is drawn of what it was built of for another size, or is to be: it is built again, or what it was built of
    /// let go, once what sizes it rests.
    fn catches_up_with(&mut self, facts: &Rc<Facts>, cx: &mut App) {
        let part = Rc::downgrade(facts);
        if !self.keeping.behind.iter().any(|there| there.ptr_eq(&part)) {
            self.keeping.behind.push(part);
        }
        self.catches_up_later(cx);
    }

    /// Has the parts behind drawn as they are to be, a few at a time, once what put them there rests.
    fn catches_up_later(&mut self, cx: &mut App) {
        self.keeping.hidden_at = Some(cx.background_executor().clock_now());
        if self.keeping.catching_up.is_some() {
            return;
        }
        let (window, mut stirred) = (self.handle, self.stirred());
        self.keeping.catching_up = Some(cx.spawn(async move |cx| {
            let mut wait = RESTS;
            loop {
                cx.background_executor().timer(wait).await;
                let done = window.update(cx, |_, window, cx| {
                    let now = cx.background_executor().clock_now();
                    let since = (window.keeping.hidden_at)
                        .map_or(RESTS, |at| now.saturating_duration_since(at));
                    if since < RESTS {
                        wait = RESTS - since;
                        return false;
                    }
                    if window.stirs(&mut stirred, cx) {
                        wait = RESTS;
                        return false;
                    }
                    wait = NEXT;
                    if window.catches_up(BEHIND) {
                        window.draw_what_changed();
                    }
                    let done = window.keeping.behind.is_empty();
                    if done {
                        window.keeping.catching_up = None;
                    }
                    done
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    /// Has as many as `most` of the parts behind drawn as they are to be in the next frame: whether there is any.
    fn catches_up(&mut self, most: usize) -> bool {
        let mut drawn = 0;
        while drawn < most
            && let Some(part) = self.keeping.behind.pop()
        {
            let Some(part) = part.upgrade() else {
                continue;
            };
            let built = part.built.borrow_mut().take();
            if part.hidden.get() || built.is_some_and(|built| built.again) {
                part.spoil();
                drawn += 1;
            }
        }
        drawn > 0
    }

    /// Has all those out of sight that aren't drawn as they are laid out drawn so in the next frame: whether there is any. One
    /// drawn of what it was built of before is.
    fn catches_up_hidden(&mut self) -> bool {
        let mut any = false;
        self.keeping.behind.retain(|part| {
            let Some(part) = part.upgrade() else {
                return false;
            };
            let hidden = part.hidden.get();
            if hidden {
                part.spoil();
                any = true;
            }
            !hidden
        });
        any
    }

    /// Prepaints the part `facts` as the last frame has it, at `place`.
    fn prepaint_moved(&mut self, facts: &Rc<Facts>, place: Place, travel: Travel, cx: &mut App) {
        let (by, outer) = (travel.by, place.rounded_mask);
        let offset = (facts.last.borrow().place.as_ref())
            .map_or(Point::default(), |was| place.offset - was.offset);
        // Out of what was drawn ahead, it was all the same.
        {
            let mut last = facts.last.borrow_mut();
            let (crossed, ahead) = match &last.place {
                Some(was) if was.cut.is_some() != place.cut.is_some() => {
                    (true, was.cut.map(|_| was.content_mask.bounds))
                }
                _ => (false, None),
            };
            last.crossed = crossed;
            last.drawn_in = last.drawn_in.or(ahead);
        }
        let round = |mask: &mut Option<(Bounds<Pixels>, Corners<Pixels>)>| {
            if *mask != outer
                && let Some((bounds, _)) = mask
            {
                *bounds = *bounds + by;
            }
        };
        let moves = |place: &mut Place| {
            place.bounds = place.bounds + by;
            place.offset += offset;
            place.content_mask.bounds = place.content_mask.bounds + by;
            place.cut = place.cut.map(|_| travel.cut);
            if let Some((was, now)) = travel.starts {
                place.cut = Some(travel.cut);
                if place.content_mask.bounds == was.bounds + by {
                    place.content_mask = now;
                }
            }
            round(&mut place.rounded_mask);
        };
        let painted = by * place.paint_scale.scale;
        let mut inside = SmallVec::<[RecordId; 8]>::new();
        self.each_within(facts, &mut |part| {
            inside.push(part.record);
            let mut last = part.last.borrow_mut();
            last.crossed |= travel.starts.is_some();
            if let Some(place) = &mut last.place {
                moves(place);
            }
            last.painted.content_mask.bounds = last.painted.content_mask.bounds + painted;
            round(&mut last.painted.rounded_mask);
        });
        // Those in it drawn anew are drawn where it comes to be, in what is copied around them.
        for alone in &mut self.keeping.alone {
            if inside.contains(&alone.part.record) {
                moves(&mut alone.place);
            }
        }
        let around = self.keeping.travel.replace(travel);
        self.prepaint_from_record(facts, cx);
        self.keeping.travel = around;
        let mut last = facts.last.borrow_mut();
        last.drawn_in = last.drawn_in.map(|bounds| bounds + by);
        last.place = Some(place);
        last.travelled = Some(travel);
        drop(last);
    }

    /// Whether something went where it wasn't drawn as a wheel was turned a moment ago, and hasn't come to rest there. What
    /// goes as something grows, a thread as it is written, may never rest.
    pub(crate) fn slides_by_hand(&self, cx: &App) -> bool {
        let now = cx.background_executor().clock_now();
        let just =
            |at: Option<Instant>| at.is_some_and(|at| now.saturating_duration_since(at) < RESTS);
        !self.keeping.adrift.is_empty()
            && just(self.keeping.travelled_at)
            && just(self.keeping.wheeled_at)
    }

    /// What a wheel takes by fast isn't under the pointer: nothing in it is lit, nor drawn for that.
    pub(crate) fn passes_what_goes_fast(&mut self) {
        if !self.keeping.goes_fast || self.mouse_hit_test.ids.is_empty() {
            return;
        }
        let mut passes = FxHashSet::default();
        for part in self.keeping.adrift.iter().filter_map(Weak::upgrade) {
            if let Some(record) = self.next_frame.records.get(part.record) {
                let (start, end) = (&record.prepaint.start, &record.prepaint.end);
                let held = &self.next_frame.hitboxes[start.hitboxes_index..end.hitboxes_index];
                passes.extend(held.iter().map(|hitbox| hitbox.id));
            }
        }
        let hit = &mut self.mouse_hit_test;
        let lit = hit.ids.iter().take(hit.hover_hitbox_count);
        hit.hover_hitbox_count = lit.filter(|id| !passes.contains(id)).count();
        hit.ids.retain(|id| !passes.contains(id));
    }

    /// Something that travels has: it is drawn where it is once it rests.
    fn has_moved(&mut self, by: Point<Pixels>, cx: &mut App) {
        let now = cx.background_executor().clock_now();
        let was = self.keeping.travelled_at.replace(now);
        if mem::replace(&mut self.keeping.travelled_in, self.keeping.frame) != self.keeping.frame {
            let since = was.map(|was| now.saturating_duration_since(was));
            let limit = if self.keeping.goes_fast { SLOW } else { FAST };
            let far = by.x.0.abs().max(by.y.0.abs());
            self.keeping.goes_fast = self.slides_by_hand(cx)
                && since.is_some_and(|since| since < RESTS && far > limit * since.as_secs_f32());
        }
        if self.keeping.resting.is_some() {
            return;
        }
        let window = self.handle;
        self.keeping.resting = Some(cx.spawn(async move |cx| {
            let mut waits = RESTS;
            loop {
                cx.background_executor().timer(waits).await;
                let rested = window.update(cx, |_, window, cx| {
                    let now = cx.background_executor().clock_now();
                    let since = (window.keeping.travelled_at)
                        .map_or(RESTS, |at| now.saturating_duration_since(at));
                    if since < RESTS {
                        return Some(RESTS);
                    }
                    // What hears that has it all drawn first.
                    window.hears_held_move(cx);
                    if window.lands(LANDS) {
                        window.draw_what_changed();
                    }
                    if !window.keeping.adrift.is_empty() {
                        return Some(LANDED);
                    }
                    window.keeping.resting = None;
                    None
                });
                match rested {
                    Ok(Some(again)) => waits = again,
                    _ => return,
                }
            }
        }));
    }

    /// Has what was put where it wasn't drawn drawn there in the next frame, `most` of them: whether there is any.
    fn lands(&mut self, most: usize) -> bool {
        self.keeping.goes_fast = false;
        let mut landed: Vec<RecordId> = Vec::new();
        self.keeping.adrift.retain(|part| {
            let Some(part) = part.upgrade() else {
                return false;
            };
            // It is there once for each frame it went in.
            if landed.contains(&part.record) {
                return false;
            }
            if landed.len() == most {
                return true;
            }
            part.spoil();
            landed.push(part.record);
            false
        });
        self.keeping.landing |= !landed.is_empty();
        !landed.is_empty()
    }

    /// Draws what was put where it wasn't drawn ([`Kept::travels`]) there now, for what reads where things are. The window
    /// does before anything but the wheel is heard.
    pub fn settle(&mut self, cx: &mut App) {
        let caught_up = self.catches_up_hidden();
        if self.lands(usize::MAX) || caught_up {
            self.draw_what_changed();
            self.keeping.catches_all = true;
            self.draw(cx).clear(cx);
            self.keeping.catches_all = false;
            self.needs_present.set(true);
        }
    }

    /// [`Self::settle`], but for what is out of sight: for a move of the pointer, which only what shows is under.
    pub(crate) fn settle_in_sight(&mut self, cx: &mut App) {
        if self.lands(usize::MAX) {
            self.draw_what_changed();
            self.draw(cx).clear(cx);
            self.needs_present.set(true);
        }
    }

    /// What a part is painted by now.
    fn painted_by(&self) -> Painted {
        Painted {
            opacity: self.opacities(),
            rotation: self.rotation(),
            shifts: {
                // What is left of a sum of floats is no other shift.
                let (shift, on_pixel) = self.paint_shifts();
                let near = |by: Pixels| px((by.0 * 1024.).round() / 1024.);
                (shift.map(|shift| shift.map(near)), on_pixel)
            },
            content_mask: self.content_mask(),
            rounded_mask: self.rounded_mask,
            text_style: self.text_style(),
            through: self.next_frame.scene.paints_through(),
        }
    }

    /// Where the layout nodes of a part, and those the parts in it begin with, are laid out.
    fn shape_of(&self, facts: &Facts) -> Rc<[[f32; 4]]> {
        let last = facts.last.borrow();
        let inside = (last.inside[..last.with].iter()).filter_map(|part| part.last.borrow().layout);
        let nodes = last.nodes.iter().map(|(_, id)| *id).chain(inside);
        match &self.layout_engine {
            Some(engine) => nodes.map(|id| engine.shape_of(id)).collect(),
            None => Rc::from([]),
        }
    }

    /// Whether what of the part `facts` is copied is laid out as it was, around the parts in it drawn anew.
    fn shape_stands(&self, facts: &Rc<Facts>) -> bool {
        let last = facts.last.borrow();
        let holds = |part: &Rc<Facts>| {
            (self.keeping.alone.iter()).any(|alone| part.holds(alone.part.record))
        };
        if !(last.inside.iter()).any(holds) {
            return true;
        }
        last.shape == self.shape_of(facts)
            && (last.inside.iter())
                .all(|part| self.keeping.is_alone(part.record) || self.shape_stands(part))
    }

    /// Draws `part`, in a part copied around it, and asks for its layout where it was: false where it is laid out `apart`,
    /// and what is laid out there with it doesn't stand as it did.
    fn draw_alone(&mut self, part: &Rc<Facts>, apart: bool, cx: &mut App) -> bool {
        if part.of_a_box.borrow().is_some() {
            // Laid out with what it is in, which stands.
            let place = part.last.borrow().place.clone().expect("it was placed");
            cx.entities.extend_accessed([part.view]);
            self.keeping.alone.push(Alone {
                part: part.clone(),
                place,
                element: None,
                bars: None,
                prepainted: false,
                moved: false,
            });
            return true;
        }
        let (was, place) = {
            let last = part.last.borrow();
            let was = last.layout.expect("it was laid out");
            (was, last.place.clone().expect("it was placed"))
        };
        let engine = self.layout_engine.as_ref().expect("it is not laid out now");
        let row = apart.then(|| {
            let top = engine.top_of(was);
            (
                top,
                engine.laid_out_with(top),
                engine.shapes_around(top, was),
            )
        });
        let stood = engine.stood(was);
        let id = part.last.borrow().id.clone();
        if let Some(id) = id {
            self.says_why(&id, |window| window.why_changed(part));
        }
        let (element, layout) =
            self.in_place_of(part, None, cx, |window, cx| window.lay_out_part(part, cx));
        // Notified, it is heard only if the frame read it: no element of what is around it says so.
        cx.entities.extend_accessed([part.view]);
        self.keeping.alone.push(Alone {
            part: part.clone(),
            place,
            element: Some(element),
            bars: None,
            prepainted: false,
            moved: was != layout,
        });
        if was != layout
            && let Some(engine) = &mut self.layout_engine
        {
            engine.put_in_place(stood, layout);
        }
        let Some((top, input, shapes)) = row else {
            return true;
        };
        let top = if top == was { layout } else { top };
        let takes = self.lay_out_in_place(top, top, None, input, cx);
        // Nothing around the top says what room it takes, as a list's row, so it is asked itself: no more than a layout
        // unit off, it takes what it did.
        let [.., width, height] = shapes[0];
        let as_much = takes
            .is_none_or(|[w, h]| (w - width).abs() < 1. / 32. && (h - height).abs() < 1. / 32.);
        as_much
            && (self.layout_engine.as_ref())
                .is_some_and(|engine| engine.shapes_around(top, layout) == shapes)
    }

    /// The part `facts`, where it was drawn alone and what it is in is drawn anew after all.
    fn take_drawn(&mut self, facts: &Rc<Facts>) -> Option<(AnyElement, LayoutId)> {
        let alone = &mut self.keeping.alone;
        let at = alone
            .iter()
            .position(|alone| alone.part.record == facts.record)?;
        let alone = alone.swap_remove(at);
        let layout = facts.last.borrow().layout?;
        (!alone.prepainted).then_some((alone.element?, layout))
    }

    /// Runs `draw` with all set around it that was around `part` as it was last drawn: at `place`, once it is laid out.
    fn in_place_of<R>(
        &mut self,
        part: &Rc<Facts>,
        place: Option<&Place>,
        cx: &mut App,
        draw: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        let (id, text_styles, rem_size) = {
            let last = part.last.borrow();
            let id = last.id.clone().expect("it was drawn");
            (id, last.text_styles.clone(), last.rem_size)
        };
        let path = crate::window::ElementIdStack::at(&id);
        let path = mem::replace(&mut self.element_id_stack, path);
        let styles = mem::replace(&mut self.text_style_stack, text_styles);
        let open = mem::take(self.keeping.open.get_mut());
        let cut = mem::replace(&mut self.keeping.cut, true);
        let at = place.map(|place| self.set_place(place));
        let result = self.with_rem_size(Some(rem_size), |window| draw(window, cx));
        if let Some(at) = at {
            self.put_back(at);
        }
        *self.keeping.open.get_mut() = open;
        self.keeping.cut = cut;
        self.text_style_stack = styles;
        self.element_id_stack = path;
        result
    }

    /// Puts what is drawn now at `place`; what was set before.
    fn set_place(&mut self, place: &Place) -> PlaceBefore {
        let shows = place.cut.filter(|_| self.invalidator.is_painting());
        let shows = shows.map(|cut| self.shows_in(cut));
        PlaceBefore {
            cut: (
                mem::replace(&mut self.cut, place.cut),
                mem::replace(&mut self.next_frame.scene.cut, shows),
            ),
            offsets: mem::replace(&mut self.element_offset_stack, vec![place.offset]),
            masks: mem::replace(&mut self.content_mask_stack, vec![place.content_mask]),
            rounded: mem::replace(&mut self.rounded_mask, place.rounded_mask),
            scale: mem::replace(&mut self.paint_scale, place.paint_scale),
            from: mem::replace(
                &mut self.paint_from,
                place.from.map(|from| from + place.bounds.origin),
            ),
            carried: mem::replace(&mut self.carried, place.carried.clone()),
            opacity: self.set_opacities(place.opacity),
            pointer_events: mem::replace(&mut self.pointer_events, place.pointer_events),
        }
    }

    fn put_back(&mut self, before: PlaceBefore) {
        self.element_offset_stack = before.offsets;
        self.content_mask_stack = before.masks;
        (self.cut, self.next_frame.scene.cut) = before.cut;
        self.rounded_mask = before.rounded;
        self.paint_scale = before.scale;
        self.paint_from = before.from;
        self.carried = before.carried;
        self.set_opacities(before.opacity);
        self.pointer_events = before.pointer_events;
    }

    /// The parts in the stretch `range` of the last frame's records drawn anew in this one, in order, each with its record.
    fn alone_in(&self, range: Range<usize>) -> Vec<Record> {
        let mut alone = Vec::new();
        if self.keeping.alone.is_empty() {
            return alone;
        }
        let all = &self.rendered_frame.records.all;
        let mut at = range.start;
        while at < range.end {
            let record = &all[at];
            if self.keeping.is_alone(record.id) {
                alone.push(record.clone());
                at = record.prepaint.end.records_index;
            } else {
                at += 1;
            }
        }
        alone
    }

    /// Prepaints the stretch `range` of the last frame as it was, around the parts in it drawn anew.
    pub(crate) fn reuse_prepaint(&mut self, range: Range<PrepaintStateIndex>, cx: &mut App) {
        let first = self.next_frame.records.len();
        let mut copying = Copying {
            under: self.next_frame.dispatch_tree.active_node_id(),
            within: self.hitbox_within,
            ..Copying::default()
        };
        let mut from = range.start.clone();
        for record in self.alone_in(range.start.records_index..range.end.records_index) {
            self.copy_piece(from..record.prepaint.start.clone(), &mut copying, cx);
            // It is in the node it was in, which is open yet; what the piece ends with, beside it, is over.
            (self.next_frame.dispatch_tree).close_reused(&mut copying.open, record.under);
            let within = mem::replace(&mut self.hitbox_within, copying.hitbox(record.within));
            self.prepaint_alone(&record, cx);
            self.hitbox_within = within;
            from = record.prepaint.end.clone();
        }
        self.copy_piece(from..range.end, &mut copying, cx);
        (self.next_frame.dispatch_tree).close_reused(&mut copying.open, None);
        if copying.broken {
            debug_assert!(false, "a frame's stretch was copied in part");
            // It isn't known where in it each part is.
            self.next_frame.records.lose(first);
        }
    }

    /// Prepaints `piece` of the last frame as it was, with the records of the parts in it.
    fn copy_piece(
        &mut self,
        piece: Range<PrepaintStateIndex>,
        copying: &mut Copying,
        cx: &mut App,
    ) {
        let (was, now) = (piece.start.clone(), self.prepaint_index());
        self.copy_prepaint(piece.clone(), copying);
        self.copy_notes(piece.start.notes_index..piece.end.notes_index, cx);
        let (from, records) = (&self.rendered_frame.records, &mut self.next_frame.records);
        for (at, end) in mem::take(&mut copying.ends) {
            match end.records_index <= piece.end.records_index {
                true => records.all[at].prepaint.end = end.moved(&was, &now),
                false => copying.ends.push((at, end)),
            }
        }
        for record in &from.all[piece.start.records_index..piece.end.records_index] {
            let start = record.prepaint.start.moved(&was, &now);
            let ends = record.prepaint.end.records_index <= piece.end.records_index;
            let end = match ends {
                true => record.prepaint.end.moved(&was, &now),
                false => start.clone(),
            };
            let at = records.add(Record {
                id: record.id,
                under: record.under.map(|under| copying.node(under)),
                within: copying.hitbox(record.within),
                prepaint: start..end,
                paint: None,
                was: record.paint.clone(),
            });
            if !ends {
                copying.ends.push((at, record.prepaint.end.clone()));
            }
        }
        copying.broken |= piece.end.moved(&was, &now) != self.prepaint_index();
    }

    /// Prepaints a part drawn anew where `record` of the last frame has it.
    fn prepaint_alone(&mut self, record: &Record, cx: &mut App) {
        let alone = |alone: &&mut Alone| alone.part.record == record.id;
        let Some(alone) = self.keeping.alone.iter_mut().find(alone) else {
            return;
        };
        let (part, place) = (alone.part.clone(), alone.place.clone());
        if part.of_a_box.borrow().is_some() {
            let opened = part.last.borrow().opened.0;
            let opened = mem::replace(&mut self.next_frame.stack_opened, opened);
            self.prepaint_of_a_box(&part, cx);
            self.next_frame.stack_opened = opened;
            return;
        }
        alone.prepainted = true;
        let Some(mut element) = alone.element.take() else {
            return;
        };
        let opened = mem::replace(
            &mut self.next_frame.stack_opened,
            part.last.borrow().opened.0,
        );
        let nodes = self.a11y.nodes.begin_alone();
        self.in_place_of(&part, Some(&place), cx, |window, cx| {
            window.prepaint_part(&part, &mut element, place.bounds, cx);
        });
        // What holds it in the accessibility tree, copied, says the nodes it had.
        let was = record.prepaint.start.a11y_index..record.prepaint.end.a11y_index;
        self.keeping.unsound |= !self.a11y.nodes.end_alone(nodes, was);
        self.next_frame.stack_opened = opened;
        self.put_alone(record.id, element);
    }

    fn put_alone(&mut self, record: RecordId, element: AnyElement) {
        let alone = |alone: &&mut Alone| alone.part.record == record;
        if let Some(alone) = self.keeping.alone.iter_mut().find(alone) {
            alone.element = Some(element);
        }
    }

    /// Paints again what the last frame painted in `range`, which holds the parts whose records are `records` of this
    /// one's, around those drawn anew.
    pub(crate) fn reuse_paint(
        &mut self,
        range: Range<PaintIndex>,
        records: Range<usize>,
        cx: &mut App,
    ) {
        let mut alone = Vec::new();
        let mut at = records.start;
        while !self.keeping.alone.is_empty() && at < records.end {
            let record = &self.next_frame.records.all[at];
            if self.keeping.is_alone(record.id) {
                alone.push((at, record.id));
                at = record.prepaint.end.records_index;
            } else {
                at += 1;
            }
        }
        // Where each piece copied began, and begins.
        let mut pieces: SmallVec<[(PaintIndex, PaintIndex); 4]> = SmallVec::new();
        let mut whole = true;
        let mut from = range.start.clone();
        for (_, id) in &alone {
            let painted = (self.rendered_frame.records.get(*id)).and_then(|it| it.paint.clone());
            let painted = painted.expect("what is drawn alone was painted");
            pieces.push((from.clone(), self.paint_index()));
            whole &= self.copy_paint(from..painted.start);
            self.paint_alone(*id, cx);
            from = painted.end;
        }
        pieces.push((from.clone(), self.paint_index()));
        whole &= self.copy_paint(from..range.end);
        debug_assert!(whole, "a frame's stretch was painted in part");
        for at in records {
            let record = &mut self.next_frame.records.all[at];
            let ends = record.prepaint.end.records_index;
            let Some(was) = record.was.take() else {
                continue;
            };
            if !whole {
                // Not the stretch it is a copy of: each part in it is drawn anew the next time.
                record.paint = None;
                continue;
            }
            let before = |place: usize| alone.iter().filter(|(at, _)| *at < place).count();
            let (first, last) = (&pieces[before(at)], &pieces[before(ends)]);
            record.paint =
                Some(was.start.moved(&first.0, &first.1)..was.end.moved(&last.0, &last.1));
        }
    }

    /// Paints a part drawn anew in a frame copied around it.
    fn paint_alone(&mut self, id: RecordId, cx: &mut App) {
        let alone = |alone: &&mut Alone| alone.part.record == id;
        let Some(alone) = self.keeping.alone.iter_mut().find(alone) else {
            return;
        };
        let part = alone.part.clone();
        let (mut element, bars) = (alone.element.take(), alone.bars.take());
        let of_a_box = part.of_a_box.borrow().is_some();
        if element.is_none() && !of_a_box {
            return;
        }
        let (painted, opened) = {
            let last = part.last.borrow();
            (last.painted.clone(), last.opened.1)
        };
        let place = Place {
            content_mask: painted.content_mask,
            rounded_mask: painted.rounded_mask,
            ..alone.place.clone()
        };
        let opened = mem::replace(&mut self.next_frame.stack_opened, opened);
        self.in_place_of(&part, Some(&place), cx, |window, cx| {
            let opacity = window.set_opacities(painted.opacity);
            let through = window.next_frame.scene.paint_through(painted.through);
            let rotation = window.set_rotation(painted.rotation);
            let shifts = window.set_paint_shifts(painted.shifts);
            match &mut element {
                Some(element) => window.paint_part(&part, element, cx),
                None => window.paint_of_a_box(&part, bars, cx),
            }
            window.set_paint_shifts(shifts);
            window.set_rotation(rotation);
            window.next_frame.scene.paint_through(through);
            window.set_opacities(opacity);
        });
        self.next_frame.stack_opened = opened;
        if let Some(element) = element {
            self.put_alone(id, element);
        }
    }

    /// Paints what of a box that scrolled `part` is, where the frame has it.
    fn paint_of_a_box(&mut self, part: &Rc<Facts>, bars: Option<DrawnScrollbars>, cx: &mut App) {
        let scrolls = match &*part.of_a_box.borrow() {
            Some(OfABox::Bars(bars)) => Some(bars.offset.clone()),
            _ => None,
        };
        if let Some(offset) = scrolls {
            return self.paint_in_a_box(part, cx, |window, cx| {
                if let Some(bars) = bars {
                    bars.paint_scrolling(offset, window, cx);
                }
            });
        }
        // It is copied itself, and not as one drawn alone in what is.
        let at = (self.keeping.alone.iter()).position(|alone| alone.part.record == part.record);
        let alone = at.map(|at| self.keeping.alone.swap_remove(at));
        self.paint_from_record(part, cx);
        self.keeping.alone.extend(alone);
    }

    /// Whether the pointer is over `hitbox` was asked, and answered.
    pub(crate) fn asked_hover(&self, hitbox: HitboxId, over: bool) {
        if self.invalidator.is_painting()
            && let Some(part) = self.keeping.open.borrow().last()
        {
            part.last.borrow_mut().reads.hovers.push((hitbox, over));
        }
    }

    /// Answers `asked`, for what is drawn by it to be drawn anew once the answer is another.
    pub(crate) fn asked_focus(&self, asked: Asked) -> bool {
        let answer = self.answer(asked);
        if !self.invalidator.not_drawing()
            && let Some(part) = self.keeping.open.borrow().last()
        {
            let reads = &mut part.last.borrow_mut().reads.asked;
            if !reads.contains(&(asked, answer)) {
                reads.push((asked, answer));
            }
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
            Asked::Visible => self.keyed_since_press,
            Asked::Has(id) => focus == id,
            Asked::Held(modifiers) => self.modifiers == modifiers,
            Asked::Pointer(at) => self.mouse_position == at,
            Asked::Viewport(size) => self.viewport_size == size,
            Asked::Stands(bounds) => self.platform_window.bounds() == bounds,
        }
    }

    /// Something is drawn by what `still` says is as it was: a kept part drawn from it is drawn anew once it isn't.
    pub(crate) fn drawn_by(&mut self, still: impl Fn() -> bool + 'static) {
        if let Some(part) = self.keeping.open.get_mut().last() {
            part.last.borrow_mut().reads.still.push(Rc::new(still));
        }
    }

    /// Has these parts drawn anew in a frame drawn at once in this one's place.
    pub(crate) fn draw_anew(&mut self, parts: Vec<EntityId>) {
        for part in parts {
            if !self.keeping.again.contains(&part) {
                self.keeping.again.push(part);
            }
        }
    }

    /// The parts that turned out to have to be drawn anew, as the frame was painted.
    pub(crate) fn take_drawn_again(&mut self) -> SmallVec<[EntityId; 2]> {
        mem::take(&mut self.keeping.again)
    }

    /// The parts that turned out to be pointed at, or not to be any more.
    pub(crate) fn take_lit(&mut self) -> SmallVec<[EntityId; 2]> {
        mem::take(&mut self.keeping.lit)
    }

    // What `Entity::cached` keeps its views by.

    /// Whether the view, in `bounds`, can be prepainted as the last frame has it: then it is.
    pub(crate) fn prepaint_cached(
        &mut self,
        facts: &Rc<Facts>,
        bounds: Bounds<Pixels>,
        cx: &mut App,
    ) -> bool {
        self.enter_part(facts);
        let place = Place::of(bounds, self);
        let stands = !self.draws_whole()
            && facts.last.borrow().place.as_ref() == Some(&place)
            && matches!(self.change_in(facts), Change::Inside(anew) if anew.is_empty())
            && self.keep_part(facts, &[], cx);
        if stands {
            self.prepaint_from_record(facts, cx);
        }
        stands
    }

    /// Prepaints the view anew by `prepaint`.
    pub(crate) fn prepaint_cached_anew<R>(
        &mut self,
        facts: &Rc<Facts>,
        bounds: Bounds<Pixels>,
        cx: &mut App,
        prepaint: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        self.keeping.counts.0 += 1;
        facts.begin(self);
        let place = Place::of(bounds, self);
        let result = self.prepaint_recorded(facts, cx, prepaint);
        facts.last.borrow_mut().place = Some(place);
        result
    }

    /// Prepaints a part as the last frame has it, but for those in it drawn anew.
    fn prepaint_from_record(&mut self, facts: &Rc<Facts>, cx: &mut App) {
        self.keeping.counts.1 += 1;
        let Some(record) = self.rendered_frame.records.get(facts.record) else {
            debug_assert!(false, "a part with no record is drawn anew");
            return;
        };
        let range = record.prepaint.clone();
        // What moved it has come to rest, and moves no hitbox of it either.
        let was = (facts.last.borrow().place.as_ref()).and_then(|place| place.carried.clone());
        let ended = was.filter(|_| self.carried.is_none());
        let around = self.keeping.ended.take();
        if let Some(ended) = &ended {
            let rests = |part: &Rc<Facts>| {
                if let Some(place) = &mut part.last.borrow_mut().place {
                    place.carried = Carried::without(place.carried.as_ref(), ended);
                }
            };
            rests(facts);
            self.each_within(facts, &mut |part| rests(part));
        }
        self.keeping.ended = ended.or(around.clone());
        self.reuse_prepaint(range, cx);
        self.keeping.ended = around;
        // A list's rows, where they are all there still: gone, they are laid out again when it is drawn.
        let alone: Vec<RecordId> = self
            .keeping
            .alone
            .iter()
            .map(|alone| alone.part.record)
            .collect();
        let mut later = Vec::new();
        facts.each(&|part| alone.contains(&part.record), &mut |part| {
            later.push(part.last.borrow().later.clone());
        });
        if let Some(engine) = &mut self.layout_engine {
            for nodes in later {
                engine.keep(&nodes);
            }
        }
    }

    /// Paints a part as the last frame has it, but for those in it drawn anew; or has it, or one in it, drawn anew before
    /// the frame shows, where what it is painted by is something else, as is known only now.
    pub(crate) fn paint_from_record(&mut self, facts: &Rc<Facts>, cx: &mut App) {
        let Some(record) = self.next_frame.records.get(facts.record) else {
            debug_assert!(false, "a part prepainted has its record");
            return;
        };
        let records = record.prepaint.start.records_index..record.prepaint.end.records_index;
        let Some(was) = record.was.clone() else {
            return;
        };
        let travelled = facts.last.borrow_mut().travelled.take();
        let travel = travelled.map(|travel| Travel {
            // One in what is drawn past what shows of it is cut as that is.
            shows: self.shows_in(self.cut.unwrap_or(self.content_mask())),
            ..travel
        });
        let around = self.keeping.travel;
        self.keeping.travel = travel.or(around);
        let starts = (travel.or(around)).is_some_and(|travel| travel.starts.is_some());
        self.reuse_paint(was, records, cx);
        self.keeping.travel = around;
        let painted = self.painted_by();
        {
            let mut last = facts.last.borrow_mut();
            let scale = self.scale_factor();
            if let Some(place) = last.place.as_ref().filter(|_| travelled.is_some()) {
                let around = place.bounds.dilate(SHADOW).scale(scale);
                last.painted.through.goes_along(&painted.through, around);
            }
            let ahead = last.place.as_ref().is_some_and(|place| place.cut.is_some());
            if mem::take(&mut last.crossed) || (travelled.is_some() && ahead) {
                // It was painted past what cuts it, and is cut as it is put there.
                last.painted.content_mask = painted.content_mask;
            }
            if starts {
                last.painted.through.starts_in(&painted.through);
            }
            if facts.hidden.get() {
                // Out of sight, it is painted by nothing.
                last.painted = painted;
            } else if !(last.painted).stands_by(
                &painted,
                last.place.as_ref(),
                self.viewport_size,
                scale,
            ) {
                last.restless = 2;
                last.painted = painted;
                self.keeping.again.push(facts.view);
            }
        }
        let mut lit: SmallVec<[EntityId; 2]> = SmallVec::new();
        let alone: Vec<RecordId> = self
            .keeping
            .alone
            .iter()
            .map(|alone| alone.part.record)
            .collect();
        facts.each(&|part| alone.contains(&part.record), &mut |part| {
            let hovers = &part.last.borrow().reads.hovers;
            if !(hovers.iter()).all(|(hitbox, over)| hitbox.is_hovered_now(self) == *over) {
                lit.push(part.view);
            }
        });
        self.keeping.lit.extend(lit);
    }
}

/// What was set of where things are drawn, before a part was drawn in its own place.
struct PlaceBefore {
    offsets: Vec<Point<Pixels>>,
    masks: Vec<ContentMask<Pixels>>,
    cut: (Option<ContentMask<Pixels>>, Option<Bounds<ScaledPixels>>),
    rounded: Option<(Bounds<Pixels>, Corners<Pixels>)>,
    scale: PaintScale,
    from: Option<Point<Pixels>>,
    carried: Option<Rc<Carried>>,
    opacity: (f32, f32),
    pointer_events: bool,
}

/// A kept part between its layout and its prepaint.
#[doc(hidden)]
pub struct Laid {
    layout: LayoutId,
    /// Drawn anew; none where it stands as it was, but for parts in it.
    element: Option<AnyElement>,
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
        if let (Some(view), Some(states)) = (self.view, &self.held) {
            window.held.hold(view, states);
        }
        // What it was last drawn from is of no use once it isn't in the last frame.
        let laid = window.with_passing_state(id, |held: Option<Held<K>>, window| {
            let key = self.key.take().expect("a part is laid out once a frame");
            let was_held = held.is_some();
            let (facts, same, key) = match held {
                // It stays as another key had it, which it is drawn for once it is let go.
                Some(held) if self.stays && held.key != key && window.can_stay(&held.facts) => {
                    (held.facts, true, held.key)
                }
                Some(held) => (held.facts, held.key == key, key),
                None => (Facts::new(self.view, window, cx), false, key),
            };
            facts.stays.set(self.stays);
            facts.travels.set(self.travels);
            window.enter_part(&facts);
            *facts.draw.borrow_mut() = Some(self.draw.clone());
            // Notified, it is heard only if the frame read it.
            cx.entities.extend_accessed([facts.view]);
            let around = cx.surroundings.clone().map(|around| around.now(cx));
            let stands_around =
                same && !window.draws_whole() && !window.is_inspector_picking(cx) && {
                    let last = facts.last.borrow();
                    last.rem_size == window.rem_size()
                        && last.text_style == window.text_style()
                        && match (&cx.surroundings, &last.around, &around) {
                            (Some(kept), Some(was), Some(now)) => {
                                kept.same(&**was, &**now)
                                    && facts.same_inside(&**kept, &**was, &**now)
                            }
                            (_, was, now) => was.is_none() && now.is_none(),
                        }
                };
            let same_key = same;
            let same = same && stands_around;
            facts.last.borrow_mut().around = around;
            if same && let Some((element, layout)) = window.take_drawn(&facts) {
                let laid = Laid {
                    layout,
                    element: Some(element),
                };
                return (laid, Held { key, facts });
            }
            if same
                && let Change::Inside(anew) = window.change_in(&facts)
                && window.keep_part(&facts, &anew, cx)
            {
                if (anew.iter()).all(|(part, apart)| window.draw_alone(part, *apart, cx)) {
                    let laid = Laid {
                        layout: facts.last.borrow().layout.expect("it was laid out"),
                        element: None,
                    };
                    return (laid, Held { key, facts });
                }
                window.let_go_around(&facts);
            }
            window.says_why(id, |window| match (was_held, same_key, stands_around) {
                (false, ..) => "new",
                (_, false, _) => "its key",
                (_, _, false) => "what is around it",
                _ => window.why_changed(&facts),
            });
            let (element, layout) = window.lay_out_part(&facts, cx);
            let laid = Laid {
                layout,
                element: Some(element),
            };
            (laid, Held { key, facts })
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
            let held = held.expect("it was laid out");
            let facts = held.facts.clone();
            window.set_view_id(facts.view);
            let mut element = (laid.element.take()).or_else(|| {
                // Drawn alone, and what it is in drawn again around it of what it was built of.
                window.take_drawn(&facts).map(|(element, _)| element)
            });
            if element.is_none() {
                let place = Place::of(bounds, window);
                // One in it drawn anew can move what is around it yet.
                let stands =
                    (facts.last.borrow().place.as_ref()).is_some_and(|was| was.stands_at(&place));
                if stands && window.shape_stands(&facts) {
                    window.prepaint_from_record(&facts, cx);
                    return (None, held);
                }
                if window.shape_stands(&facts)
                    && let Some(travel) = window.travel_to(&facts, &place)
                {
                    window.prepaint_moved(&facts, place, travel, cx);
                    // One that only starts to be drawn past what shows is at rest where it is.
                    if travel.starts.is_none() || travel.by != Point::default() {
                        window.keeping.adrift.push(Rc::downgrade(&facts));
                        window.has_moved(travel.by, cx);
                    }
                    return (None, held);
                }
                if window.shape_stands(&facts)
                    && let Some(travel) = window.hides_at(&facts, &place, cx)
                {
                    let was = facts
                        .last
                        .borrow()
                        .place
                        .as_ref()
                        .map(|was| was.bounds.size);
                    if was != Some(place.bounds.size) {
                        window.keeping.sized_at = Some(cx.background_executor().clock_now());
                    }
                    window.prepaint_moved(&facts, place, travel, cx);
                    window.hides(&facts, cx);
                    return (None, held);
                }
                // Moved, or cut otherwise: drawn anew, on the layout it has.
                facts.moved_from.set(true);
                let sizes = window.is_sizing(&facts, bounds.size, cx);
                element = window.take_built(&facts, laid.layout, cx);
                let again = element.is_some();
                window.says_why(id, |_| if again { "again" } else { "it moved" });
                if !again {
                    element = Some(window.build_in_place(&facts, laid.layout, sizes, cx));
                }
            }
            let mut element = element.expect("it is drawn anew");
            window.prepaint_part(&facts, &mut element, bounds, cx);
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
            let held = held.expect("it was prepainted");
            match element {
                Some(drawn) => {
                    window.paint_part(&held.facts, drawn, cx);
                    if let Some(built) = held.facts.built.borrow_mut().as_mut() {
                        built.element = element.take();
                    }
                }
                None => window.paint_from_record(&held.facts, cx),
            }
            ((), held)
        })
    }

    fn again(&mut self, laid: &mut Laid, _: Option<AnyElement>) -> bool {
        // Where it is then, it is drawn as the last frame has it, or as it can be, whoever draws it ([`Self::prepaint`]).
        laid.element = None;
        true
    }
}

/// Runs `build`, with the elements it makes in `arena`, where there is one.
fn within_arena<R>(arena: Option<&Rc<RefCell<Arena>>>, build: impl FnOnce() -> R) -> R {
    let Some(arena) = arena else {
        return build();
    };
    let scope = ElementArenaScope::enter(arena);
    let built = build();
    scope.leave();
    built
}

thread_local! {
    /// Whether the element a part is built anew for was said: each around it is asked too.
    static SAID: Cell<bool> = const { Cell::new(false) };
}

/// Says which element had a part built anew that could have been drawn again, where a frame's phases are said.
pub(crate) fn cant_go_again(element: &'static str) {
    if Phases::said() && !SAID.replace(true) {
        eprintln!("built anew for {element}");
    }
}

/// How long each phase of a frame took, and how much of it was drawn anew: said as `GPUI_MEASUREMENTS` asks for how long
/// a frame took.
pub(crate) struct Phases(Option<([Instant; 4], usize, (usize, usize))>);

impl Phases {
    /// Whether they are asked for.
    pub(crate) fn said() -> bool {
        static SAID: OnceLock<bool> = OnceLock::new();
        *SAID.get_or_init(|| {
            std::env::var("GPUI_MEASUREMENTS").is_ok_and(|said| said == "1" || said == "true")
        })
    }

    pub(crate) fn begin(window: &mut Window) -> Phases {
        window.keeping.why.clear();
        Phases(Self::said().then(|| ([Instant::now(); 4], 0, window.keeping.counts)))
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
            "frame phases: asked {:?}, laid out {:?}, painted {:?}; {} parts anew, {} kept{}: {}",
            at[1] - at[0],
            at[2] - at[1],
            at[3] - at[2],
            now.0 - anew,
            now.1 - kept,
            if whole { ", whole" } else { "" },
            window.keeping.why.join(", "),
        );
    }
}

/// How long each step of a frame took that isn't its elements', said beside its phases ([`Phases`]): the scene put in its
/// drawing order, what the elements keep carried over, and all that is let go of or told once it is drawn.
pub(crate) struct Steps(Option<(Instant, Vec<(&'static str, std::time::Duration)>)>);

impl Steps {
    pub(crate) fn begin() -> Steps {
        Steps(Phases::said().then(|| (Instant::now(), Vec::new())))
    }

    /// What was done since the last step was `what`.
    pub(crate) fn did(&mut self, what: &'static str) {
        if let Some((since, steps)) = &mut self.0 {
            let now = Instant::now();
            steps.push((what, now - *since));
            *since = now;
        }
    }

    pub(crate) fn say(self, of: &str) {
        if let Some((_, steps)) = self.0 {
            let steps: Vec<_> = steps
                .iter()
                .map(|(what, took)| format!("{what} {took:?}"))
                .collect();
            eprintln!("frame steps, {of}: {}", steps.join(", "));
        }
    }
}

/// What a frame shows and hears, as far as a test can compare it with another's.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, PartialEq)]
struct Seen {
    /// What it draws, by its kind, each with where it shows and its place in the order.
    drawn: Vec<(&'static str, Vec<Shown>)>,
    hears: Vec<(&'static str, Vec<String>)>,
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, PartialEq)]
struct Shown {
    said: String,
    at: Bounds<ScaledPixels>,
    order: u32,
}

#[cfg(any(test, feature = "test-support"))]
impl Seen {
    /// The first thing that isn't the same in `whole`, what it is there, and whether `again` has it so too. What is drawn is
    /// told by where and how it is, and what is over what: of two that don't touch, neither is, whatever their places in the order.
    fn differs(&self, whole: &Seen, again: impl FnOnce() -> Seen) -> Option<String> {
        let says = |what: &str,
                    at: usize,
                    kept: (usize, Option<&String>),
                    whole: (usize, Option<&String>)| {
            format!(
                "{what} {at} of {} is {:?}, and drawn whole, of {}, {:?}",
                kept.0, kept.1, whole.0, whole.1
            )
        };
        // Each by its place in the order, by its kind at one place in it, and of one kind by when it was painted.
        type Place = (u32, usize, usize);
        let mut pairs: Vec<(&Shown, Place, Place)> = Vec::new();
        for (kind, ((what, kept), (_, drawn))) in self.drawn.iter().zip(&whole.drawn).enumerate() {
            match paired(kept, drawn) {
                Ok(all) => pairs.extend(all.into_iter().map(|(one, other)| {
                    let place = |all: &[Shown], at: usize| (all[at].order, kind, at);
                    (&kept[one], place(kept, one), place(drawn, other))
                })),
                Err((one, other)) => {
                    let (one, other) = (
                        one.map(|at| (at, &kept[at].said)),
                        other.map(|at| (at, &drawn[at].said)),
                    );
                    let again = again();
                    let all = &again.drawn[kind].1;
                    let there =
                        |said: &String| all.iter().any(|one| alike(Some(&one.said), Some(said)));
                    let so = all.len() == drawn.len()
                        && other.is_none_or(|(_, said)| there(said))
                        && (other.is_some() || one.is_none_or(|(_, said)| !there(said)));
                    let at = one.or(other).map_or(0, |(at, _)| at);
                    return so.then(|| {
                        says(
                            what,
                            at,
                            (kept.len(), one.map(|(_, said)| said)),
                            (drawn.len(), other.map(|(_, said)| said)),
                        )
                    });
                }
            }
        }
        for (at, (one, kept, drawn)) in pairs.iter().enumerate() {
            for (below, kept_below, drawn_below) in &pairs[..at] {
                if !one.at.intersect(&below.at).is_empty()
                    && (kept > kept_below) != (drawn > drawn_below)
                {
                    let said = [&one.said, &below.said].map(Some);
                    return Some(says(
                        "stacking",
                        at,
                        (pairs.len(), said[0]),
                        (pairs.len(), said[1]),
                    ));
                }
            }
        }
        for (kind, ((what, kept), (_, hears))) in self.hears.iter().zip(&whole.hears).enumerate() {
            let most = kept.len().max(hears.len());
            let Some(at) = (0..most).find(|at| !alike(kept.get(*at), hears.get(*at))) else {
                continue;
            };
            let again = again();
            let all = &again.hears[kind].1;
            let so = alike(all.get(at), hears.get(at)) && all.len() == hears.len();
            return so.then(|| {
                says(
                    what,
                    at,
                    (kept.len(), kept.get(at)),
                    (hears.len(), hears.get(at)),
                )
            });
        }
        None
    }
}

/// Each of `kept` with the one of `whole` that is the same, or the first of either that has none.
#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::type_complexity)]
fn paired(
    kept: &[Shown],
    whole: &[Shown],
) -> Result<Vec<(usize, usize)>, (Option<usize>, Option<usize>)> {
    let near = |one: &Shown, other: &Shown| {
        let edge = |one: ScaledPixels, other: ScaledPixels| (one.0 - other.0).abs() < 0.1;
        (edge(one.at.origin.x, other.at.origin.x) && edge(one.at.origin.y, other.at.origin.y))
            || (one.at.is_empty() && other.at.is_empty())
    };
    let same =
        |one: &Shown, other: &Shown| near(one, other) && alike(Some(&one.said), Some(&other.said));
    let mut left: Vec<Option<usize>> = (0..whole.len()).map(Some).collect();
    let mut pairs = Vec::new();
    let mut none = None;
    for (at, one) in kept.iter().enumerate() {
        // In its place nearly always, and else wherever it is in the order.
        let found = whole
            .get(at)
            .filter(|other| left[at].is_some() && same(one, other));
        let found = match found {
            Some(_) => Some(at),
            None => (left.iter().flatten().copied()).find(|other| same(one, &whole[*other])),
        };
        match found {
            Some(other) => {
                left[other] = None;
                pairs.push((at, other));
            }
            None => none = none.or(Some(at)),
        }
    }
    let other = left.into_iter().flatten().next();
    match (none, other) {
        (None, None) => Ok(pairs),
        which => Err(which),
    }
}

/// Whether two frames say the same of a thing, but for the last bits of where it is: what was put where it comes to be is a
/// sum of floats away from what was drawn there, by less than a hundredth of a pixel.
#[cfg(any(test, feature = "test-support"))]
fn alike(one: Option<&String>, other: Option<&String>) -> bool {
    let (Some(one), Some(other)) = (one, other) else {
        return one == other;
    };
    if one == other {
        return true;
    }
    let is_number = |c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | 'e');
    let parts = |said: &str| -> Vec<String> {
        let mut parts: Vec<(bool, String)> = Vec::new();
        for c in said.chars() {
            match parts.last_mut() {
                Some((number, part)) if *number == is_number(c) => part.push(c),
                _ => parts.push((is_number(c), c.to_string())),
            }
        }
        parts.into_iter().map(|(_, part)| part).collect()
    };
    let (one, other) = (parts(one), parts(other));
    let near = |(one, other): (&String, &String)| {
        one == other
            || matches!(
                (one.parse::<f64>(), other.parse::<f64>()),
                (Ok(one), Ok(other)) if (one - other).abs() < 0.01
                    && (one.fract() != 0. || other.fract() != 0.)
            )
    };
    one.len() == other.len() && one.iter().zip(&other).all(near)
}

#[cfg(any(test, feature = "test-support"))]
impl Window {
    fn seen(&self) -> Seen {
        fn said<T: std::fmt::Debug>(all: &[T]) -> Vec<String> {
            all.iter().map(|one| format!("{one:?}")).collect()
        }
        // Each with its cut, square and round, as far as it comes to it: one that ends elsewhere, away from it, hides and
        // shows the same.
        fn cut<T: Clone + std::fmt::Debug + Into<crate::Primitive>>(
            all: &[T],
            parts: fn(&mut T) -> (&mut ContentMask<ScaledPixels>, &mut Rounding, &mut u32),
        ) -> Vec<Shown> {
            let shown = all.iter().map(|one| {
                let mut one = one.clone();
                let shown = one.clone().into().clipped_bounds();
                let (mask, rounding, order) = parts(&mut one);
                mask.bounds = shown;
                // Round corners that come near it and cut nothing of it are none to it.
                let rounding = mem::take(rounding);
                let corners = (rounding.cuts(shown)).then(|| rounding.corners_in(shown));
                let order = mem::take(order);
                Shown {
                    said: format!("{:?}", (one, corners)),
                    at: shown,
                    order,
                }
            });
            shown.collect()
        }
        let frame = &self.rendered_frame;
        let scene = &frame.scene;
        let mut hears = said(
            &(frame.hitboxes.iter().zip(&frame.hitbox_places))
                .map(|(hitbox, stands)| {
                    (
                        hitbox.bounds,
                        hitbox.content_mask.bounds.intersect(&hitbox.bounds),
                        hitbox.behavior,
                        stands.shown(),
                    )
                })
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
        Seen {
            // In the order those at one place in the order are drawn.
            drawn: vec![
                (
                    "shadow",
                    cut(&scene.shadows, |one| {
                        (&mut one.content_mask, &mut one.rounding, &mut one.order)
                    }),
                ),
                (
                    "quad",
                    cut(&scene.quads, |one| {
                        (&mut one.content_mask, &mut one.rounding, &mut one.order)
                    }),
                ),
                (
                    "underline",
                    cut(&scene.underlines, |one| {
                        (&mut one.content_mask, &mut one.rounding, &mut one.order)
                    }),
                ),
                (
                    "glyph",
                    cut(&scene.monochrome_sprites, |one| {
                        (&mut one.content_mask, &mut one.rounding, &mut one.order)
                    }),
                ),
                (
                    "glyph",
                    cut(&scene.subpixel_sprites, |one| {
                        (&mut one.content_mask, &mut one.rounding, &mut one.order)
                    }),
                ),
                (
                    "picture",
                    cut(&scene.polychrome_sprites, |one| {
                        (&mut one.content_mask, &mut one.rounding, &mut one.order)
                    }),
                ),
            ],
            hears: vec![
                ("hitbox", hears),
                ("key node", frame.dispatch_tree.said()),
                ("tab stop", said(&frame.tab_stops.insertion_history)),
                ("node", self.a11y.said()),
            ],
        }
    }

    /// Draws the frame twice: from the last one where it can be, and then whole, and says the first thing that isn't the
    /// same. None where nothing is stale, or what differs moves by the clock: it isn't in two whole frames in turn either.
    pub fn stale_in_frame(&mut self, cx: &mut App) -> Option<String> {
        self.draw(cx).clear(cx);
        // What a part learned as it was drawn, as that it has the focus now, is shown by the frame it asked for then.
        for _ in 0..4 {
            if !self.invalidator.is_dirty() {
                break;
            }
            self.draw(cx).clear(cx);
        }
        // Something in it moves: the next frame, asked for already, has it where it goes.
        let moves = self.invalidator.is_dirty() || !self.next_frame_callbacks.borrow().is_empty();
        // And so is what a motion that is over has to tell of, which it does in a frame shown after it.
        let now = cx.background_executor().clock_now();
        let over = (self.rendered_frame.scene.moving_once()).any(|motion| motion.is_over(now));
        let moves = moves || over;
        let kept = self.seen();
        self.refresh_whole();
        self.draw(cx).clear(cx);
        let whole = self.seen();
        let stale = kept.differs(&whole, || {
            self.refresh_whole();
            self.draw(cx).clear(cx);
            self.seen()
        });
        stale.filter(|_| !moves)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::FluentBuilder as _;
    use crate::{
        self as gpui, Context, FocusHandle, InteractiveElement, Modifiers, ParentElement, Role,
        SharedString, StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext,
        deferred, div, point, px, rgb, size,
    };
    use std::cell::Cell;

    /// Says each time what it is in is drawn, of what it was built of before or anew.
    fn says_drawn(says: impl Fn() + 'static) -> impl IntoElement {
        crate::canvas_again(move |_, _, _| says(), |_, (), _, _| {})
            .absolute()
            .size_0()
    }

    /// A screen whose parts count, each in a state of its element's.
    struct Counts {
        /// Those it has.
        parts: Vec<&'static str>,
        seen: Rc<RefCell<Vec<(&'static str, Entity<usize>)>>>,
    }

    impl Render for Counts {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let passing = window.use_passing_state("passing", cx, |_, _| 0);
            *self.seen.borrow_mut() = vec![("passing", passing)];
            div().children(self.parts.iter().map(|name| {
                let (name, seen) = (*name, self.seen.clone());
                kept(name, (), move |window, cx: &mut App| {
                    let count = window.use_keyed_state(name, cx, |_, _| 0);
                    let words = format!("{}", count.read(cx));
                    seen.borrow_mut().push((name, count));
                    div().child(words)
                })
            }))
        }
    }

    struct Tabs {
        screens: Vec<(Entity<Counts>, Option<HeldStates>)>,
        shown: usize,
    }

    impl Render for Tabs {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let screen = self.screens.get(self.shown).map(|(screen, held)| {
                let screen = screen.clone().kept();
                match held {
                    Some(held) => screen.holding(held),
                    None => screen,
                }
            });
            div().size_full().children(screen)
        }
    }

    type Seen = Rc<RefCell<Vec<(&'static str, Entity<usize>)>>>;

    fn count(seen: &Seen, name: &str, cx: &mut VisualTestContext) -> usize {
        let count = (seen.borrow().iter().rev())
            .find(|(at, _)| *at == name)
            .map(|(_, count)| count.clone())
            .expect("it was drawn");
        cx.read(|cx| *count.read(cx))
    }

    fn set_all(seen: &Seen, to: usize, cx: &mut VisualTestContext) {
        let counts = mem::take(&mut *seen.borrow_mut());
        for (_, count) in counts {
            cx.update(|_, cx| {
                count.update(cx, |count, cx| {
                    *count = to;
                    cx.notify();
                })
            });
        }
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_hidden_view_s_states_are_held(cx: &mut TestAppContext) {
        let seen: [Seen; 2] = Default::default();
        let held = HeldStates::default();
        let (tabs, cx) = cx.add_window_view(|_, cx| Tabs {
            screens: vec![
                (
                    cx.new(|_| Counts {
                        parts: vec!["a", "b"],
                        seen: seen[0].clone(),
                    }),
                    Some(held.clone()),
                ),
                (
                    cx.new(|_| Counts {
                        parts: vec!["a"],
                        seen: seen[1].clone(),
                    }),
                    None,
                ),
            ],
            shown: 0,
        });
        let show = |at: usize, cx: &mut VisualTestContext| {
            tabs.update(cx, |tabs, cx| {
                tabs.shown = at;
                cx.notify();
            });
            cx.run_until_parked();
        };
        cx.run_until_parked();
        set_all(&seen[0], 7, cx);
        // Copied whole, or in part, it is in the frame as much as drawn.
        for _ in 0..3 {
            tabs.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
        assert!(
            held.0.borrow().is_empty(),
            "nothing is held of what is shown"
        );

        show(1, cx);
        assert_eq!(
            held.0.borrow().len(),
            2,
            "what passes isn't held, nor what a part was drawn from"
        );
        set_all(&seen[1], 9, cx);
        seen[0].borrow_mut().clear();
        show(0, cx);
        assert_eq!(count(&seen[0], "a", cx), 7);
        assert_eq!(count(&seen[0], "b", cx), 7);
        assert_eq!(
            count(&seen[0], "passing", cx),
            0,
            "what passes went with the frame"
        );
        assert!(held.0.borrow().is_empty(), "they are its elements' again");

        // The other's nobody holds.
        seen[1].borrow_mut().clear();
        show(1, cx);
        assert_eq!(count(&seen[1], "a", cx), 0);

        // One no longer in it as it is drawn again goes, and so does one that goes while it is shown.
        let screen = tabs.update(cx, |tabs, _| tabs.screens[0].0.clone());
        let have = |parts: Vec<&'static str>, cx: &mut VisualTestContext| {
            screen.update(cx, |screen, cx| {
                screen.parts = parts;
                cx.notify();
            });
            cx.run_until_parked();
        };
        have(vec!["a"], cx);
        show(0, cx);
        assert_eq!(count(&seen[0], "a", cx), 7);
        have(vec!["a", "b"], cx);
        assert_eq!(count(&seen[0], "b", cx), 0);
    }

    /// A list a person scrolled is where they left it as its view is back; what was pointed at isn't held.
    #[gpui::test]
    fn what_a_hidden_view_scrolled_is_held_and_not_what_was_pointed_at(cx: &mut TestAppContext) {
        struct Scrolls;
        impl Render for Scrolls {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let long = div().id("long").h(px(900.)).w_full().on_click(|_, _, _| {});
                div().id("list").size_full().overflow_y_scroll().child(long)
            }
        }
        struct Shows(Entity<Scrolls>, HeldStates, bool);
        impl Render for Shows {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let shown = (self.2).then(|| self.0.clone().kept().holding(&self.1));
                div().w(px(100.)).h(px(100.)).children(shown)
            }
        }
        let held = HeldStates::default();
        let states = held.clone();
        let (view, cx) = cx.add_window_view(|_, cx| Shows(cx.new(|_| Scrolls), states, true));
        cx.run_until_parked();
        cx.simulate_event(crate::ScrollWheelEvent {
            position: point(px(50.), px(50.)),
            delta: crate::ScrollDelta::Pixels(point(px(0.), px(-300.))),
            ..Default::default()
        });
        cx.run_until_parked();
        let mut show = |on: bool| {
            view.update(cx, |view, cx| {
                view.2 = on;
                cx.notify();
            });
            cx.run_until_parked();
        };
        show(false);
        let scrolled = |state: &ElementStateBox| {
            let state = state
                .inner
                .downcast_ref::<Option<InteractiveElementState>>()?;
            let offset = state.as_ref()?.scroll_offset.as_ref()?;
            Some(offset.borrow().y)
        };
        let has: Vec<_> = held.0.borrow().values().map(scrolled).collect();
        assert_eq!(has, [Some(px(-300.))]);
        show(true);
        assert!(held.0.borrow().is_empty());
        show(false);
        let has: Vec<_> = held.0.borrow().values().map(scrolled).collect();
        assert_eq!(has, [Some(px(-300.))], "it is where it was");
    }

    #[gpui::test]
    fn held_states_go_with_whoever_holds_them(cx: &mut TestAppContext) {
        let seen = Seen::default();
        let (tabs, cx) = cx.add_window_view(|_, cx| Tabs {
            screens: vec![(
                cx.new(|_| Counts {
                    parts: vec!["a"],
                    seen: seen.clone(),
                }),
                Some(HeldStates::default()),
            )],
            shown: 0,
        });
        cx.run_until_parked();
        let state = seen.borrow().last().map(|(_, count)| count.downgrade());
        let state = state.expect("it was drawn");
        seen.borrow_mut().clear();
        tabs.update(cx, |tabs, cx| {
            tabs.shown = 1;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(state.upgrade().is_some());
        tabs.update(cx, |tabs, _| tabs.screens.clear());
        cx.run_until_parked();
        assert!(state.upgrade().is_none());
    }

    /// Rows, each kept by its words, under a line of the view's own.
    struct Rows {
        words: Vec<SharedString>,
        drawn: Rc<RefCell<Vec<usize>>>,
        above: Pixels,
        faded: f32,
        counted: Entity<usize>,
        over: bool,
        stays: bool,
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
                        .child(text.clone())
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
                .stays(self.stays)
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
            stays: false,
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

    /// Hears what its rows tell it as they are drawn, each a part; all of it is a part itself.
    struct Hears {
        notes: Notes,
        heard: Rc<RefCell<Vec<(usize, usize)>>>,
        reads: [Entity<usize>; 3],
        /// How often it was drawn anew for nothing its rows read.
        around: usize,
    }

    impl Render for Hears {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (notes, heard) = (self.notes.clone(), self.heard.clone());
            let rows = self.reads.clone().map(|read| {
                let (notes, heard) = (notes.clone(), heard.clone());
                let hear = |heard: &RefCell<Vec<(usize, usize)>>, said: (usize, usize)| {
                    let mut heard = heard.borrow_mut();
                    match heard.iter_mut().find(|one| one.0 == said.0) {
                        Some(one) => *one = said,
                        None => heard.push(said),
                    }
                };
                kept(("row", read.entity_id()), (), move |_, _| {
                    let (notes, heard, read) = (notes.clone(), heard.clone(), read.clone());
                    crate::canvas(
                        move |_, window, cx| {
                            let said = (*read.read(cx) / 10, *read.read(cx));
                            hear(&heard, said);
                            let heard = heard.clone();
                            window.note(&notes, move |_| hear(&heard, said));
                        },
                        |_, _, _, _| {},
                    )
                    .h(px(10.))
                })
            });
            div()
                .child(crate::canvas(
                    move |_, _, _| {
                        heard.borrow_mut().clear();
                        notes.empty();
                    },
                    |_, _, _, _| {},
                ))
                .children(rows)
        }
    }

    #[gpui::test]
    fn what_a_part_told_is_told_again_in_its_place_as_it_is_copied(cx: &mut TestAppContext) {
        struct Around(Entity<Hears>, usize);
        impl Render for Around {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .child(self.0.clone().kept())
                    .child(SharedString::from(self.1.to_string()))
            }
        }
        let heard = Rc::new(RefCell::new(Vec::new()));
        let told = heard.clone();
        let (around, cx) = cx.add_window_view(|_, cx| {
            let reads = [10, 20, 30].map(|at| cx.new(|_| at));
            let hears = cx.new(|_| Hears {
                notes: Notes::default(),
                heard: told,
                reads,
                around: 0,
            });
            Around(hears, 0)
        });
        cx.run_until_parked();
        let hears = around.read_with(cx, |around, _| around.0.clone());
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            heard.borrow().clone()
        };
        assert_eq!(draw(cx), [(1, 10), (2, 20), (3, 30)]);
        // It hears again, its rows copied: each once, in their order, frame after frame.
        for _ in 0..3 {
            hears.update(cx, |hears, cx| {
                hears.around += 1;
                cx.notify();
            });
            assert_eq!(draw(cx), [(1, 10), (2, 20), (3, 30)]);
        }
        // One of them drawn anew stands between those copied.
        let middle = hears.read_with(cx, |hears, _| hears.reads[1].clone());
        cx.update(|_, cx| {
            hears.update(cx, |_, cx| cx.notify());
            middle.update(cx, |said, cx| {
                *said = 21;
                cx.notify();
            });
        });
        assert_eq!(draw(cx), [(1, 10), (2, 21), (3, 30)]);
        // Copied with what hears them, they have been heard: nothing is told twice.
        around.update(cx, |around, cx| {
            around.1 += 1;
            cx.notify();
        });
        assert_eq!(draw(cx), [(1, 10), (2, 21), (3, 30)]);
        hears.update(cx, |_, cx| cx.notify());
        assert_eq!(draw(cx), [(1, 10), (2, 21), (3, 30)]);
        // One drawn alone, what hears it copied around it, says what it is now in place of what it was.
        middle.update(cx, |said, cx| {
            *said = 22;
            cx.notify();
        });
        assert_eq!(draw(cx), [(1, 10), (2, 22), (3, 30)]);
        hears.update(cx, |_, cx| cx.notify());
        assert_eq!(draw(cx), [(1, 10), (2, 22), (3, 30)]);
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
        // What tells of a menu that shuts asks, and then the menu does, with nothing changed since: the same is asked twice.
        let counted = rows.read_with(cx, |rows, _| rows.counted.clone());
        let twice = move |window: &mut Window, cx: &mut App| {
            counted.update(cx, |count, _| *count += 1);
            window.refresh();
        };
        assert_eq!(refreshed(cx, &twice), [1]);
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        rows.read_with(cx, |rows, _| rows.drawn.borrow_mut().clear());
        // What is put off, and each that waits for the next frame, is a handler of its own: what it changed, which GPUI can't
        // see, wasn't told by the one before it.
        let counted = rows.read_with(cx, |rows, _| rows.counted.clone());
        let tells = move |window: &mut Window, cx: &mut App| {
            counted.update(cx, |count, _| *count += 1);
            window.refresh();
        };
        let drawn = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            rows.read_with(cx, |rows, _| std::mem::take(&mut *rows.drawn.borrow_mut()))
        };
        cx.update(|window, cx| {
            tells(window, cx);
            window.defer(cx, |window, _| window.refresh());
        });
        assert_eq!(drawn(cx), [0, 1, 2]);
        cx.update(|window, _| {
            window.on_next_frame(tells.clone());
            window.on_next_frame(|window, _| window.refresh());
        });
        cx.update(|window, cx| assert_eq!(window.simulate_next_frame(cx), 2));
        assert_eq!(drawn(cx), [0, 1, 2]);
    }

    #[gpui::test]
    fn a_part_stays_as_it_was_until_it_is_let_go(cx: &mut TestAppContext) {
        let (rows, cx) = rows(cx);
        let change = |rows: &mut Rows, cx: &mut Context<Rows>| {
            rows.words[0] = "another".into();
            rows.counted.update(cx, |count, cx| {
                *count += 1;
                cx.notify();
            });
            cx.notify();
        };
        rows.update(cx, |rows, cx| {
            rows.stays = true;
            change(rows, cx);
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        rows.update(cx, |_, cx| cx.notify());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        rows.read_with(cx, |rows, _| assert!(rows.drawn.borrow().is_empty()));
        let let_go = drawn_by(&rows, cx, |rows, cx| {
            rows.stays = false;
            cx.notify();
        });
        assert_eq!(let_go, [0, 1]);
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
        // Covered under a pointer that is still, it isn't hovered any more: the next frame draws it, and it alone, and not the
        // one that covers it a second time.
        let covered = drawn_by(&rows, cx, |rows, cx| {
            rows.over = true;
            cx.notify();
        });
        assert!(covered.is_empty(), "{covered:?}");
        cx.update(|window, cx| window.simulate_next_frame(cx));
        assert_eq!(drawn_by(&rows, cx, |_, _| {}), [0]);
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// Asks for the next frame `left` times, as what moves does.
    struct Moves(Rc<Cell<usize>>, Rc<Cell<usize>>);

    impl Render for Moves {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (left, drawn) = (self.0.clone(), self.1.clone());
            div().child(kept("around", (), move |_, _| {
                let (left, drawn) = (left.clone(), drawn.clone());
                div().child(kept("moves", (), move |window, _: &mut App| {
                    drawn.set(drawn.get() + 1);
                    if left.get() > 0 {
                        left.set(left.get() - 1);
                        window.request_animation_frame();
                    }
                    div().size(px(5.))
                }))
            }))
        }
    }

    #[gpui::test]
    fn what_moves_in_a_part_goes_on_as_it_is_drawn_alone(cx: &mut TestAppContext) {
        let (left, drawn) = (Rc::new(Cell::new(6)), Rc::new(Cell::new(0)));
        let (moves, told) = (left.clone(), drawn.clone());
        let (_, cx) = cx.add_window_view(|_, _| Moves(moves, told));
        for _ in 0..10 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert_eq!((left.get(), drawn.get()), (0, 7));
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
                        .child(inner.clone().kept())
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
        // The outer as well, as it stands taller.
        assert_eq!((drawn.get(), leaves.get()), (before.0, before.1 + 1));
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// One of a tree of parts, each kept in the one it is in, with something of its own on either side of those in it.
    struct Branch {
        name: usize,
        inside: Vec<Entity<Branch>>,
        /// Over the window, from here.
        over: Option<Entity<Branch>>,
        /// Drawn as a list's rows, made as they come into view.
        rows: Option<(crate::ListState, Vec<Entity<Branch>>)>,
        words: SharedString,
        hue: f32,
        clips: bool,
        fades: bool,
        said: bool,
        /// What it says of all the page to assistive technology, if anything.
        says: Option<Says>,
        level: Option<i32>,
        focus: FocusHandle,
        drawn: Rc<RefCell<Vec<usize>>>,
    }

    /// It is a modal dialog, with nothing before it in reach; or the option a field elsewhere is on.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Says {
        Modal,
        Option,
    }

    impl Render for Branch {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            use crate::util::FluentBuilder as _;
            self.drawn.borrow_mut().push(self.name);
            let rows = self.rows.clone().map(|(state, rows)| {
                crate::list(state, move |at, _, _| {
                    div()
                        .p(px(1.))
                        .child(rows[at].clone().kept())
                        .into_any_element()
                })
                .w_full()
                .h(px(60.))
            });
            let body = div()
                .id(("branch", self.name))
                .key_context(if self.fades { "faded" } else { "branch" })
                .track_focus(&self.focus)
                .tab_index(0)
                .p(px(2.))
                .bg(crate::hsla(self.hue, 0.5, 0.5, 0.9))
                .border_1()
                .hover(|style| style.border_color(rgb(0xff0000)))
                .on_click(|_, _, _| {})
                .when(self.said, |body| {
                    body.role(Role::Group).aria_label(self.words.clone())
                })
                .when_some(self.says, |body, says| {
                    let role = match says {
                        Says::Modal => Role::Dialog,
                        Says::Option => Role::ListBoxOption,
                    };
                    let tells = crate::canvas(
                        move |_, window, _| match says {
                            Says::Modal => window.accessibility_modal(),
                            Says::Option => window.accessibility_option(),
                        },
                        |_, _, _, _| {},
                    );
                    body.role(role).child(tells)
                })
                .when(self.clips, |body| body.overflow_hidden().rounded(px(6.)))
                .when(self.fades, |body| body.opacity(0.7))
                .child(div().id("before").h(px(3.)).w(px(20.)).bg(rgb(0x00ff00)))
                .child(self.words.clone())
                .children(self.inside.iter().map(|part| part.clone().kept()))
                .children(rows)
                .children(
                    (self.over.clone()).map(|part| deferred(div().absolute().child(part.kept()))),
                )
                .child(
                    div()
                        .id("after")
                        .cursor_pointer()
                        .h(px(3.))
                        .w(px(30.))
                        .bg(rgb(0x0000ff)),
                );
            Stacks(self.level, body.into_any_element())
        }
    }

    /// Stacked at a level of its own, if any.
    struct Stacks(Option<i32>, AnyElement);

    impl Element for Stacks {
        type RequestLayoutState = ();
        type PrepaintState = ();
        fn id(&self) -> Option<ElementId> {
            None
        }
        fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
            None
        }
        fn request_layout(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            window: &mut Window,
            cx: &mut App,
        ) -> (LayoutId, ()) {
            (self.1.request_layout(window, cx), ())
        }
        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            match self.0 {
                Some(level) => window.with_stacking(level, |window| {
                    self.1.prepaint(window, cx);
                }),
                None => {
                    self.1.prepaint(window, cx);
                }
            }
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
            match self.0 {
                Some(level) => window.with_stacking(level, |window| self.1.paint(window, cx)),
                None => self.1.paint(window, cx),
            }
        }
    }

    struct Trunk(Entity<Branch>);

    impl Render for Trunk {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.0.clone().kept())
        }
    }

    /// A tree of parts four deep, and all of them.
    fn branches(
        cx: &mut TestAppContext,
        drawn: Rc<RefCell<Vec<usize>>>,
    ) -> (Vec<Entity<Branch>>, &mut VisualTestContext) {
        fn grow(
            deep: usize,
            all: &mut Vec<Entity<Branch>>,
            drawn: &Rc<RefCell<Vec<usize>>>,
            cx: &mut App,
        ) -> Entity<Branch> {
            let inside = (0..if deep == 0 { 0 } else { 3 })
                .map(|_| grow(deep - 1, all, drawn, cx))
                .collect();
            let over = (deep == 1 && all.len() % 2 == 0).then(|| grow(0, all, drawn, cx));
            let rows = (deep == 2).then(|| {
                let rows: Vec<_> = (0..6).map(|_| grow(0, all, drawn, cx)).collect();
                let state = crate::ListState::new(rows.len(), crate::ListAlignment::Top, px(10.));
                (state, rows)
            });
            let name = all.len();
            let part = cx.new(|cx| Branch {
                name,
                inside,
                over,
                rows,
                words: format!("part {name}").into(),
                hue: 0.1,
                clips: name % 3 == 0,
                fades: name % 5 == 0,
                said: name % 2 == 0,
                says: None,
                level: (name % 4 == 0).then_some(1),
                focus: cx.focus_handle(),
                drawn: drawn.clone(),
            });
            all.push(part.clone());
            part
        }
        let mut all = Vec::new();
        let (_, cx) = cx.add_window_view(|_, cx| Trunk(grow(3, &mut all, &drawn, cx)));
        let handle = cx.update(|window, _| window.window_handle());
        cx.test_window(handle).simulate_accessibility_activation();
        cx.simulate_resize(size(px(300.), px(4000.)));
        cx.run_until_parked();
        drawn.borrow_mut().clear();
        (all, cx)
    }

    #[gpui::test]
    fn a_part_that_changes_is_drawn_alone_in_what_it_is_in(cx: &mut TestAppContext) {
        let drawn: Rc<RefCell<Vec<usize>>> = Rc::default();
        let (all, cx) = branches(cx, drawn.clone());
        for (at, part) in all.iter().enumerate() {
            part.update(cx, |part, cx| {
                part.hue += 0.3;
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let parts = mem::take(&mut *drawn.borrow_mut());
            // A row out of its list's view isn't drawn.
            assert!(parts == [at] || parts.is_empty(), "{at}: {parts:?}");
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            drawn.borrow_mut().clear();
        }
    }

    /// A list's row is laid out by itself: nothing around it says what room it takes but it, and it is drawn alone only
    /// while it takes what it did.
    #[gpui::test]
    fn a_lists_row_that_comes_to_be_taller_moves_those_under_it(cx: &mut TestAppContext) {
        struct Tall(Pixels, u32);
        struct Thread(crate::ListState, Vec<Entity<Tall>>, Rc<Cell<usize>>);
        impl Render for Thread {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                self.2.set(self.2.get() + 1);
                let rows = self.1.clone();
                crate::list(self.0.clone(), move |at, _, _| {
                    let row = rows[at].clone();
                    let draw = move |_: &mut Window, cx: &mut App| {
                        let Tall(tall, hue) = *row.read(cx);
                        div().w_full().child(div().h(tall).w_full().bg(rgb(hue)))
                    };
                    kept(("row", at), (), draw).into_any_element()
                })
                .size_full()
            }
        }
        struct Screen(Entity<Thread>);
        impl Render for Screen {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().size_full().child(self.0.clone().kept())
            }
        }
        let state = crate::ListState::new(3, crate::ListAlignment::Top, px(10.));
        let (list, threads) = (state.clone(), Rc::new(Cell::new(0)));
        let (mut rows, drawn) = (Vec::new(), threads.clone());
        let (_, cx) = cx.add_window_view(|_, cx| {
            rows = (0..3).map(|_| cx.new(|_| Tall(px(20.3), 0))).collect();
            Screen(cx.new(|_| Thread(list, rows.clone(), drawn)))
        });
        cx.simulate_resize(size(px(200.), px(300.)));
        cx.run_until_parked();
        let mut change = |cx: &mut VisualTestContext, tall: f32, hue: u32| {
            threads.set(0);
            rows[0].update(cx, |row, cx| {
                *row = Tall(px(tall), hue);
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let (drawn, under) = (
                threads.get(),
                state.bounds_for_item(1).expect("it shows").top(),
            );
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            (drawn, f32::from(under).round())
        };
        // Otherwise coloured, it is drawn alone; taller and shorter, with what it is in.
        assert_eq!(change(cx, 20.3, 0xff0000), (0, 20.));
        assert_eq!(change(cx, 60.3, 0xff0000), (1, 60.));
        assert_eq!(change(cx, 10.3, 0xff0000), (1, 10.));
        assert_eq!(change(cx, 10.3, 0x00ff00), (0, 10.));
    }

    /// Lays its child out and prepaints it, and shows it nowhere, as what is copied whole does what is out of sight.
    struct Unshown(AnyElement);

    impl IntoElement for Unshown {
        type Element = crate::Canvas<()>;
        fn into_element(mut self) -> Self::Element {
            crate::canvas(
                move |_, window, cx| {
                    let room = size(crate::AvailableSpace::MinContent, px(100.).into());
                    self.0.layout_as_root(room, window, cx);
                    self.0.prepaint(window, cx);
                },
                |_, (), _, _| {},
            )
        }
    }

    #[gpui::test]
    fn a_part_laid_out_and_shown_nowhere_is_not_drawn_alone(cx: &mut TestAppContext) {
        struct Copies(Entity<usize>, bool, Rc<Cell<usize>>);
        impl Render for Copies {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (read, copies, drawn) = (self.0.clone(), self.1, self.2.clone());
                div().size_full().child(kept("around", copies, move |_, _| {
                    drawn.set(drawn.get() + 1);
                    let read = read.clone();
                    let inside = kept("inside", (), move |_, cx| {
                        div()
                            .size(px(10. + *read.read(cx) as f32))
                            .bg(rgb(0xff0000))
                    });
                    div().size_full().when(copies, |around| {
                        around.child(Unshown(inside.into_any_element()))
                    })
                }))
            }
        }
        let (read, drawn) = (cx.new(|_| 0), Rc::new(Cell::new(0)));
        let (screen, cx) = cx.add_window_view(|_, _| Copies(read.clone(), true, drawn.clone()));
        cx.run_until_parked();
        drawn.set(0);
        read.update(cx, |count, cx| {
            *count += 1;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(drawn.get() > 0, "what it is in is drawn");
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        screen.update(cx, |screen, cx| {
            screen.1 = false;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// A part told as it is drawn, as a card that it has the focus, moves what it is in by the frame it asks for: what was
    /// drawn before that is late, not stale.
    #[gpui::test]
    fn what_a_part_asks_for_as_it_is_drawn_is_drawn_before_it_is_looked_at(
        cx: &mut TestAppContext,
    ) {
        struct Canvas(Entity<usize>, Rc<Cell<usize>>);
        impl Render for Canvas {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (told, at) = (self.0.clone(), self.1.clone());
                kept("canvas", (), move |_, _| {
                    let (told, moves) = (told.clone(), at.clone());
                    let card = kept("card", (), move |window, cx: &mut App| {
                        let to = *told.read(cx);
                        if moves.replace(to) != to {
                            window.refresh();
                        }
                        div().size(px(5.))
                    });
                    let left = px(at.get() as f32);
                    div()
                        .child(div().ml(left).size(px(10.)).bg(rgb(0xff0000)))
                        .child(card)
                })
            }
        }
        let told = cx.new(|_| 0);
        let (_, cx) = cx.add_window_view(|_, _| Canvas(told.clone(), Rc::default()));
        cx.run_until_parked();
        for to in [20, 40] {
            let stale = cx.update(|window, cx| {
                // Not by `notify`, for which a test draws a frame of its own.
                told.update(cx, |told, _| *told = to);
                window.invalidator.dirty_view(told.entity_id());
                window.invalidator.set_dirty(true);
                window.stale_in_frame(cx)
            });
            assert_eq!(stale, None);
        }
    }

    /// Asked before the frame is shown, by a part drawn with nothing around it, what it is in is drawn again, and nothing else.
    #[gpui::test]
    fn what_a_part_drawn_alone_asks_for_is_drawn_again_with_what_it_is_in_alone(
        cx: &mut TestAppContext,
    ) {
        struct Canvas(
            Entity<usize>,
            Rc<Cell<usize>>,
            Rc<RefCell<Vec<&'static str>>>,
        );
        impl Render for Canvas {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (told, at, drawn) = (self.0.clone(), self.1.clone(), self.2.clone());
                let beside = drawn.clone();
                let canvas = kept("canvas", (), move |_, _| {
                    drawn.borrow_mut().push("canvas");
                    let (told, moves, drawn) = (told.clone(), at.clone(), drawn.clone());
                    let card = kept("card", (), move |window, cx: &mut App| {
                        drawn.borrow_mut().push("card");
                        let to = *told.read(cx);
                        if moves.replace(to) != to {
                            window.refresh_before_shown();
                        }
                        div().size(px(5.))
                    });
                    let left = px(at.get() as f32);
                    div()
                        .child(div().ml(left).size(px(10.)).bg(rgb(0xff0000)))
                        .child(card)
                });
                let beside = kept("beside", (), move |_, _| {
                    beside.borrow_mut().push("beside");
                    div().size(px(5.))
                });
                div().child(canvas).child(beside)
            }
        }
        let (told, drawn) = (cx.new(|_| 0), Rc::new(RefCell::new(Vec::new())));
        let (_, cx) = cx.add_window_view(|_, _| Canvas(told.clone(), Rc::default(), drawn.clone()));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        drawn.borrow_mut().clear();
        told.update(cx, |told, cx| {
            *told = 20;
            cx.notify();
        });
        assert_eq!(*drawn.borrow(), ["card", "canvas", "card"]);
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// Two frames are the same where each thing is and is over what it was over, whatever its number in the order; what one
    /// lacks is named itself, and not what stands in its place in the list.
    #[test]
    fn two_frames_are_told_apart_by_what_shows_and_what_it_is_over() {
        let shown = |said: &str, x: f32, order: u32| super::Shown {
            said: format!("{said} {{ x: {x}px }}"),
            at: Bounds::new(point(px(x), px(0.)), size(px(20.), px(20.))).scale(1.),
            order,
        };
        let frame = |quads: Vec<super::Shown>| super::Seen {
            drawn: vec![("quad", quads)],
            hears: vec![("key node", vec!["in None".to_owned()])],
        };
        let differs =
            |one: Vec<super::Shown>,
             other: fn(&dyn Fn(&str, f32, u32) -> super::Shown) -> Vec<super::Shown>| {
                frame(one).differs(&frame(other(&shown)), || frame(other(&shown)))
            };
        // Side by side, one numbered higher for what is drawn elsewhere.
        let side = vec![shown("a", 0., 1), shown("b", 50., 60)];
        assert_eq!(
            differs(side, |shown| vec![shown("b", 50., 1), shown("a", 0., 3)]),
            None
        );
        // One over the other, and the other way.
        let over = || vec![shown("a", 0., 1), shown("b", 10., 2)];
        assert_eq!(
            differs(over(), |shown| vec![shown("a", 0., 4), shown("b", 10., 9)]),
            None
        );
        let said = differs(over(), |shown| vec![shown("b", 10., 1), shown("a", 0., 2)]);
        assert!(said.is_some_and(|said| said.starts_with("stacking ")));
        // At one place in the order, as in a layer, the one painted later is over the other.
        let layer = || vec![shown("a", 0., 1), shown("b", 10., 1)];
        assert_eq!(
            differs(layer(), |shown| vec![shown("a", 0., 1), shown("b", 10., 2)]),
            None
        );
        let said = differs(layer(), |shown| vec![shown("b", 10., 1), shown("a", 0., 1)]);
        assert!(said.is_some_and(|said| said.starts_with("stacking ")));
        // The one that isn't there is the one said.
        let said = differs(vec![shown("b", 50., 1)], |shown| {
            vec![shown("a", 0., 1), shown("b", 50., 1)]
        });
        assert_eq!(
            said.as_deref(),
            Some("quad 0 of 1 is None, and drawn whole, of 2, Some(\"a { x: 0px }\")")
        );
        // It moved between two whole frames too: it is the time's.
        let moving = frame(vec![shown("a", 0., 1)])
            .differs(&frame(vec![shown("a", 5., 1)]), || {
                frame(vec![shown("a", 9., 1)])
            });
        assert_eq!(moving, None);
    }

    #[test]
    fn two_frames_are_alike_but_for_the_last_bits_of_a_place() {
        let said = |said: &str| Some(said.to_owned());
        let alike = |one: &str, other: &str| alike(said(one).as_ref(), said(other).as_ref());
        assert!(alike("x: 1528.0161px", "x: 1528.016px"));
        assert!(!alike("x: 1528.016px", "x: 1528.516px"));
        assert!(!alike("x: 1528px", "x: 1529px"));
        assert!(!alike("Solid", "Dashed"));
        assert!(!alike("a: 0.4", "a: 0.55"));
        assert!(!super::alike(said("x").as_ref(), None));
    }

    /// Tall rows scrolled in a box that cuts them, each a part that travels: buttons one under another, each of which says it
    /// was pressed, and where in the window it stood as it was drawn.
    struct Travels {
        scrolled: Pixels,
        above: Pixels,
        drawn: Rc<RefCell<Vec<usize>>>,
        pressed: Rc<RefCell<Vec<(usize, usize, Point<Pixels>)>>>,
        focus: FocusHandle,
        /// Whether the first row says it stands where it is drawn.
        stands: bool,
        popped: bool,
        /// What a part in each row reads.
        counted: Entity<usize>,
    }

    const TALL: usize = 20;
    const BUTTON: f32 = 40.;

    impl Render for Travels {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = (0..3).map(|row| {
                let (drawn, pressed) = (self.drawn.clone(), self.pressed.clone());
                let (focus, stands, popped) = (self.focus.clone(), self.stands, self.popped);
                let counted = self.counted.clone();
                let part = kept(("row", row), (stands, popped), move |window, _| {
                    drawn.borrow_mut().push(row);
                    if stands && row == 0 {
                        window.stands_here();
                    }
                    let buttons = (0..TALL).map(|at| {
                        let pressed = pressed.clone();
                        let stood = Rc::new(Cell::new(Point::default()));
                        let here = stood.clone();
                        div()
                            .id(at)
                            .relative()
                            .h(px(BUTTON))
                            .w_full()
                            .border_1()
                            .border_color(rgb(0x00ff00))
                            .bg(rgb(0x100000 * row as u32 + 0x000500 * at as u32))
                            .hover(|style| style.bg(rgb(0x0000ff)))
                            .on_click(move |_, _, _| {
                                pressed.borrow_mut().push((row, at, stood.get()));
                            })
                            .when(at == 3, |button| {
                                button.track_focus(&focus).focus(|style| style.border_4())
                            })
                            .when(at == 5, |button| button.shadow_lg())
                            // Cut round by its own box.
                            .child(
                                div()
                                    .size_6()
                                    .rounded_lg()
                                    .overflow_hidden()
                                    .child(div().size_8().bg(rgb(0xff00ff)).child("words")),
                            )
                            .child(
                                crate::canvas(
                                    move |bounds, _, _| here.set(bounds.origin),
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                            .when(at == 7 && popped, |button| {
                                button.child(deferred(div().size_10().bg(rgb(0xffff00))))
                            })
                    });
                    let counted = counted.clone();
                    let inside = kept("inside", (), move |_, cx| {
                        let count = *counted.read(cx) as f32;
                        div()
                            .id("inside")
                            .size(px(12.))
                            .bg(gpui::hsla(count / 30., 1., 0.5, 1.))
                            .hover(|style| style.bg(rgb(0xffffff)))
                            .on_click(|_, _, _| {})
                    });
                    let inside = div().absolute().top(px(130.)).right_0().child(inside);
                    div().relative().w_full().children(buttons).child(inside)
                });
                part.travels(true)
            });
            div().size_full().child(div().h(self.above)).child(
                div()
                    .h(px(200.))
                    .w(px(160.))
                    .relative()
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .top(-self.scrolled)
                            .left_0()
                            .w_full()
                            .children(rows),
                    ),
            )
        }
    }

    fn travels(cx: &mut TestAppContext, scale: f32) -> (Entity<Travels>, &mut VisualTestContext) {
        let (rows, cx) = cx.add_window_view(|_, cx| Travels {
            scrolled: px(0.),
            above: px(20.),
            drawn: Rc::default(),
            pressed: Rc::default(),
            focus: cx.focus_handle(),
            stands: false,
            popped: false,
            counted: cx.new(|_| 0),
        });
        cx.simulate_scale_factor_change(scale);
        cx.simulate_resize(size(px(200.), px(300.)));
        cx.run_until_parked();
        rows.read_with(cx, |rows, _| rows.drawn.borrow_mut().clear());
        (rows, cx)
    }

    /// Scrolls to `to` and draws that frame: the rows drawn anew for it.
    fn scrolls(rows: &Entity<Travels>, cx: &mut VisualTestContext, to: f32) -> Vec<usize> {
        rows.update(cx, |rows, cx| {
            rows.scrolled = px(to);
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        rows.read_with(cx, |rows, _| std::mem::take(&mut *rows.drawn.borrow_mut()))
    }

    /// The frame, as it was put together, is as it would be drawn whole.
    fn nothing_stale(rows: &Entity<Travels>, cx: &mut VisualTestContext, at: &str) {
        assert_eq!(
            cx.update(|window, cx| window.stale_in_frame(cx)),
            None,
            "{at}"
        );
        rows.read_with(cx, |rows, _| rows.drawn.borrow_mut().clear());
    }

    #[gpui::test]
    fn a_row_that_travels_is_put_where_it_comes_to_be_and_is_as_it_would_be_drawn_there(
        cx: &mut TestAppContext,
    ) {
        for scale in [1., 1.25, 2.] {
            let (rows, cx) = travels(cx, scale);
            // Whole pixels of the device at each scale; the rows are 800 tall, the box 200.
            let mut at = 0.;
            // The first is drawn past the clip as it first moves, and is put from there.
            scrolls(&rows, cx, 4.);
            nothing_stale(&rows, cx, "as it set off");
            scrolls(&rows, cx, 0.);
            let mut whole = 0;
            for step in 0..60 {
                at += if step < 40 { 44. } else { -36. };
                let drawn = scrolls(&rows, cx, at);
                whole += usize::from(drawn.is_empty());
                // Compared from a frame put together, and the next goes on from the one drawn whole.
                if step % 3 == 0 {
                    nothing_stale(&rows, cx, &format!("at {at}, {scale}"));
                    scrolls(&rows, cx, at + 4.);
                    at += 4.;
                }
            }
            assert!(whole > 30, "it is put, and not drawn: {whole} at {scale}");
        }
    }

    /// A lane: a box that scrolls in a kept part, with cards kept in it, what is said between them, and one with a light in
    /// it that the scene moves and a line faded as one.
    struct Lane {
        slides: bool,
        drawn: Rc<Cell<usize>>,
        cards: Rc<RefCell<Vec<usize>>>,
        pressed: Rc<RefCell<Vec<usize>>>,
        motion: crate::LoopMotion,
        sticks: bool,
        /// In a dialog, whose round corners cut each of its own.
        round: bool,
        /// How far along what is beside it has moved it, and how much of its room that takes.
        aside: f32,
        less: f32,
        /// Where the pointer was heard to move to.
        moved: Rc<RefCell<Vec<Point<Pixels>>>>,
    }

    const CARD: f32 = 60.;
    const CARDS: usize = 90;

    impl Render for Lane {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (drawn, cards, pressed) =
                (self.drawn.clone(), self.cards.clone(), self.pressed.clone());
            let (slides, sticks, motion) = (self.slides, self.sticks, self.motion.clone());
            let (round, wide) = (self.round, px(200. - self.less));
            let lane = kept("lane", self.less.to_bits(), move |_, _: &mut App| {
                drawn.set(drawn.get() + 1);
                let all = (0..CARDS).map(|at| {
                    let (cards, pressed) = (cards.clone(), pressed.clone());
                    let card = kept(at, (), move |_, _: &mut App| {
                        cards.borrow_mut().push(at);
                        let pressed = pressed.clone();
                        div()
                            .id("card")
                            .size_full()
                            .bg(gpui::hsla(at as f32 / CARDS as f32, 1., 0.5, 1.))
                            .hover(|card| card.bg(rgb(0xffffff)))
                            .on_click(move |_, _, _| pressed.borrow_mut().push(at))
                            .child(SharedString::from(format!("card {at}")))
                    });
                    let motion = motion.clone();
                    let light = crate::canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            window.paint_looped(&motion, bounds, bounds.center(), |window| {
                                window.paint_quad(crate::fill(bounds, rgb(0x00ff00)));
                            });
                        },
                    );
                    let shape = crate::canvas(
                        |_, _, _| (),
                        |bounds, _, window, _| {
                            let mut path = crate::PathBuilder::fill();
                            path.move_to(bounds.origin);
                            path.line_to(bounds.top_right());
                            path.line_to(bounds.bottom_right());
                            window.paint_path(path.build().unwrap(), rgb(0x123456));
                        },
                    );
                    let faint = div().opacity(0.5).bg(rgb(0x0000ff)).size(px(9.));
                    let faint = faint.child(div().bg(rgb(0xff00ff)).size(px(5.)));
                    div()
                        .flex_none()
                        .h(px(CARD))
                        .p(px(8.))
                        .rounded(px(4.))
                        .border_1()
                        .child(card)
                        .when(at % 7 == 3, |around| around.child(light.size(px(6.))))
                        .when(at % 5 == 1, |around| around.child(faint))
                        .when(at % 6 == 2, |around| around.child(shape.size(px(7.))))
                        .when(sticks && at == 0, |around| {
                            around.child(crate::canvas(
                                |_, window, _| window.sticks_here(),
                                |_, _, _, _| (),
                            ))
                        })
                });
                let lane = div().id("scrolls").h(px(300.)).w(wide).overflow_y_scroll();
                let lane = if slides { lane.slides() } else { lane };
                lane.flex().flex_col().children(all)
            });
            // It scrolls sideways where it is too narrow for its lanes, as a board does: here it isn't.
            let board = div().id("board").size_full().overflow_x_scroll();
            // Over the window, as a dialog is, in words that are no longer the window's own.
            let dialog = |lane| {
                let dialog = div().w(px(200.)).overflow_hidden().rounded(px(24.));
                let over = crate::deferred(dialog.child(lane));
                div().text_color(rgb(0x334455)).child(over)
            };
            let lane = match round {
                true => dialog(lane).into_any_element(),
                false => div().pl(px(self.aside)).child(lane).into_any_element(),
            };
            let moved = self.moved.clone();
            (div().size_full().bg(rgb(0xeeeeee)))
                .on_mouse_move(move |event, _, _| moved.borrow_mut().push(event.position))
                .child(board.child(lane))
        }
    }

    fn lane(
        slides: bool,
        sticks: bool,
        scale: f32,
        cx: &mut TestAppContext,
    ) -> (Entity<Lane>, &mut VisualTestContext) {
        let since = cx.executor().now();
        cx.update(|cx| {
            cx.set_scrollbars(Some(crate::Scrollbars {
                look: Some(crate::ScrollbarLook::Beside),
                size: crate::ScrollbarSize::Auto,
                color: crate::ScrollbarColor {
                    thumb: crate::black(),
                    track: crate::white(),
                },
            }))
        });
        let (lane, cx) = cx.add_window_view(|_, _| Lane {
            slides,
            sticks,
            round: false,
            aside: 0.,
            less: 0.,
            drawn: Rc::default(),
            cards: Rc::default(),
            pressed: Rc::default(),
            moved: Rc::default(),
            motion: crate::LoopMotion::new(Duration::from_secs(1), since, |at| crate::LoopPose {
                opacity: at,
                ..Default::default()
            }),
        });
        cx.simulate_scale_factor_change(scale);
        cx.simulate_resize(size(px(300.), px(400.)));
        cx.run_until_parked();
        // Rested, what it holds is drawn ahead of any scroll.
        cx.executor().advance_clock(READY);
        cx.run_until_parked();
        lane.read_with(cx, |lane, _| {
            lane.drawn.set(0);
            lane.cards.borrow_mut().clear();
        });
        (lane, cx)
    }

    /// The wheel turned `by` over it, and the frame that shows that: how often the lane was drawn, and its cards.
    fn wheel(lane: &Entity<Lane>, by: f32, cx: &mut VisualTestContext) -> (usize, usize) {
        cx.simulate_event(crate::ScrollEvent {
            position: point(px(100.), px(150.)),
            delta: crate::ScrollDelta::Pixels(point(px(0.), px(by))),
            ..Default::default()
        });
        lane.read_with(cx, |lane, _| {
            let cards = std::mem::take(&mut *lane.cards.borrow_mut()).len();
            (lane.drawn.take(), cards)
        })
    }

    #[gpui::test]
    fn what_a_box_holds_goes_as_it_scrolls_and_is_as_it_would_be_drawn_there(
        cx: &mut TestAppContext,
    ) {
        for scale in [1., 1.25, 2.] {
            let (view, cx) = lane(true, false, scale, cx);
            for step in 0..40 {
                // Parts of a pixel too, and past its top.
                let by = if step < 25 { -47.3 } else { 60.1 };
                let (lane, cards) = wheel(&view, by, cx);
                // The card the pointer was over, and the one it is over now.
                assert!(
                    lane == 0 && cards <= 2,
                    "step {step} at {scale}: {lane}, {cards}"
                );
                if step % 5 == 0 {
                    let stale = cx.update(|window, cx| window.stale_in_frame(cx));
                    assert_eq!(stale, None, "step {step} at {scale}");
                    view.read_with(cx, |lane, _| {
                        lane.drawn.set(0);
                        lane.cards.borrow_mut().clear();
                    });
                }
            }
            // At rest it is drawn where it is, once.
            cx.executor().advance_clock(RESTS * 2);
            cx.run_until_parked();
            assert_eq!(view.read_with(cx, |lane, _| lane.drawn.take()), 1);
        }
        // It would be drawn for each frame otherwise.
        let (view, cx) = lane(false, false, 2., cx);
        assert_eq!(wheel(&view, -40., cx).0, 1);
        // And so is one that holds what keeps to its place in the window.
        let (view, cx) = lane(true, true, 2., cx);
        assert_eq!(wheel(&view, -40., cx).0, 1);
    }

    /// Drawn past what shows of it from then on, a box has what was in sight whole as it was drawn, which goes as it scrolls,
    /// and is drawn there as it changes.
    #[gpui::test]
    fn what_was_in_sight_whole_is_not_drawn_again_as_its_box_is_drawn_ahead(
        cx: &mut TestAppContext,
    ) {
        struct Rows {
            rows: Vec<Entity<usize>>,
            drawn: Rc<RefCell<Vec<usize>>>,
        }
        impl Render for Rows {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (rows, drawn) = (self.rows.clone(), self.drawn.clone());
                kept("list", (), move |_, _: &mut App| {
                    let rows = rows.iter().enumerate().map(|(at, row)| {
                        let (row, drawn) = (row.clone(), drawn.clone());
                        kept(("row", at), (), move |_, cx: &mut App| {
                            drawn.borrow_mut().push(at);
                            let words = format!("row {}", row.read(cx));
                            let inside =
                                kept("inside", (), |_, _| div().size(px(40.)).bg(rgb(0x00ff00)));
                            (div().flex_none().h(px(40.)).w_full().bg(rgb(0xff0000)))
                                .child(words)
                                .child(inside)
                        })
                    });
                    let list = div().id("scrolls").w(px(200.)).h(px(400.));
                    let list = list.overflow_y_scroll().slides().flex().flex_col();
                    let holds = div().rounded(px(10.)).overflow_hidden().p(px(20.));
                    holds.child(list.children(rows))
                })
            }
        }
        let rows: Vec<_> = (0..40).map(|_| cx.new(|_| 0)).collect();
        let drawn = Rc::<RefCell<Vec<usize>>>::default();
        let (_, cx) = cx.add_window_view(|_, _| Rows {
            rows: rows.clone(),
            drawn: drawn.clone(),
        });
        cx.run_until_parked();
        drawn.borrow_mut().clear();
        cx.executor().advance_clock(READY * 2);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let again = drawn.take();
        assert!(
            again.contains(&20),
            "what is under is drawn ahead: {again:?}"
        );
        assert!(again.iter().all(|at| !(2..8).contains(at)), "{again:?}");
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        // Half over the top of the box, and changed there.
        for by in [-100., -20.] {
            cx.simulate_event(crate::ScrollWheelEvent {
                position: point(px(60.), px(60.)),
                delta: crate::ScrollDelta::Pixels(point(px(0.), px(by))),
                ..Default::default()
            });
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            cx.executor().advance_clock(READY * 2);
            cx.run_until_parked();
            for at in [2, 3, 5] {
                rows[at].update(cx, |row, cx| {
                    *row += 1;
                    cx.notify();
                });
                assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            }
        }
    }

    /// What opens by the scene is where it was drawn as that ends: nothing in it is drawn again for what moved it being gone.
    #[gpui::test]
    fn what_the_scene_moved_is_not_drawn_again_as_it_rests(cx: &mut TestAppContext) {
        struct Opens(crate::LoopMotion, Rc<Cell<usize>>, Rc<Cell<bool>>);
        impl Render for Opens {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let drawn = self.1.clone();
                let inside = kept("inside", (), move |_, _| {
                    drawn.set(drawn.get() + 1);
                    div()
                        .id("pressed")
                        .size(px(40.))
                        .bg(rgb(0xff0000))
                        .occlude()
                });
                let holds = div().size(px(300.)).rounded(px(10.)).overflow_hidden();
                let holds = holds.p(px(100.)).child(inside).into_any_element();
                div().child(Moves(holds, self.0.clone(), self.2.get()))
            }
        }
        /// Moved by the scene until it has ended, and by nothing then.
        struct Moves(AnyElement, crate::LoopMotion, bool);
        impl Element for Moves {
            type RequestLayoutState = ();
            type PrepaintState = ();

            fn id(&self) -> Option<ElementId> {
                None
            }

            fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
                None
            }

            fn request_layout(
                &mut self,
                _: Option<&GlobalElementId>,
                _: Option<&InspectorElementId>,
                window: &mut Window,
                cx: &mut App,
            ) -> (LayoutId, ()) {
                (self.0.request_layout(window, cx), ())
            }

            fn prepaint(
                &mut self,
                _: Option<&GlobalElementId>,
                _: Option<&InspectorElementId>,
                bounds: Bounds<Pixels>,
                _: &mut (),
                window: &mut Window,
                cx: &mut App,
            ) {
                let (element, motion) = (&mut self.0, &self.1);
                match self.2 {
                    true => drop(element.prepaint(window, cx)),
                    false => window.prepaint_moving(motion, bounds, bounds.center(), |window| {
                        element.prepaint(window, cx);
                    }),
                }
            }

            fn paint(
                &mut self,
                _: Option<&GlobalElementId>,
                _: Option<&InspectorElementId>,
                bounds: Bounds<Pixels>,
                _: &mut (),
                _: &mut (),
                window: &mut Window,
                cx: &mut App,
            ) {
                let (element, motion) = (&mut self.0, &self.1);
                match self.2 {
                    true => element.paint(window, cx),
                    false => {
                        window.paint_moving(motion, bounds, bounds.center(), |window| {
                            element.paint(window, cx)
                        });
                    }
                }
            }
        }
        let since = cx.executor().now();
        let length = Duration::from_millis(100);
        let motion = crate::LoopMotion::once(length, since, |at| crate::LoopPose {
            scale: point(0.5 + at / 2., 0.5 + at / 2.),
            ..Default::default()
        });
        let (drawn, over) = (Rc::<Cell<usize>>::default(), Rc::<Cell<bool>>::default());
        let (view, cx) =
            cx.add_window_view(|_, _| Opens(motion.clone(), drawn.clone(), over.clone()));
        cx.run_until_parked();
        // Nothing moves it any more before the window has shown it where it ends.
        for _ in 0..5 {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        assert!(!motion.has_ended());
        drawn.set(0);
        over.set(true);
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(drawn.get(), 0);
        let carried = cx.update(|window, _| {
            let mut hitboxes = window.rendered_frame.hitboxes.iter();
            hitboxes.any(|hitbox| hitbox.carried.is_some())
        });
        assert!(!carried, "it is hit where it is");
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// Once what it is in has opened: drawn as that moves, it would take a frame of it.
    #[gpui::test]
    fn what_a_box_holds_is_drawn_ahead_once_nothing_moves(cx: &mut TestAppContext) {
        struct Opens {
            motion: crate::LoopMotion,
            drawn: Rc<Cell<usize>>,
        }
        impl Render for Opens {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let motion = self.motion.clone();
                let opens = crate::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        window.paint_moving(&motion, bounds, bounds.center(), |window| {
                            window.paint_quad(crate::fill(bounds, rgb(0x00ff00)));
                        });
                    },
                );
                let drawn = self.drawn.clone();
                let list = kept("list", (), move |_, _: &mut App| {
                    drawn.set(drawn.get() + 1);
                    let rows = (0..40).map(|_| div().flex_none().h(px(30.)).child("row"));
                    let list = div().id("scrolls").size_full().overflow_y_scroll();
                    list.slides().flex().flex_col().children(rows)
                });
                div()
                    .size_full()
                    .child(opens.absolute().size(px(20.)))
                    .child(list)
            }
        }
        let since = cx.executor().now();
        let drawn = Rc::<Cell<usize>>::default();
        let into = drawn.clone();
        let opening = READY * 3;
        let (_, cx) = cx.add_window_view(|_, _| Opens {
            motion: crate::LoopMotion::once(opening, since, |at| crate::LoopPose {
                opacity: at,
                ..Default::default()
            }),
            drawn: into,
        });
        cx.run_until_parked();
        drawn.set(0);
        cx.executor().advance_clock(READY * 2);
        cx.run_until_parked();
        assert_eq!(drawn.get(), 0, "it opens yet");
        cx.executor().advance_clock(READY * 2);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        cx.executor().advance_clock(READY);
        cx.run_until_parked();
        assert_eq!(drawn.get(), 1, "it has opened");
    }

    #[gpui::test]
    fn what_comes_as_something_moves_once_runs_as_that_ends_and_the_rest_after_it(
        cx: &mut TestAppContext,
    ) {
        struct Opens(crate::LoopMotion);
        impl Render for Opens {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let motion = self.0.clone();
                crate::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        window.paint_moving(&motion, bounds, bounds.center(), |window| {
                            window.paint_quad(crate::fill(bounds, rgb(0x00ff00)));
                        });
                    },
                )
                .size(px(20.))
            }
        }
        let since = cx.executor().now();
        let ms = Duration::from_millis;
        let (_, cx) = cx.add_window_view(|_, _| {
            Opens(crate::LoopMotion::once(ms(200), since, |at| {
                crate::LoopPose {
                    opacity: at,
                    ..Default::default()
                }
            }))
        });
        cx.run_until_parked();
        cx.executor().advance_clock(ms(100));
        let ran = Rc::<Cell<bool>>::default();
        let asks = |cx: &mut VisualTestContext| {
            let ran = ran.clone();
            cx.update(|window, cx| window.once_moved(cx, move |_, _| ran.set(true)))
        };
        assert!(asks(cx));
        cx.executor().advance_clock(ms(70));
        cx.run_until_parked();
        let still = Rc::<Cell<bool>>::default();
        let told = still.clone();
        cx.update(|window, cx| window.once_still(cx, move |_, _| told.set(true)));
        cx.executor().advance_clock(ms(20));
        cx.run_until_parked();
        assert!(!ran.get(), "it moves yet");
        assert!(!crate::executor::waits_to_show());
        cx.executor().advance_clock(ms(20));
        cx.run_until_parked();
        assert!(ran.take(), "it is over");
        assert!(
            crate::executor::waits_to_show(),
            "what it starts begins as it shows"
        );
        assert!(!asks(cx), "nothing moves");
        cx.executor().advance_clock(RESTS);
        cx.run_until_parked();
        assert!(!still.get(), "what came may move yet");
        cx.executor().advance_clock(RESTS);
        cx.run_until_parked();
        assert!(still.get());
        cx.executor().advance_clock(ms(500));
        cx.run_until_parked();
        assert!(!ran.get());
    }

    /// Nor in the midst of what a view moves itself, asking for each next frame: but one that never ends isn't waited out.
    #[gpui::test]
    fn what_waits_for_nothing_to_move_waits_for_a_view_that_moves(cx: &mut TestAppContext) {
        struct Moves(Duration, Rc<Cell<usize>>, Instant);
        impl Render for Moves {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let now = cx.background_executor().clock_now();
                if now.saturating_duration_since(self.2) < self.0 {
                    window.request_animation_frame();
                }
                let drawn = self.1.clone();
                div()
                    .size_full()
                    .child(kept("list", (), move |_, _: &mut App| {
                        drawn.set(drawn.get() + 1);
                        let rows = (0..40).map(|_| div().flex_none().h(px(30.)).child("row"));
                        let list = div().id("scrolls").size_full().overflow_y_scroll();
                        list.slides().flex().flex_col().children(rows)
                    }))
            }
        }
        for (moves, waits) in [
            (READY * 2, READY * 2),
            (Duration::from_secs(60), READY + FOR_EVER - RESTS * 2),
        ] {
            let drawn = Rc::<Cell<usize>>::default();
            let (into, since) = (drawn.clone(), cx.executor().now());
            let still = Rc::<Cell<bool>>::default();
            let (_, cx) = cx.add_window_view(|_, _| Moves(moves, into, since));
            cx.run_until_parked();
            let told = still.clone();
            cx.update(|window, cx| window.once_still(cx, move |_, _| told.set(true)));
            drawn.set(0);
            let frame = Duration::from_millis(16);
            let on = |by: Duration, cx: &mut VisualTestContext| {
                for _ in 0..by.as_millis() / frame.as_millis() {
                    cx.executor().advance_clock(frame);
                    cx.run_until_parked();
                    cx.update(|window, cx| {
                        window.simulate_next_frame(cx);
                        window.draw(cx).clear(cx);
                    });
                }
            };
            on(waits - RESTS, cx);
            assert_eq!((drawn.get(), still.get()), (0, false), "it moves yet");
            on(RESTS * 6, cx);
            assert_eq!((drawn.get(), still.get()), (1, true), "it rests");
        }
    }

    /// The round corners around a box that scrolls stay where they are as what it holds goes, and cut what comes to them.
    #[gpui::test]
    fn what_a_box_holds_goes_under_the_round_corners_around_it(cx: &mut TestAppContext) {
        for scale in [1., 1.25, 2.] {
            let (view, cx) = lane(true, false, scale, cx);
            view.update(cx, |lane, cx| {
                lane.round = true;
                cx.notify();
            });
            cx.run_until_parked();
            cx.executor().advance_clock(READY);
            cx.run_until_parked();
            view.read_with(cx, |lane, _| (lane.drawn.take(), lane.cards.take()));
            for step in 0..40 {
                let by = if step < 25 { -47.3 } else { 60.1 };
                let (lane, cards) = wheel(&view, by, cx);
                assert!(
                    lane == 0 && cards <= 2,
                    "step {step} at {scale}: {lane}, {cards}"
                );
                let corners = cx.update(|window, _| {
                    let quads = &window.rendered_frame.scene.quads;
                    let round = quads.iter().map(|quad| quad.rounding.bounds);
                    round
                        .filter(|bounds| !bounds.is_empty())
                        .collect::<Vec<_>>()
                });
                let dialog = Bounds::new(Point::default(), size(px(200.), px(300.))).scale(scale);
                assert!(!corners.is_empty(), "step {step} at {scale}");
                assert!(corners.iter().all(|one| *one == dialog), "{corners:?}");
                let stale = cx.update(|window, cx| window.stale_in_frame(cx));
                assert_eq!(stale, None, "step {step} at {scale}");
                view.read_with(cx, |lane, _| {
                    lane.drawn.set(0);
                    lane.cards.borrow_mut().clear();
                });
            }
        }
    }

    /// Moved by its layout as another lane folds, a lane drawn ahead of its scroll draws the cards that show alone; and one
    /// that a scroll then brings into sight is as it would be drawn there.
    #[gpui::test]
    fn what_a_box_holds_out_of_sight_is_not_drawn_as_the_box_is_moved(cx: &mut TestAppContext) {
        for round in [false, true] {
            let (view, cx) = lane(true, false, 2., cx);
            if round {
                view.update(cx, |lane, cx| {
                    lane.round = true;
                    cx.notify();
                });
                cx.run_until_parked();
                cx.executor().advance_clock(READY);
                cx.run_until_parked();
            }
            for aside in [10., 25., 40.] {
                view.update(cx, |lane, cx| {
                    lane.cards.borrow_mut().clear();
                    lane.aside = aside;
                    cx.notify();
                });
                cx.run_until_parked();
                let cards = view.read_with(cx, |lane, _| lane.cards.take()).len();
                assert!(cards < 10, "{cards} cards, moved by {aside}");
            }
            for step in 0..6 {
                let (_, cards) = wheel(&view, -130., cx);
                assert!(cards <= 2, "step {step}: {cards}");
                let stale = cx.update(|window, cx| window.stale_in_frame(cx));
                assert_eq!(stale, None, "step {step}");
                view.read_with(cx, |lane, _| lane.cards.borrow_mut().clear());
            }
            cx.executor().advance_clock(Duration::from_secs(2));
            cx.run_until_parked();
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        }
    }

    /// A list as wide as it was in the middle of a window that is sized: its rows go with it as they are, and are drawn where
    /// they are once that rests.
    #[gpui::test]
    fn what_goes_along_as_the_window_is_sized_is_moved_as_it_is(cx: &mut TestAppContext) {
        struct Middle(Rc<Cell<usize>>);
        impl Render for Middle {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let drawn = self.0.clone();
                let list = kept("list", (), move |_, _: &mut App| {
                    let rows = (0..20usize).map(|at| {
                        let drawn = drawn.clone();
                        kept(("row", at), (), move |_, _: &mut App| {
                            let drawn = drawn.clone();
                            let row = div().id("inside").h(px(30.)).w_full().bg(rgb(0x00ff00));
                            (row.flex_none().on_click(|_, _, _| {}).child("row"))
                                .child(says_drawn(move || drawn.set(drawn.get() + 1)))
                        })
                    });
                    let list = div().id("list").w(px(100.)).h(px(200.));
                    let list = list.overflow_y_scroll().slides();
                    list.flex().flex_col().children(rows)
                });
                // In a box with round corners, which aren't near the rows that show in its middle.
                let holds = div()
                    .overflow_hidden()
                    .rounded(px(8.))
                    .py(px(80.))
                    .child(list);
                div().size_full().flex().justify_center().child(holds)
            }
        }
        let drawn = Rc::<Cell<usize>>::default();
        let into = drawn.clone();
        let (_, cx) = cx.add_window_view(|_, _| Middle(into));
        let rests = |cx: &mut VisualTestContext| {
            for _ in 0..10 {
                cx.executor().advance_clock(READY);
                cx.run_until_parked();
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                    window.draw(cx).clear(cx);
                });
            }
        };
        let row = |cx: &mut VisualTestContext| {
            let green: crate::Hsla = rgb(0x00ff00).into();
            cx.update(|window, _| {
                let quads = window.painted_quads();
                let mut rows = quads.iter().filter(|quad| {
                    (quad.background.as_solid()).is_some_and(|ink| ink.h == green.h && ink.s > 0.9)
                });
                rows.next().map(|quad| quad.bounds.origin.x.0)
            })
        };
        cx.simulate_resize(size(px(300.), px(400.)));
        rests(cx);
        let scale = cx.update(|window, _| window.scale_factor());
        assert_eq!(row(cx), Some(100. * scale));
        drawn.set(0);
        for wide in [310., 320., 330.] {
            cx.simulate_resize(size(px(wide), px(400.)));
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert_eq!(row(cx), Some((wide - 100.) / 2. * scale));
        }
        // But for the one a round corner comes near, in each of the three.
        assert_eq!(drawn.get(), 3, "the rest are only moved");
        rests(cx);
        assert!(drawn.get() > 0, "drawn where they are, at rest");
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        assert_eq!(row(cx), Some(115. * scale));
    }

    /// A list that scrolls, down the left of a window with round corners, sized in its width and then in its height: a row is drawn
    /// again for no corner but one that comes near it, and for that one no longer than it is near.
    #[gpui::test]
    fn a_corner_that_goes_by_far_from_a_part_draws_none_of_it(cx: &mut TestAppContext) {
        struct Aside(Rc<Cell<usize>>);
        impl Render for Aside {
            fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let drawn = self.0.clone();
                let page = kept("page", window.viewport_size(), move |_, _: &mut App| {
                    let rows = (0..40usize).map(|at| {
                        let drawn = drawn.clone();
                        kept(("row", at), (), move |_, _: &mut App| {
                            let drawn = drawn.clone();
                            let row = div().id("inside").h(px(30.)).w_full().bg(rgb(0x00ff00));
                            (row.flex_none().on_click(|_, _, _| {}).child("row"))
                                .child(says_drawn(move || drawn.set(drawn.get() + 1)))
                        })
                    });
                    let list = div().id("list").w(px(100.)).h_full().overflow_y_scroll();
                    let list = list.slides().flex().flex_col().children(rows);
                    div()
                        .size_full()
                        .overflow_hidden()
                        .rounded(px(8.))
                        .child(list)
                });
                div().size_full().child(page)
            }
        }
        let drawn = Rc::<Cell<usize>>::default();
        let into = drawn.clone();
        let (_, cx) = cx.add_window_view(|_, _| Aside(into));
        let sized = |wide: f32, tall: f32, cx: &mut VisualTestContext| {
            cx.simulate_resize(size(px(wide), px(tall)));
            cx.update(|window, cx| window.draw(cx).clear(cx));
            drawn.take()
        };
        sized(300., 400., cx);
        for _ in 0..10 {
            cx.executor().advance_clock(READY);
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        drawn.take();
        let some: Vec<_> = (1..20)
            .map(|wide| sized(300. + wide as f32, 400., cx))
            .collect();
        assert!(some.iter().all(|some| *some == 0), "wider: {some:?}");
        // Each of these is near five or six of them, and has passed one.
        let some: Vec<_> = (1..20)
            .map(|taller| sized(319., 400. + 30. * taller as f32, cx))
            .collect();
        assert!(some.iter().all(|some| *some <= 12), "taller: {some:?}");
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// Sized a step at a time, a part is built at the first, and drawn of the same elements at the rest: what was laid out for
    /// one width is for the next, what is pressed hears it, and a part in it that changes is built alone. At rest it is built
    /// once more, and then no more.
    #[gpui::test]
    fn a_part_that_is_sized_is_built_once_for_all_its_steps(cx: &mut TestAppContext) {
        struct Sized {
            wide: f32,
            built: Rc<Cell<usize>>,
            pressed: Rc<Cell<usize>>,
            given: bool,
        }
        impl Render for Sized {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (built, pressed, given) =
                    (self.built.clone(), self.pressed.clone(), self.given);
                let part = kept("part", (), move |_, _: &mut App| {
                    built.set(built.get() + 1);
                    let pressed = pressed.clone();
                    let words = "as many words as take two lines or three, by how wide it is";
                    // One that gives away what it was made with as it is drawn can't be drawn of it again.
                    let gives = crate::canvas(|_, _, _| (), |_, (), _, _| {});
                    div()
                        .id("inside")
                        .w_full()
                        .bg(rgb(0x00ff00))
                        .on_click(move |_, _, _| pressed.set(pressed.get() + 1))
                        .tooltip(|_, cx| cx.new(|_| crate::EmptyView).into())
                        .child(words)
                        .child(div().w_1_2().h(px(20.)).bg(rgb(0xff0000)))
                        .child(kept("in it", (), |_, _: &mut App| {
                            div().w_full().h(px(10.)).bg(rgb(0x0000ff)).child("in it")
                        }))
                        .when(given, |part| part.child(gives.size(px(4.))))
                });
                div().child(div().w(px(self.wide)).child(part))
            }
        }
        for given in [false, true] {
            let (built, pressed) = (Rc::<Cell<usize>>::default(), Rc::<Cell<usize>>::default());
            let (view, cx) = cx.add_window_view(|_, _| Sized {
                wide: 400.,
                built: built.clone(),
                pressed: pressed.clone(),
                given,
            });
            let draws = |wide: f32, cx: &mut VisualTestContext| {
                view.update(cx, |view, cx| {
                    view.wide = wide;
                    cx.notify();
                });
                cx.update(|window, cx| window.draw(cx).clear(cx));
            };
            cx.update(|window, cx| window.draw(cx).clear(cx));
            built.set(0);
            for wide in [390., 380., 300., 160., 150., 320.] {
                draws(wide, cx);
                // Nothing of it is as it was at another width.
                let (drawn, frame) = (built.get(), cx.update(|window, _| window.seen()));
                let whole = cx.update(|window, cx| {
                    window.refresh_whole();
                    window.draw(cx).clear(cx);
                    window.seen()
                });
                let again = || cx.update(|window, _| window.seen());
                assert_eq!(frame.differs(&whole, again), None, "at {wide}");
                // The frame drawn whole built it again: the next step is a first one.
                built.set(drawn);
                draws(wide - 1., cx);
            }
            built.set(0);
            for step in 0..10 {
                draws(300. - step as f32, cx);
            }
            // The step before was one already, so none of them builds it, but where it can't be drawn again.
            assert_eq!(built.get(), if given { 10 } else { 0 });
            cx.simulate_click(point(px(200.), px(5.)), Modifiers::default());
            assert_eq!(pressed.get(), 1, "what is pressed hears it once");
            // Pressed, it was built for that.
            for wide in [280., 270., 260.] {
                draws(wide, cx);
            }
            let rests = |cx: &mut VisualTestContext| {
                for _ in 0..5 {
                    cx.executor().advance_clock(RESTS);
                    cx.run_until_parked();
                    cx.update(|window, cx| {
                        window.simulate_next_frame(cx);
                        window.draw(cx).clear(cx);
                    });
                }
            };
            built.set(0);
            rests(cx);
            assert_eq!(built.get(), usize::from(!given), "built once as it rests");
            rests(cx);
            assert_eq!(built.get(), usize::from(!given), "and then no more");
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        }
    }

    /// One in it that changes as it is sized is built alone, in its place in what is drawn again around it.
    #[gpui::test]
    fn a_part_that_is_sized_has_one_in_it_that_changes_built_alone(cx: &mut TestAppContext) {
        struct Sized {
            wide: f32,
            said: Entity<usize>,
            built: Rc<RefCell<Vec<&'static str>>>,
        }
        impl Render for Sized {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (said, built) = (self.said.clone(), self.built.clone());
                let part = kept("part", (), move |_, _: &mut App| {
                    built.borrow_mut().push("part");
                    let (said, built) = (said.clone(), built.clone());
                    let inside = kept("in it", (), move |_, cx: &mut App| {
                        built.borrow_mut().push("in it");
                        let words =
                            format!("said {} times, which takes a line or two", said.read(cx));
                        div().w_full().bg(rgb(0x0000ff)).child(words)
                    });
                    (div().w_full().bg(rgb(0x00ff00)).child("above"))
                        .child(inside)
                        .child(div().h(px(10.)).w_1_2().bg(rgb(0xff0000)))
                });
                div().child(div().w(px(self.wide)).child(part))
            }
        }
        let built = Rc::<RefCell<Vec<_>>>::default();
        let into = built.clone();
        let (view, cx) = cx.add_window_view(|_, cx| Sized {
            wide: 400.,
            said: cx.new(|_| 0),
            built: into,
        });
        for step in 0..40 {
            built.borrow_mut().clear();
            view.update(cx, |view, cx| {
                view.wide -= 6.;
                view.said.update(cx, |said, cx| {
                    *said += 1;
                    cx.notify();
                });
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            if step % 4 != 0 {
                assert_eq!(*built.borrow(), ["in it"], "step {step}");
            }
            if step % 4 == 3 {
                let stale = cx.update(|window, cx| window.stale_in_frame(cx));
                assert_eq!(stale, None, "step {step}");
            }
        }
    }

    /// The same as it is made less wide too: a card that wasn't drawn as wide as it is by then is, before a scroll shows it.
    #[gpui::test]
    fn what_a_box_holds_out_of_sight_is_not_drawn_as_the_box_is_sized(cx: &mut TestAppContext) {
        let (view, cx) = lane(true, false, 2., cx);
        for less in [10., 25., 40.] {
            view.update(cx, |lane, cx| {
                lane.cards.borrow_mut().clear();
                lane.less = less;
                cx.notify();
            });
            cx.run_until_parked();
            let cards = view.read_with(cx, |lane, _| lane.cards.take()).len();
            assert!(cards < 10, "{cards} cards, {less} less wide");
        }
        for step in 0..8 {
            wheel(&view, -130., cx);
            // Each that shows is as wide as the lane has it.
            let wide = cx.update(|window, _| {
                let quads = window.rendered_frame.scene.quads.iter();
                let shown = quads.filter(|quad| {
                    !quad.bounds.intersect(&quad.content_mask.bounds).is_empty()
                        && quad.bounds.size.height.0 < 200.
                });
                let wide = shown.map(|quad| quad.bounds.size.width.0);
                wide.filter(|wide| *wide > 100.).collect::<Vec<_>>()
            });
            assert!(
                wide.len() > 3 && wide.iter().all(|wide| *wide == 254.),
                "step {step}: {wide:?}"
            );
        }
        cx.executor().advance_clock(Duration::from_secs(3));
        cx.run_until_parked();
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// The pointer moves as the wheel turns, as a hand's does: the lane isn't drawn for it, what it is over is lit, and what
    /// hears it is told once the scroll rests, or before a press is.
    #[gpui::test]
    fn a_pointer_that_moves_as_a_box_scrolls_draws_none_of_it(cx: &mut TestAppContext) {
        let (view, cx) = lane(true, false, 2., cx);
        let to = |step: usize| point(px(100.), px(150. + step as f32));
        let moved = |cx: &mut VisualTestContext| view.read_with(cx, |lane, _| lane.moved.take());
        wheel(&view, -40., cx);
        moved(cx);
        for step in 0..20 {
            cx.simulate_mouse_move(to(step), None, Modifiers::none());
            let (lane, cards) = wheel(&view, -40., cx);
            assert!(lane == 0 && cards <= 2, "step {step}: {lane}, {cards}");
            assert_eq!(moved(cx), []);
        }
        cx.executor().advance_clock(RESTS * 2);
        cx.run_until_parked();
        assert_eq!(moved(cx), [to(19)]);
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        // Pressed, it has come there first.
        wheel(&view, -40., cx);
        cx.simulate_mouse_move(to(30), None, Modifiers::none());
        cx.simulate_mouse_down(to(30), crate::MouseButton::Left, Modifiers::none());
        assert_eq!(moved(cx), [to(30)]);
    }

    /// Fast, what goes by isn't lit: the card that was goes out, and then none is drawn for a frame. Slow, or at rest, the one
    /// the pointer is over is.
    #[gpui::test]
    fn what_goes_by_fast_is_not_lit_and_is_as_it_slows(cx: &mut TestAppContext) {
        let (view, cx) = lane(true, false, 2., cx);
        let at = point(px(100.), px(150.));
        cx.simulate_mouse_move(at, None, Modifiers::none());
        let mut went = 0.;
        let mut turn = |by: f32, cx: &mut VisualTestContext| {
            cx.executor().advance_clock(Duration::from_millis(8));
            went += by;
            // What it brings under the pointer, or takes from it, is the next frame's to draw.
            let now = wheel(&view, -by, cx).1;
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
            now + view.read_with(cx, |lane, _| lane.cards.borrow_mut().drain(..).count())
        };
        // One px in 8 ms: each card is lit as it comes.
        let slow: usize = (0..70).map(|_| turn(1., cx)).sum();
        assert!((2..=6).contains(&slow), "{slow}");
        // 1,500 px a second.
        let out: usize = (0..3).map(|_| turn(12., cx)).sum();
        assert!((1..=2).contains(&out), "it went out: {out}");
        let fast: usize = (0..40).map(|_| turn(12., cx)).sum();
        assert_eq!(fast, 0);
        let again: usize = (0..4).map(|_| turn(1., cx)).sum();
        assert_eq!(again, 1, "it slowed");
        (0..10).for_each(|_| _ = turn(12., cx));
        cx.executor().advance_clock(RESTS * 2);
        cx.run_until_parked();
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        let under = ((went + 150.) / CARD) as usize;
        cx.simulate_click(at, Modifiers::none());
        let pressed = view.read_with(cx, |lane, _| lane.pressed.borrow().last().copied());
        assert_eq!(pressed, Some(under));
    }

    #[gpui::test]
    fn a_click_lands_on_what_a_scroll_brought_under_it(cx: &mut TestAppContext) {
        let (view, cx) = lane(true, false, 2., cx);
        for step in 1..20 {
            wheel(&view, -100., cx);
            let at = point(px(100.), px(150.));
            cx.simulate_click(at, Modifiers::none());
            let under = ((100 * step + 150) as f32 / CARD) as usize;
            let pressed = view.read_with(cx, |lane, _| lane.pressed.borrow().last().copied());
            assert_eq!(pressed, Some(under), "step {step}");
        }
    }

    /// Further than it was drawn ahead, all of it is drawn again where it is by then.
    #[gpui::test]
    fn a_box_scrolled_past_what_was_drawn_of_it_is_drawn_there(cx: &mut TestAppContext) {
        let (view, cx) = lane(true, false, 1., cx);
        let drawn: usize = (0..25).map(|_| wheel(&view, -180., cx).0).sum();
        assert_eq!(drawn, 2, "4,500 px, 2,000 at a time");
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// And of what it holds, what was drawn and is to be again is moved there as it is, in the one frame.
    #[gpui::test]
    fn what_a_box_scrolled_past_holds_yet_is_moved_as_it_is(cx: &mut TestAppContext) {
        struct Long(Rc<Cell<usize>>);
        impl Render for Long {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let drawn = self.0.clone();
                kept("list", (), move |_, _: &mut App| {
                    let rows = (0..400usize).map(|at| {
                        let drawn = drawn.clone();
                        kept(("row", at), (), move |_, _: &mut App| {
                            let drawn = drawn.clone();
                            let row = div().id("inside").flex_none().h(px(20.)).w_full();
                            (row.bg(rgb(0x00ff00)).child("row"))
                                .on_click(|_, _, _| {})
                                .child(says_drawn(move || drawn.set(drawn.get() + 1)))
                        })
                    });
                    let list = div().id("scrolls").w(px(200.)).h(px(300.));
                    (list.overflow_y_scroll().slides().flex().flex_col()).children(rows)
                })
            }
        }
        let drawn = Rc::<Cell<usize>>::default();
        let into = drawn.clone();
        let (_, cx) = cx.add_window_view(|_, _| Long(into));
        cx.simulate_resize(size(px(300.), px(400.)));
        for _ in 0..3 {
            cx.executor().advance_clock(READY);
            cx.run_until_parked();
        }
        let turn = |by: f32, cx: &mut VisualTestContext| {
            drawn.set(0);
            cx.simulate_event(crate::ScrollEvent {
                position: point(px(100.), px(150.)),
                delta: crate::ScrollDelta::Pixels(point(px(0.), px(by))),
                ..Default::default()
            });
            drawn.get()
        };
        let mut past = 0;
        for step in 0..30 {
            let rows = turn(-170., cx);
            // Of some 215 rows drawn then, those 2,000 px on are new: the 15 that showed before aren't.
            if rows > 20 {
                past += 1;
                assert!(rows < 120, "step {step}: {rows} rows");
            }
        }
        assert_eq!(past, 2, "5,100 px, 2,000 at a time");
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        cx.executor().advance_clock(RESTS * 2);
        cx.run_until_parked();
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    #[gpui::test]
    fn a_click_lands_on_what_is_shown_however_the_row_came_there(cx: &mut TestAppContext) {
        let (rows, cx) = travels(cx, 1.);
        scrolls(&rows, cx, 4.);
        for step in 1..40 {
            let at = 4. + 52. * step as f32;
            scrolls(&rows, cx, at);
            // Under the pointer: 20 above the box, and 95 down it.
            let pointer = point(px(100.), px(115.));
            let down = (at + 95.) / BUTTON;
            let (row, button) = (down as usize / TALL, down as usize % TALL);
            cx.simulate_click(pointer, Modifiers::default());
            let pressed = rows.read_with(cx, |rows, _| rows.pressed.borrow_mut().pop());
            let (pressed, stood) = pressed.map_or((None, Point::default()), |(row, at, stood)| {
                (Some((row, at)), stood)
            });
            assert_eq!(pressed, Some((row, button)), "scrolled {at}");
            // Inside its border, which the focus widens.
            let border = f32::from(stood.y) - (20. + down.floor() * BUTTON - at);
            assert!((1. ..=4.).contains(&border), "it stood {border} off");
            rows.read_with(cx, |rows, _| rows.drawn.borrow_mut().clear());
        }
    }

    #[gpui::test]
    fn what_travels_shows_the_pointer_over_what_comes_under_it(cx: &mut TestAppContext) {
        let (rows, cx) = travels(cx, 1.);
        cx.simulate_mouse_move(point(px(100.), px(115.)), None, Modifiers::default());
        scrolls(&rows, cx, 4.);
        for step in 1..20 {
            // From one button to the next, and along one.
            scrolls(&rows, cx, 4. + 24. * step as f32);
            nothing_stale(&rows, cx, &format!("step {step}"));
        }
    }

    #[gpui::test]
    fn what_travelled_is_drawn_where_it_is_once_it_rests(cx: &mut TestAppContext) {
        let (rows, cx) = travels(cx, 1.);
        scrolls(&rows, cx, 4.);
        assert!(scrolls(&rows, cx, 44.).is_empty());
        cx.executor().advance_clock(Duration::from_millis(40));
        assert!(scrolls(&rows, cx, 84.).is_empty());
        let drawn = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                if window.invalidator.is_dirty() {
                    window.draw(cx).clear(cx);
                }
            });
            rows.read_with(cx, |rows, _| std::mem::take(&mut *rows.drawn.borrow_mut()))
        };
        cx.executor().advance_clock(Duration::from_millis(50));
        assert!(drawn(cx).is_empty(), "it moved a moment ago");
        cx.executor().advance_clock(Duration::from_millis(85));
        // No more in a frame than it can hold.
        assert_eq!(drawn(cx), [0, 1]);
        cx.executor().advance_clock(Duration::from_millis(16));
        assert_eq!(drawn(cx), [2]);
        cx.executor().advance_clock(Duration::from_millis(1000));
        assert!(drawn(cx).is_empty(), "and once");
        nothing_stale(&rows, cx, "at rest");
    }

    #[gpui::test]
    fn what_cannot_be_put_elsewhere_is_drawn_there(cx: &mut TestAppContext) {
        let (rows, cx) = travels(cx, 1.);
        scrolls(&rows, cx, 4.);
        assert!(scrolls(&rows, cx, 44.).is_empty());
        // Between the pixels.
        assert_eq!(scrolls(&rows, cx, 64.5), [0, 1, 2]);
        nothing_stale(&rows, cx, "between pixels");
        // While a button is down, what it holds may go by where things are.
        scrolls(&rows, cx, 84.5);
        assert!(scrolls(&rows, cx, 104.5).is_empty());
        cx.simulate_mouse_down(
            point(px(100.), px(115.)),
            crate::MouseButton::Left,
            Modifiers::default(),
        );
        scrolls(&rows, cx, 124.5);
        assert_eq!(scrolls(&rows, cx, 144.5), [0, 1, 2]);
        cx.simulate_mouse_up(
            point(px(100.), px(115.)),
            crate::MouseButton::Left,
            Modifiers::default(),
        );
        // What it put over the window goes with it.
        rows.update(cx, |rows, _| rows.popped = true);
        scrolls(&rows, cx, 164.5);
        assert_eq!(scrolls(&rows, cx, 184.5), [0, 1, 2]);
        nothing_stale(&rows, cx, "with something over the window");
        rows.update(cx, |rows, _| (rows.popped, rows.stands) = (false, true));
        scrolls(&rows, cx, 204.5);
        assert_eq!(scrolls(&rows, cx, 224.5), [0], "it says it stands there");
    }

    #[gpui::test]
    fn a_part_in_what_travels_is_drawn_alone_there_whenever_it_changes(cx: &mut TestAppContext) {
        for scale in [1., 1.25] {
            let (rows, cx) = travels(cx, scale);
            let counted = rows.read_with(cx, |rows, _| rows.counted.clone());
            let count = |cx: &mut VisualTestContext| {
                counted.update(cx, |count, cx| {
                    *count += 1;
                    cx.notify();
                })
            };
            scrolls(&rows, cx, 4.);
            assert!(scrolls(&rows, cx, 24.).is_empty());
            // Where it was put, with nothing else moving.
            count(cx);
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let drawn = rows.read_with(cx, |rows, _| rows.drawn.borrow().clone());
            assert!(drawn.is_empty(), "the row stays: {drawn:?}");
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            // As it moves, and as it moves on.
            scrolls(&rows, cx, 28.);
            for step in 0..20 {
                if step % 3 == 0 {
                    count(cx);
                }
                let drawn = scrolls(&rows, cx, 32. + 8. * step as f32);
                assert!(
                    drawn.is_empty(),
                    "the row is put there around it: {drawn:?}"
                );
                if step % 4 == 0 {
                    nothing_stale(&rows, cx, &format!("step {step}, {scale}"));
                }
            }
            // And as the pointer comes over it.
            let (scrolled, above) = rows.read_with(cx, |rows, _| (rows.scrolled, rows.above));
            let at = point(px(154.), above + px(136.) - scrolled);
            cx.simulate_mouse_move(at, None, Modifiers::default());
            nothing_stale(&rows, cx, "pointed at");
        }
    }

    /// A tall row that is drawn again now and then as it scrolls, as one an agent works in, and the parts in it, each one that
    /// travels too: how often each was drawn.
    struct Tall {
        scrolled: Pixels,
        again: usize,
        drawn: Rc<RefCell<Vec<usize>>>,
    }

    impl Render for Tall {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let drawn = self.drawn.clone();
            let row = kept("row", self.again, move |_, _| {
                let parts = (0..60).map(|at| {
                    let drawn = drawn.clone();
                    let part = kept(("part", at), (), move |_, _| {
                        drawn.borrow_mut().push(at);
                        div()
                            .h(px(100.))
                            .w_full()
                            .bg(rgb(0x000500 * at as u32))
                            .child("words")
                    });
                    part.travels(true)
                });
                div().w_full().children(parts)
            });
            div().size_full().relative().overflow_hidden().child(
                div()
                    .absolute()
                    .top(-self.scrolled)
                    .left_0()
                    .w_full()
                    .child(row.travels(true)),
            )
        }
    }

    #[gpui::test]
    fn what_is_far_from_sight_in_a_row_drawn_again_as_it_scrolls_goes_along(
        cx: &mut TestAppContext,
    ) {
        let (rows, cx) = cx.add_window_view(|_, _| Tall {
            scrolled: px(2_000.),
            again: 0,
            drawn: Rc::default(),
        });
        cx.simulate_resize(size(px(200.), px(300.)));
        cx.run_until_parked();
        let drawn = rows.read_with(cx, |rows, _| rows.drawn.clone());
        let scrolls = |step: usize, cx: &mut VisualTestContext| {
            rows.update(cx, |rows, cx| {
                rows.scrolled = px(2_000. + 8. * step as f32);
                rows.again = step / 3;
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        (1..7).for_each(|step| scrolls(step, cx));
        drawn.borrow_mut().clear();
        (7..67).for_each(|step| scrolls(step, cx));
        // A part is drawn as it comes to the end of what is drawn ahead of what shows, and no other in the 20 times.
        let times = drawn.borrow().len();
        assert!(
            times <= 2 * 480 / 100,
            "{times} drawn: {:?}",
            drawn.borrow()
        );
        assert!(drawn.borrow().iter().all(|at| (10..40).contains(at)));
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// The row isn't drawn ahead of what shows as it starts to move, and each part in it is then, itself; by the next the row is,
    /// and as it is left off, for a row that is new, no more.
    #[gpui::test]
    fn what_is_in_a_row_goes_along_as_that_comes_to_be_drawn_ahead(cx: &mut TestAppContext) {
        let (rows, cx) = cx.add_window_view(|_, _| Tall {
            scrolled: px(2_000.),
            again: 0,
            drawn: Rc::default(),
        });
        cx.simulate_resize(size(px(200.), px(300.)));
        cx.run_until_parked();
        let drawn = rows.read_with(cx, |rows, _| rows.drawn.clone());
        let mut again = 0;
        for flick in 0..3 {
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            drawn.borrow_mut().clear();
            let mut each = Vec::new();
            for step in 1..=12 {
                again += 1;
                cx.executor().advance_clock(Duration::from_millis(8));
                rows.update(cx, |rows, cx| {
                    rows.scrolled += px(8.);
                    rows.again = again;
                    cx.notify();
                });
                cx.update(|window, cx| window.draw(cx).clear(cx));
                each.push(drawn.borrow_mut().drain(..).count());
                if step % 5 == 0 {
                    assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
                    drawn.borrow_mut().clear();
                }
            }
            // The first has them drawn ahead, and the others what comes to the end of that.
            assert!(
                each[1..].iter().sum::<usize>() <= 8,
                "flick {flick}: {each:?}"
            );
        }
    }

    #[gpui::test]
    fn the_focus_goes_with_what_travels(cx: &mut TestAppContext) {
        let (rows, cx) = travels(cx, 1.);
        let focus = rows.read_with(cx, |rows, _| rows.focus.clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.simulate_keystrokes("a");
        scrolls(&rows, cx, 4.);
        for step in 1..12 {
            scrolls(&rows, cx, 4. + 20. * step as f32);
            assert!(cx.update(|window, _| focus.is_focused(window)));
            nothing_stale(&rows, cx, &format!("step {step}"));
        }
    }

    /// A part that draws a box as wide as what it is told says, as a test's words are painted by their size alone.
    struct Asks {
        focus: FocusHandle,
        reads: fn(&Window, &App) -> String,
    }

    impl Render for Asks {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let reads = self.reads;
            let part = kept("part", (), move |window, cx| {
                let said = reads(window, cx);
                let wide =
                    (said.bytes()).fold(7, |sum: u32, byte| (sum * 31 + u32::from(byte)) % 997);
                div().h(px(4.)).w(px(wide as f32)).bg(rgb(0xff00ff))
            });
            div()
                .size_full()
                .child(div().size_4().track_focus(&self.focus))
                .child(part)
        }
    }

    #[gpui::test]
    fn a_part_is_drawn_again_by_the_focus_the_keys_held_and_the_pointer_it_reads(
        cx: &mut TestAppContext,
    ) {
        let reads: [fn(&Window, &App) -> String; 3] = [
            |window, cx| format!("{}", window.focused(cx).is_some()),
            |window, _| format!("{:?}", window.modifiers()),
            |window, _| format!("{:?}", window.mouse_position()),
        ];
        for reads in reads {
            let (view, cx) = cx.add_window_view(|_, cx| Asks {
                focus: cx.focus_handle(),
                reads,
            });
            let draw = |cx: &mut VisualTestContext| {
                view.update(cx, |_, cx| cx.notify());
                cx.update(|window, cx| window.draw(cx).clear(cx));
                cx.update(|window, cx| window.stale_in_frame(cx))
            };
            for _ in 0..3 {
                assert_eq!(draw(cx), None);
            }
            let focus = view.read_with(cx, |view, _| view.focus.clone());
            cx.update(|window, cx| window.focus(&focus, cx));
            cx.simulate_mouse_move(point(px(40.), px(30.)), None, Modifiers::shift());
            cx.simulate_modifiers_change(Modifiers::shift());
            assert_eq!(draw(cx), None);
        }
    }

    #[gpui::test(iterations = 24)]
    fn whatever_changes_nothing_shown_is_stale(
        cx: &mut TestAppContext,
        mut rng: rand::rngs::StdRng,
    ) {
        use rand::Rng as _;
        let drawn: Rc<RefCell<Vec<usize>>> = Rc::default();
        let (all, cx) = branches(cx, drawn);
        let mut telling: Option<Entity<Branch>> = None;
        for step in 0..60 {
            let mut did = Vec::new();
            // A dialog opens over the page, or a field goes to an option; and is gone again a few frames later.
            if rng.random_range(0..5) == 0 {
                let (part, says) = match telling.take() {
                    Some(part) => (part, None),
                    None => {
                        let part = all[rng.random_range(0..all.len())].clone();
                        telling = Some(part.clone());
                        let modal = rng.random_range(0..2) == 0;
                        (part, Some(if modal { Says::Modal } else { Says::Option }))
                    }
                };
                part.update(cx, |part, cx| {
                    part.says = says;
                    cx.notify();
                });
            }
            if rng.random_range(0..12) == 0 {
                let to = point(
                    px(rng.random_range(0. ..300.)),
                    px(rng.random_range(0. ..1500.)),
                );
                cx.simulate_mouse_move(to, None, Modifiers::default());
            }
            // One, or a few in a frame.
            let changes: Vec<_> = (0..rng.random_range(1..4))
                .map(|_| {
                    (
                        all[rng.random_range(0..all.len())].clone(),
                        rng.random_range(1..12),
                    )
                })
                .collect();
            cx.update(|window, cx| {
                for (part, what) in changes {
                    part.update(cx, |part, cx| {
                        did.push((part.name, what));
                        match what {
                            1 => part.clips = !part.clips,
                            2 => part.fades = !part.fades,
                            3 => part.said = !part.said,
                            4 => {
                                part.words = match part.words.contains('\n') {
                                    true => "one line".into(),
                                    false => "two
lines"
                                        .into(),
                                }
                            }
                            5 => part.level = part.level.is_none().then_some(1),
                            6 => window.focus(&part.focus, cx),
                            7 => {
                                if let Some(first) = part.inside.pop() {
                                    part.inside.insert(0, first);
                                }
                            }
                            8 => {
                                if let Some((state, _)) = &part.rows {
                                    let down = state.logical_scroll_top().item_ix < 2;
                                    state.scroll_by(px(if down { 25. } else { -40. }));
                                }
                            }
                            _ => part.hue = (part.hue + 0.17) % 1.,
                        }
                        cx.notify();
                    });
                }
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let stale = cx.update(|window, cx| window.stale_in_frame(cx));
            let says = telling
                .as_ref()
                .map(|part| part.read_with(cx, |part, _| part.says));
            assert_eq!(stale, None, "after {step} steps, by {did:?}, {says:?}");
        }
    }

    /// A card on a page, and a button in it, each a part; and over the page what floats, or what lets the pointer through.
    struct Page {
        heard: Rc<RefCell<Vec<&'static str>>>,
        marked: Entity<usize>,
        over: Option<bool>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            fn hears(
                name: &'static str,
                heard: &Rc<RefCell<Vec<&'static str>>>,
            ) -> crate::Stateful<crate::Div> {
                let (pressed, over) = (heard.clone(), heard.clone());
                (div().id(name).pointer_box(false))
                    .on_click(move |_, _, _| pressed.borrow_mut().push(name))
                    .on_hover(move |is, _, _| {
                        if *is {
                            over.borrow_mut().push("over");
                            over.borrow_mut().push(name);
                        }
                    })
            }
            let (heard, marked) = (self.heard.clone(), self.marked.clone());
            let card = kept("card", (), move |_, _| {
                let (inside, marked) = (heard.clone(), marked.clone());
                let button = kept("button", (), move |_, cx| {
                    let marks = format!("{}", marked.read(cx));
                    hears("button", &inside).size(px(40.)).child(marks)
                });
                (hears("card", &heard).absolute().size(px(100.)))
                    .child(div().id("before").pointer_box(true).size(px(10.)))
                    .child(button)
            });
            let over = self.over.map(|floats| {
                (hears("over", &self.heard).absolute().size_full()).pointer_events(floats)
            });
            (hears("page", &self.heard).size_full())
                .child(div().child(card))
                .children(over)
        }
    }

    #[gpui::test]
    fn a_part_copied_or_drawn_alone_is_hit_with_what_it_stands_in_and_under_what_floats(
        cx: &mut TestAppContext,
    ) {
        let heard = Rc::<RefCell<Vec<_>>>::default();
        let told = heard.clone();
        let (page, cx) = cx.add_window_view(|_, cx| Page {
            heard: told,
            marked: cx.new(|_| 0),
            over: None,
        });
        cx.simulate_resize(size(px(200.), px(200.)));
        cx.run_until_parked();
        let marked = page.read_with(cx, |page, _| page.marked.clone());
        let pressed = |cx: &mut VisualTestContext| {
            cx.simulate_mouse_move(point(px(190.), px(190.)), None, Modifiers::none());
            heard.borrow_mut().clear();
            cx.simulate_mouse_move(point(px(20.), px(30.)), None, Modifiers::none());
            cx.simulate_click(point(px(20.), px(30.)), Modifiers::none());
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            mem::take(&mut *heard.borrow_mut())
        };
        let over = |over: Option<bool>, cx: &mut VisualTestContext| {
            page.update(cx, |page, cx| {
                page.over = over;
                cx.notify();
            });
            cx.run_until_parked();
        };
        let all = ["over", "button", "over", "card", "button", "card", "page"];
        for _ in 0..3 {
            // The button drawn alone, in the card copied around it in two stretches.
            marked.update(cx, |marked, cx| {
                *marked += 1;
                cx.notify();
            });
            cx.run_until_parked();
            let mut heard = pressed(cx);
            heard.sort_unstable();
            let mut all = all.to_vec();
            all.sort_unstable();
            assert_eq!(heard, all);
            over(Some(true), cx);
            assert_eq!(pressed(cx), ["over", "page"], "what floats alone hears it");
            over(Some(false), cx);
            let mut heard = pressed(cx);
            heard.sort_unstable();
            assert_eq!(heard, all, "what lets it through doesn't");
            over(None, cx);
        }
    }

    /// A list in a part, scrolled past its first rows.
    struct Listed(crate::ListState);

    impl Render for Listed {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let state = self.0.clone();
            let part = kept("list", (), move |_, _| {
                let row = |at, _: &mut Window, _: &mut App| {
                    (div().id(("row", at)).w_full().h(px(50.)))
                        .on_click(|_, _, _| {})
                        .into_any_element()
                };
                crate::list(state.clone(), row).w_full().h_full()
            });
            div().size_full().child(part)
        }
    }

    #[gpui::test]
    fn a_frame_after_one_read_whole_keeps_none_of_the_rows_drawn_out_of_sight_for_it(
        cx: &mut TestAppContext,
    ) {
        let state = crate::ListState::new(20, crate::ListAlignment::Top, px(100.));
        let listed = state.clone();
        let (_, cx) = cx.add_window_view(|_, _| Listed(listed));
        cx.simulate_resize(size(px(100.), px(100.)));
        state.scroll_to(crate::ListOffset {
            item_ix: 10,
            offset_in_item: px(20.),
        });
        let mut hit = |whole: bool| {
            cx.update(|window, cx| {
                window.keep_painted_text(whole);
                window.draw(cx).clear(cx);
                window.rendered_frame.hitboxes.len()
            })
        };
        let seen = hit(false);
        assert!(hit(true) > seen);
        assert_eq!(hit(false), seen);
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// A list of twenty rows whose window's accessibility tree something may ask for, as `reader` says who.
    fn asked_for(
        cx: &mut TestAppContext,
        reader: Option<crate::A11yReader>,
    ) -> (usize, &mut VisualTestContext) {
        let state = crate::ListState::new(20, crate::ListAlignment::Top, px(100.));
        let (_, cx) = cx.add_window_view(|_, _| Listed(state));
        cx.simulate_resize(size(px(100.), px(100.)));
        let seen = rows_drawn(cx);
        says(cx, reader);
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        (seen, cx)
    }

    /// Has the system say who reads the tree.
    fn says(cx: &mut VisualTestContext, reader: Option<crate::A11yReader>) {
        cx.update(|window, _| {
            let window = window.platform_window.as_test().unwrap();
            window.0.lock().a11y_reader = reader;
        });
    }

    fn rows_drawn(cx: &mut VisualTestContext) -> usize {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.rendered_frame.hitboxes.len()
        })
    }

    fn reader(whole: bool, quiet: u64) -> Option<crate::A11yReader> {
        let quiet = Duration::from_secs(quiet);
        Some(crate::A11yReader { whole, quiet })
    }

    #[gpui::test]
    fn a_program_that_asks_for_the_focus_has_no_row_out_of_sight_drawn(cx: &mut TestAppContext) {
        let (seen, cx) = asked_for(cx, reader(false, 0));
        assert_eq!(rows_drawn(cx), seen);
        cx.update(|window, _| {
            assert!(window.is_a11y_active(), "it is given the tree all the same");
            assert!(!window.is_read_whole());
            assert!(window.a11y.platform_has() > 0);
        });
        // A screen reader started since is noticed, and read by.
        says(cx, reader(true, 0));
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert!(rows_drawn(cx) > seen);
        // And stopped again.
        says(cx, reader(false, 0));
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(rows_drawn(cx), seen);
    }

    #[gpui::test]
    fn a_screen_reader_has_the_rows_out_of_sight_drawn_however_quiet_it_is(
        cx: &mut TestAppContext,
    ) {
        for who in [reader(true, 600), None] {
            let mut cx = cx.clone();
            let (seen, cx) = asked_for(&mut cx, who);
            assert!(rows_drawn(cx) > seen);
            cx.executor().advance_clock(Duration::from_secs(120));
            cx.run_until_parked();
            assert!(rows_drawn(cx) > seen);
            cx.update(|window, _| assert!(window.is_a11y_active()));
        }
    }

    #[gpui::test]
    fn a_tree_no_one_asks_for_any_more_is_let_go_of_until_the_next_does(cx: &mut TestAppContext) {
        let (seen, cx) = asked_for(cx, reader(false, 29));
        let let_go = |cx: &mut VisualTestContext| {
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            rows_drawn(cx);
            cx.update(|window, _| {
                let times = window
                    .platform_window
                    .as_test()
                    .unwrap()
                    .0
                    .lock()
                    .a11y_let_go;
                (times, window.is_a11y_active())
            })
        };
        assert_eq!(let_go(cx), (0, true));
        says(cx, reader(false, 30));
        assert_eq!(let_go(cx), (1, false));
        assert_eq!(rows_drawn(cx), seen);
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        assert_eq!(let_go(cx), (1, false), "nothing is asked after it");
        // Asked for again, it is given whole again: AccessKit has nothing of the one before.
        says(cx, reader(false, 0));
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        assert_eq!(rows_drawn(cx), seen);
        cx.update(|window, _| assert!(window.a11y.platform_has() > 0));
        assert_eq!(let_go(cx), (1, true));
    }

    #[gpui::test]
    fn a_test_that_reads_the_tree_reads_it_whole_whoever_else_asks(cx: &mut TestAppContext) {
        let (seen, cx) = asked_for(cx, reader(false, 60));
        cx.update(|window, cx| window.read_accessibility_tree(cx));
        cx.executor().advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert!(rows_drawn(cx) > seen);
        cx.update(|window, _| assert!(window.is_a11y_active()));
    }

    #[gpui::test]
    fn what_travels_does_under_a_tree_not_read_whole_and_says_where_it_is_once_it_rests(
        cx: &mut TestAppContext,
    ) {
        let drawn = |cx: &mut VisualTestContext, rows: &Entity<Travels>| -> Vec<_> {
            scrolls(rows, cx, 0.);
            (0..20)
                .map(|step| scrolls(rows, cx, 4. + 40. * step as f32))
                .collect()
        };
        let mut without = cx.clone();
        let (rows, plain) = travels(&mut without, 1.);
        let expected = drawn(plain, &rows);
        assert!(expected.iter().filter(|drawn| drawn.is_empty()).count() > 15);

        let (rows, cx) = travels(cx, 1.);
        says(cx, reader(false, 0));
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        // The tree's first frame is drawn whole.
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, _| assert!(window.is_a11y_active()));
        assert_eq!(drawn(cx, &rows), expected);
        cx.executor().advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.is_a11y_active());
        });
        nothing_stale(&rows, cx, "at rest, its tree too");
    }

    /// Says whether focus shows, in a part.
    struct Ringed(Rc<RefCell<Vec<bool>>>);

    impl Render for Ringed {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let said = self.0.clone();
            div().size_full().child(kept("ring", (), move |window, _| {
                let shows = window.focus_is_visible();
                said.borrow_mut().push(shows);
                div().size(px(20.)).when(shows, |ring| ring.border_1())
            }))
        }
    }

    #[gpui::test]
    fn a_part_that_shows_the_focus_is_drawn_again_as_it_begins_and_ceases_to_show(
        cx: &mut TestAppContext,
    ) {
        let said = Rc::<RefCell<Vec<_>>>::default();
        let told = said.clone();
        let (_, cx) = cx.add_window_view(|_, _| Ringed(told));
        let since = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let since = mem::take(&mut *said.borrow_mut());
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            said.borrow_mut().clear();
            since.last().copied()
        };
        assert_eq!(since(cx), Some(true), "nothing was pressed yet");
        cx.simulate_click(point(px(5.), px(5.)), Modifiers::none());
        assert_eq!(since(cx), Some(false));
        cx.simulate_keystrokes("a");
        assert_eq!(since(cx), Some(true));
        cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::none());
        assert_ne!(since(cx), Some(false), "the pointer moving keeps it");
        cx.simulate_click(point(px(5.), px(5.)), Modifiers::none());
        assert_eq!(since(cx), Some(false));
    }

    /// Two parts, one of which knows its width only as it is laid out, and is drawn by it from the next frame.
    struct Measured {
        drawn: Rc<RefCell<Vec<&'static str>>>,
        width: Rc<Cell<Pixels>>,
    }

    impl Render for Measured {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (said, width) = (self.drawn.clone(), self.width.clone());
            let measures = kept("measures", (), move |_, _| {
                said.borrow_mut().push("measures");
                let (known, now) = (width.get(), width.clone());
                let measure = crate::canvas(
                    move |bounds, window, _| {
                        if now.replace(bounds.size.width) != bounds.size.width {
                            window.refresh();
                        }
                    },
                    |_, _, _, _| {},
                );
                div()
                    .child(measure.w_full().h(px(5.)))
                    .child(div().w(known / 2.).h(px(5.)).bg(rgb(0xff0000)))
            });
            let said = self.drawn.clone();
            let beside = kept("beside", (), move |_, _| {
                said.borrow_mut().push("beside");
                div().size(px(20.))
            });
            div().size_full().child(measures).child(beside)
        }
    }

    #[gpui::test]
    fn a_redraw_asked_for_as_a_part_is_laid_out_draws_that_part_and_none_beside_it(
        cx: &mut TestAppContext,
    ) {
        let (drawn, width) = (Rc::<RefCell<Vec<_>>>::default(), Rc::new(Cell::new(px(0.))));
        let shown = (drawn.clone(), width.clone());
        let (_, cx) = cx.add_window_view(|_, _| Measured {
            drawn: shown.0,
            width: shown.1,
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        drawn.borrow_mut().clear();
        width.set(px(1.));
        cx.simulate_resize(size(px(300.), px(100.)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let drawn = mem::take(&mut *drawn.borrow_mut());
        let times = |name| drawn.iter().filter(|one| **one == name).count();
        assert!(times("measures") > times("beside"), "{drawn:?}");
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// Rows as wide as ever in a list as high as the window, which one of them asks the size of, and one across the window.
    struct Sized {
        drawn: Rc<RefCell<Vec<usize>>>,
    }

    impl Render for Sized {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let row = |at: usize| {
                let drawn = self.drawn.clone();
                kept(("row", at), (), move |window, _| {
                    let drawn = drawn.clone();
                    let wide = match at {
                        1 => window.viewport_size().width / 4.,
                        _ => px(100.),
                    };
                    div()
                        .when(at == 2, |row| row.w_full())
                        .when(at != 2, |row| row.w(px(200.)))
                        .h(px(80.))
                        .child(div().w(wide).h(px(20.)).bg(crate::red()))
                        .child(says_drawn(move || drawn.borrow_mut().push(at)))
                })
            };
            // Its round corners are the window's.
            div()
                .size_full()
                .overflow_hidden()
                .rounded(px(12.))
                .children((0..6).map(row))
        }
    }

    #[gpui::test]
    fn a_window_resized_draws_what_goes_by_its_size_and_what_it_cuts_otherwise(
        cx: &mut TestAppContext,
    ) {
        let drawn = Rc::<RefCell<Vec<_>>>::default();
        let into = drawn.clone();
        let (_, cx) = cx.add_window_view(|_, _| Sized { drawn: into });
        let mut resized = |width: f32, height: f32| {
            cx.simulate_resize(size(px(width), px(height)));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            drawn.borrow_mut().clear();
            cx.simulate_resize(size(px(width + 40.), px(height + 40.)));
            cx.run_until_parked();
            let mut anew = mem::take(&mut *drawn.borrow_mut());
            let stale = cx.update(|window, cx| window.stale_in_frame(cx));
            assert_eq!(stale, None, "from {width} by {height}");
            anew.sort_unstable();
            anew.dedup();
            anew
        };
        // The one that asked, the one that fills, and those the window's foot goes by, or by whose shadow.
        assert_eq!(resized(600., 300.), [1, 2, 3, 4, 5]);
        // All of it far from the foot.
        assert_eq!(resized(600., 900.), [1, 2]);
        assert_eq!(resized(500., 700.), [1, 2]);
    }

    /// A list as wide as its window, of rows whose words wrap, scrolled by what holds it.
    /// What a motion of its own draws elsewhere than it is laid out.
    struct Shifted(Pixels, AnyElement);
    impl Element for Shifted {
        type RequestLayoutState = ();
        type PrepaintState = ();
        fn id(&self) -> Option<ElementId> {
            None
        }
        fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
            None
        }
        fn request_layout(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            window: &mut Window,
            cx: &mut App,
        ) -> (LayoutId, ()) {
            (self.1.request_layout(window, cx), ())
        }
        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            window.with_element_offset(point(self.0, px(0.)), |window| {
                self.1.prepaint(window, cx);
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
            self.1.paint(window, cx);
        }
    }

    struct Wraps {
        scrolled: Pixels,
        /// How far along what is beside it has moved it.
        aside: Pixels,
        drawn: Rc<RefCell<Vec<usize>>>,
    }

    impl Render for Wraps {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = (0..30).map(|row| {
                let drawn = self.drawn.clone();
                kept(row, (), move |_, _| {
                    let drawn = drawn.clone();
                    let words = kept("words", (), |_, _| {
                        let words = "words that take more lines the less wide it is ".repeat(2);
                        div().w_full().child(words)
                    });
                    (div().id("row").w_full().p_2().border_1())
                        .hover(|style| style.bg(rgb(0x0000ff)))
                        .child(words)
                        .child(says_drawn(move || drawn.borrow_mut().push(row)))
                })
            });
            div().size_full().relative().overflow_hidden().child(
                div()
                    .absolute()
                    .top(-self.scrolled)
                    .left(self.aside)
                    .w_full()
                    .child(Shifted(self.aside, div().children(rows).into_any_element())),
            )
        }
    }

    /// A list that what is beside it moves, a lane as another folds: each frame of that draws the rows that show alone.
    #[gpui::test]
    fn a_row_out_of_sight_is_not_drawn_as_its_list_is_moved(cx: &mut TestAppContext) {
        let drawn = Rc::<RefCell<Vec<_>>>::default();
        let into = drawn.clone();
        let (rows, cx) = cx.add_window_view(|_, _| Wraps {
            scrolled: px(0.),
            aside: px(0.),
            drawn: into,
        });
        cx.simulate_resize(size(px(500.), px(300.)));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        for aside in [3.3, 11.7, 20.] {
            drawn.borrow_mut().clear();
            rows.update(cx, |rows, cx| {
                rows.aside = px(aside);
                cx.notify();
            });
            cx.run_until_parked();
            let now = drawn.borrow().clone();
            assert!(
                now.contains(&0) && now.len() < 10,
                "moved by {aside}: {now:?}"
            );
        }
        for _ in 0..30 {
            cx.executor().advance_clock(RESTS);
            cx.run_until_parked();
        }
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    #[gpui::test]
    fn a_row_out_of_sight_is_drawn_as_wide_as_its_list_once_that_rests_or_it_shows(
        cx: &mut TestAppContext,
    ) {
        let drawn = Rc::<RefCell<Vec<_>>>::default();
        let into = drawn.clone();
        let (rows, cx) = cx.add_window_view(|_, _| Wraps {
            scrolled: px(0.),
            aside: px(0.),
            drawn: into,
        });
        cx.simulate_resize(size(px(500.), px(300.)));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        let taken = || {
            let mut taken = mem::take(&mut *drawn.borrow_mut());
            taken.sort_unstable();
            taken.dedup();
            taken
        };
        taken();
        for width in [460., 420., 380.] {
            cx.simulate_resize(size(px(width), px(300.)));
            cx.run_until_parked();
            let now = taken();
            assert!(now.contains(&0) && now.len() < 10, "at {width}: {now:?}");
        }
        // Come into sight before it rests, a row is drawn as it is laid out.
        rows.update(cx, |rows, cx| {
            rows.scrolled = px(900.);
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let now = taken();
        assert!(now.contains(&10) && !now.contains(&29), "{now:?}");
        for width in [420., 460.] {
            cx.simulate_resize(size(px(width), px(300.)));
            cx.run_until_parked();
        }
        assert!(cx.update(|window, cx| window.stale_in_frame(cx)).is_some());
        for _ in 0..30 {
            cx.executor().advance_clock(RESTS);
            cx.run_until_parked();
        }
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);

        // A press has them all drawn first; the pointer moved, none.
        taken();
        cx.simulate_resize(size(px(500.), px(300.)));
        cx.run_until_parked();
        let resized = taken();
        let over = point(px(20.), px(20.));
        cx.simulate_mouse_move(over, None, crate::Modifiers::default());
        assert!(taken().len() < 5);
        cx.simulate_mouse_down(over, crate::MouseButton::Left, crate::Modifiers::default());
        assert!(taken().len() + resized.len() >= 30);
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
    }

    /// A line in a lane, and in it a row with a part of its own. The row is another for each lane drawn, as one that is given
    /// what the lane made is.
    struct Laned {
        top: Pixels,
        line: Entity<usize>,
        next: Entity<usize>,
    }

    #[derive(Clone)]
    struct Given(Rc<()>);

    impl PartialEq for Given {
        fn eq(&self, other: &Self) -> bool {
            Rc::ptr_eq(&self.0, &other.0)
        }
    }

    impl Render for Laned {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (line, next) = (self.line.clone(), self.next.clone());
            let lane = kept("lane", (), move |_, _: &mut App| {
                let (line, next, given) = (line.clone(), next.clone(), Given(Rc::new(())));
                div().child(kept("line", given.clone(), move |_, cx: &mut App| {
                    let next = next.clone();
                    let row = kept("row", given.clone(), move |_, _: &mut App| {
                        let next = next.clone();
                        div().p_1().child(kept("next", (), move |_, cx: &mut App| {
                            let said = format!("next {}", next.read(cx));
                            div().child(div().child(said))
                        }))
                    });
                    let said = format!("line {}", line.read(cx));
                    div().child(div().child(said)).child(row)
                }))
            });
            div().size_full().pt(self.top).child(lane)
        }
    }

    /// What was drawn alone in a part that has to be drawn anew after all, for one around that moved, is taken as it was drawn
    /// and still has the nodes it was laid out by: freed, they were another's in the next frame, and a text was painted that
    /// was never measured.
    #[gpui::test]
    fn what_is_taken_as_it_was_drawn_alone_keeps_its_layout(cx: &mut TestAppContext) {
        let (line, next) = (cx.new(|_| 0), cx.new(|_| 0));
        let given = (line.clone(), next.clone());
        let (view, cx) = cx.add_window_view(|_, _| Laned {
            top: px(0.),
            line: given.0,
            next: given.1,
        });
        cx.run_until_parked();
        for step in 1..6 {
            cx.update(|_, cx| {
                line.update(cx, |line, cx| {
                    *line += 1;
                    cx.notify();
                });
                next.update(cx, |next, cx| {
                    *next += 1;
                    cx.notify();
                });
                view.update(cx, |view, cx| {
                    view.top = px(10. * step as f32);
                    cx.notify();
                });
            });
            cx.run_until_parked();
            let (stale, lost) = cx.update(|window, cx| {
                let engine = window.layout_engine.as_ref().expect("not laid out now");
                let lost = engine.has_lost_nodes();
                (window.stale_in_frame(cx), lost)
            });
            assert!(
                !lost,
                "step {step}: what is shown is laid out by a node let go of"
            );
            assert_eq!(stale, None, "step {step}");
        }
    }
}
