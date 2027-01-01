//! `board/NextLine`: the line up next, the tasks waiting for a free agent, in the order they start, which the person
//! puts in the order they want. Any part of a row takes hold of it: pressed and moved, the row lifts and follows the
//! pointer, the others slide aside to show where it would land, and the lane scrolls when the pointer is held at its
//! edge. Let go, and it settles into its place and the line keeps that order; a press that doesn't move is a click,
//! and still opens the task. Pointing at a row shows its grip in the lane's margin: a click on it, or Enter on it,
//! opens the same moves as a menu, the way without dragging, and ⌥⇧↑ and ⌥⇧↓ on a row move it a place. Escape while
//! dragging puts the row back. Moved by its menu or by key, or put back where a move failed, a row slides to its place
//! ([`list_motion`], the board's where it is in one); dragged, it is the drag's.
//!
//! The line is one order however its rows differ: a row of one group (what continues, the line, plans waiting to
//! start) goes anywhere in it that [`NextLine::place`] lets it stand, and a group's heading heads the first of its rows
//! wherever they stand. A row's menu may offer more than moves, after them ([`NextLine::more`]).
//!
//! **How it is dragged.** The web binds pointer events to each row and captures the pointer. A GPUI window hears every
//! mouse move and release wherever the pointer is (`Window::on_mouse_event`), so the line, as it paints, listens to the
//! window: the press (in the capture phase, so no button in the row can keep it from the line, and the click a
//! button in the row makes still reaches it where the press doesn't move), the moves, and the release, which where
//! it ends a drag is kept from the row under it, so the click that ends a drag reaches nothing. What a drag is, its
//! arithmetic and its keys, is [`Reorder`] (`useReorder`), down a column here; this module wires it to the window and
//! gives each row its shift as the web's `transform: translateY(…)`, which the module's own `transition` slides. The
//! lane scrolls through the [`ScrollHandle`] it is given ([`NextLine::scroller`]), a frame at a time while the
//! pointer is held at its edge. The press on a row's grip is not a press on its menu: the menu opens by the click,
//! which a drag from the grip doesn't make.
//!
//! What the engine doesn't draw: `z-index`, so the row lifted is drawn under the rows that follow it where it passes
//! them (it has its paper, not its stack).

use std::{
    any::Any,
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::{
    aria::{Aria, AriaExt as _},
    control::unfelt,
    css::{self, Latest, Module, State as Css, el},
    forced::{self, Kind},
    foundations::IconName,
    motion::{
        heard,
        list_motion::{Lists, Options as MotionOptions, list_motion},
        now, reduced_motion,
        reorder::{Axis, Landing, Moved, Release, Reorder},
    },
    observe::Observe as _,
    primitives::{
        Align, MenuItem, MenuSeparator, Opener, Opening, Placement, Pressable, after_frame,
        provided, {ClickHandler, Menu},
    },
    slot::Slotted,
    text::selection::copying_all,
    theme::{ActiveTheme as _, colour},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, ElementId, Entity,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, RenderOnce, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Task, Window, canvas, div, point,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::BOARD;

static STYLES: Module = Module::new("board/NextLine/NextLine.module.css");

/// How long a row takes to settle into its place once let go: the others' slide (`--base`).
pub const LAND: Duration = Duration::from_millis(180);

/// How long an acknowledged move shows before the line given rules again, should the runtime never say otherwise. A
/// backstop, not the way a move ends: the line shows the order put until the runtime's list says it, however long
/// that takes.
pub const SETTLE: Duration = Duration::from_millis(15000);

/// How far the grip stands out of the row, into the lane's margin (`NextLine.module.css`' `.grip`).
const GRIP_MARGIN: f32 = 19.;

/// A row of the line.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextLineRow {
    pub id: SharedString,
    /// What the row's grip names.
    pub title: SharedString,
    /// Which of the line's groups it is in: a heading of the group's goes over the first of them after another
    /// group's.
    #[serde(default)]
    pub group: Option<SharedString>,
}

/// A group whose first rows stand apart from the rest of it by their place rather than by which rows they are: the
/// first `first` of `group`, as the line shows them, stay in it, and those after go in `rest`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextLineSplit {
    pub group: SharedString,
    pub first: usize,
    pub rest: SharedString,
}

/// What a story's JSON gives a line beside its slots and handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextLineProps {
    pub rows: Vec<NextLineRow>,
    #[serde(default)]
    pub split: Option<NextLineSplit>,
}

/// A move's promise, as the web's `onMove` returns one: the line shows the order put at once, and goes back where it is
/// [refused](MoveAnswer::refuse).
#[derive(Clone, Default)]
pub struct MoveAnswer(Rc<RefCell<Said>>);

type Then = Box<dyn FnOnce(bool, &mut App)>;

#[derive(Default)]
struct Said {
    said: Option<bool>,
    then: Option<Then>,
}

impl MoveAnswer {
    pub fn new() -> MoveAnswer {
        MoveAnswer::default()
    }

    /// The runtime took the move.
    pub fn acknowledge(&self, cx: &mut App) {
        self.say(true, cx);
    }

    /// The runtime refused it: the line goes back.
    pub fn refuse(&self, cx: &mut App) {
        self.say(false, cx);
    }

    fn say(&self, ok: bool, cx: &mut App) {
        let then = {
            let mut said = self.0.borrow_mut();
            said.said.get_or_insert(ok);
            said.then.take()
        };
        if let Some(then) = then {
            then(ok, cx);
        }
    }

    fn then(&self, then: impl FnOnce(bool, &mut App) + 'static, cx: &mut App) {
        let said = self.0.borrow().said;
        match said {
            Some(ok) => then(ok, cx),
            None => self.0.borrow_mut().then = Some(Box::new(then)),
        }
    }
}

/// The person moved a row to a place, from 0, the rest keeping their order.
pub type NextLineMove = Rc<dyn Fn(&str, usize, &mut App) -> Option<MoveAnswer>>;
/// A row at its place in line, from 1.
pub type NextLineRender = Rc<dyn Fn(&str, usize, &mut Window, &mut App) -> AnyElement>;
/// Where a row put at `to` among `others` goes: another place where it can't stand there, or none where it doesn't
/// move at all.
pub type NextLinePlace = Rc<dyn Fn(&str, usize, &[SharedString]) -> Option<usize>>;
/// NextLineMore of what a row's menu offers, after its moves.
pub type NextLineMore = Rc<dyn Fn(&str) -> Vec<MenuItem>>;
/// A group's heading.
pub type NextLineHead = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// An order the person gave, shown at once, before the line given says it: what the line was when they gave it, or once
/// the move was acknowledged, the line then. The next line given after the acknowledgement is the runtime's word,
/// whatever joined or left meanwhile, so the order put goes then, or after a long while where the line given never
/// changes.
struct Put {
    order: Vec<SharedString>,
    from: Vec<SharedString>,
    settled: bool,
    /// Which move this is, for what waits on it.
    key: u64,
}

/// The focus of each row's grip.
type Grips = Rc<RefCell<HashMap<SharedString, gpui_kit::FocusHandle>>>;

/// Where each row stands, as the last frame drew it.
#[derive(Default)]
struct Layout {
    items: Vec<(SharedString, Bounds<Pixels>)>,
    list: Bounds<Pixels>,
}

struct State {
    put: Option<Put>,
    menu: Option<SharedString>,
    reorder: Reorder,
    moves: u64,
    /// A row moved by key, whose grip is given the focus again once it is put where it goes.
    refocus: Option<SharedString>,
    /// The line as last drawn, so a row joining or leaving under a drag drops it.
    measured: String,
    /// The line last drawn, for what an acknowledgement waits to see change.
    drawn: Vec<SharedString>,
    /// The order last shown, and how many times each row of it was taken out and put back ([`put_back`]).
    order: Vec<SharedString>,
    remade: HashMap<SharedString, usize>,
    /// Whether the lane scrolls at its edge, a row being dragged.
    scrolling: bool,
    layout: Rc<RefCell<Layout>>,
    /// Each row's grip's focus, as its menu has made it (the focus handle is keyed where the menu is drawn).
    grips: Grips,
    /// Listening for Escape, while a row is dragged.
    escape: Option<gpui_kit::Subscription>,
    /// Waiting out the backstop of a move.
    settling: Option<Task<()>>,
    /// Waiting for a dragged row to settle into its place.
    landing: Option<Task<()>>,
    /// Whether a row was dragged as the line was last drawn.
    dragged: bool,
    /// How many of the line's rows are drawn ([`coming`]).
    came: usize,
}

/// How a line's rows come in ([`coming`]).
struct ComingIn {
    /// How many are drawn.
    came: usize,
    /// All there were.
    all: bool,
    /// How large they were drawn.
    large: (f32, Pixels),
    /// More are due in the next frame.
    more: bool,
    /// They wait for what moves to be still.
    waits: bool,
}

/// How many rows more each time has, once those that show at first do.
const COME: usize = 10;
/// How low a row is at the least, in px, for how many show at first; and how tall one not in yet is taken to be.
const LOW: f32 = 60.;
const TALL: f32 = 84.;

/// How many of a line's `count` rows are drawn in this frame, `came` in the last, where `more` are due: a lane come to shows its first rows at once
/// and has the rest over the frames after, so a long one doesn't hold back the page it is on. All of them where it is
/// scrolled, or read whole.
fn coming(count: usize, came: usize, more: bool, whole: bool, view: f32) -> usize {
    let first = (view / LOW).ceil() as usize;
    match whole || count <= first + COME {
        true => count,
        false => (came + if more { COME } else { 0 }).max(first).min(count),
    }
}

fn same(a: &[SharedString], b: &[SharedString]) -> bool {
    a == b
}

/// The line with `id` moved to `to`, from 0.
fn moved(order: &[SharedString], id: &SharedString, to: usize) -> Vec<SharedString> {
    let mut others: Vec<SharedString> = order.iter().filter(|one| *one != id).cloned().collect();
    let at = to.min(others.len());
    others.insert(at, id.clone());
    others
}

/// What a render's handlers share: the line as drawn, and how a move is made.
struct Ctx {
    state: Entity<State>,
    ids: Vec<SharedString>,
    shown: Vec<SharedString>,
    place: Option<NextLinePlace>,
    on_move: Option<NextLineMove>,
}

impl Ctx {
    /// The line with a row put at `to`, where it can stand; none where that moves nothing.
    fn putting(&self, id: &SharedString, to: usize) -> Option<Vec<SharedString>> {
        let at = match &self.place {
            None => Some(to),
            Some(place) => {
                let others: Vec<SharedString> = self
                    .shown
                    .iter()
                    .filter(|one| *one != id)
                    .cloned()
                    .collect();
                place(id, to, &others)
            }
        };
        let next = match at {
            None => self.shown.clone(),
            Some(at) => moved(&self.shown, id, at),
        };
        (!same(&next, &self.shown)).then_some(next)
    }

    fn move_row(self: &Rc<Self>, id: &SharedString, to: usize, cx: &mut App) {
        let Some(next) = self.putting(id, to) else {
            return;
        };
        let at = next.iter().position(|one| one == id).unwrap_or(0);
        let going = self.on_move.as_ref().and_then(|on| on(id, at, cx));
        let key = self.state.update(cx, |state, _| {
            state.moves += 1;
            state.put = Some(Put {
                order: next,
                from: self.ids.clone(),
                settled: going.is_none(),
                key: state.moves,
            });
            state.moves
        });
        match going {
            None => settle_later(&self.state, key, cx),
            Some(answer) => {
                let state = self.state.clone();
                answer.then(
                    move |ok, cx| {
                        state.update(cx, |kept, _| match (&mut kept.put, ok) {
                            (Some(put), true) if put.key == key => {
                                put.from = kept.drawn.clone();
                                put.settled = true;
                            }
                            (Some(put), false) if put.key == key => kept.put = None,
                            _ => {}
                        });
                        if ok {
                            settle_later(&state, key, cx)
                        }
                        moved_on(&state, cx);
                    },
                    cx,
                );
            }
        }
        moved_on(&self.state, cx);
    }

    /// A row let go, or moved by key: before the row it names, at the end where none.
    fn land(self: &Rc<Self>, landing: Landing, cx: &mut App) {
        let others: Vec<&SharedString> = self
            .shown
            .iter()
            .filter(|one| **one != landing.id)
            .collect();
        let at = landing
            .before
            .as_ref()
            .and_then(|before| others.iter().position(|one| *one == before))
            .unwrap_or(others.len());
        self.move_row(&landing.id, at, cx);
    }

    /// A dragged row settles into its place, and then the order is given.
    fn settle_row(self: &Rc<Self>, after: Duration, cx: &mut App) {
        let this = self.clone();
        let task = cx.spawn(async move |cx| {
            cx.background_executor().timer(after).await;
            cx.update(|cx| {
                let landing = this.state.update(cx, |state, _| {
                    state.landing = None;
                    state.reorder.settled()
                });
                if let Some(landing) = landing {
                    this.land(landing, cx);
                }
                moved_on(&this.state, cx);
            });
        });
        self.state.update(cx, |state, _| state.landing = Some(task));
    }

    /// What a release or a drop did, once the reorder has said it.
    fn released(self: &Rc<Self>, release: Release, cx: &mut App) -> bool {
        match release {
            Release::Nothing | Release::Click => false,
            Release::Landed(landing) => {
                if let Some(landing) = landing {
                    self.land(landing, cx);
                }
                true
            }
            Release::Settling(after) => {
                self.settle_row(after, cx);
                true
            }
        }
    }
}

/// Has the line drawn again, by what it keeps.
fn moved_on(state: &Entity<State>, cx: &mut App) {
    state.update(cx, |_, cx| cx.notify());
}

/// Where the line given rules again, should the runtime never say the move.
fn settle_later(state: &Entity<State>, key: u64, cx: &mut App) {
    let kept = state.clone();
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(SETTLE).await;
        cx.update(|cx| {
            kept.update(cx, |state, _| {
                if state.put.as_ref().is_some_and(|put| put.key == key) {
                    state.put = None;
                }
            });
            moved_on(&kept, cx);
        });
    });
    state.update(cx, |state, _| state.settling = Some(task));
}

/// The grip in the lane's margin: a button that opens its row's moves as a menu, by the click it makes, which a drag
/// from it doesn't.
#[derive(IntoElement)]
struct Grip {
    id: ElementId,
    label: SharedString,
    on_click: ClickHandler,
    /// Where it says its focus, by row.
    grips: Grips,
    row: SharedString,
    /// How many times its row was taken out of the document and put back.
    remade: usize,
    /// Just put back: drawn once as it is with no focus, which it is given again after.
    fresh: bool,
    opening: Option<Opening>,
}

impl althar_kit::primitives::Presses for Grip {}

impl Opener for Grip {
    fn opening(mut self, opening: Opening) -> (AnyElement, bool) {
        self.opening = Some(opening);
        (self.into_any_element(), true)
    }
}

impl RenderOnce for Grip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let opening = self.opening.expect("a grip is made by the menu it opens");
        let expanded = opening.expanded.unwrap_or(false);
        let popup = opening.popup;
        self.grips
            .borrow_mut()
            .insert(self.row.clone(), opening.focus.clone());
        // What is put back in the document starts anew: nothing of it eases from how it was.
        let own = ElementId::from((
            self.id.clone(),
            SharedString::from(format!("made-{}", self.remade)),
        ));
        let (root, mut pointer) = Pressable {
            on_click: Some(self.on_click),
            slot: Slotted {
                popup: opening.popup,
                expanded: opening.expanded,
                description: opening.description,
                focus: Some(opening.focus),
                ..Slotted::default()
            },
            ..Pressable::new(self.id, self.label, forced::take(Kind::new("button")))
        }
        .build(window, cx);
        if self.fresh {
            pointer.focus_visible = false;
        }
        let pointed = pointer.hovered;
        el(&STYLES, "grip")
            .id(own)
            // `.item:hover .grip`: it stands outside its row's box, and pointed at, its row is.
            .when(pointed, |grip| grip.style("opacity", "1"))
            .tag("button")
            .attr("type", "button")
            .attr("data-grip", "")
            .attr("data-state", if expanded { "open" } else { "closed" })
            .pointer(pointer)
            .on(root)
            .finish(move |host| {
                host.aria(Aria {
                    has_popup: popup,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
    }
}

type TellsRow = Rc<dyn Fn(&str, usize) -> Rc<dyn Tells>>;

/// The line up next.
#[derive(Clone, IntoElement)]
pub struct NextLine {
    id: ElementId,
    props: NextLineProps,
    render: NextLineRender,
    on_move: Option<NextLineMove>,
    place: Option<NextLinePlace>,
    heads: HashMap<SharedString, NextLineHead>,
    more: Option<NextLineMore>,
    scroller: Option<ScrollHandle>,
    lists: Option<Lists>,
    /// Which line it is of those given: its rows are drawn anew with each.
    given: Rc<()>,
    told_by: Option<TellsRow>,
    #[cfg(test)]
    sink: Option<Grips>,
}

impl NextLine {
    /// The rows in line, in the order they start, each drawn by `render` at its place in line, from 1: while one is
    /// dragged, its place as it stands, and the new one once it is let go.
    pub fn new(
        id: impl Into<ElementId>,
        props: NextLineProps,
        render: impl Fn(&str, usize, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> NextLine {
        NextLine {
            id: id.into(),
            props,
            render: Rc::new(render),
            on_move: None,
            place: None,
            heads: HashMap::new(),
            more: None,
            scroller: None,
            lists: None,
            given: Rc::new(()),
            told_by: None,
            #[cfg(test)]
            sink: None,
        }
    }

    /// All that its `render` draws a row from at its place, but for what its own parts and handlers ask for themselves: a row is
    /// drawn again only as that changes, where without it each is with every line given.
    pub fn told_by<K: PartialEq + 'static>(
        mut self,
        told: impl Fn(&str, usize) -> K + 'static,
    ) -> NextLine {
        self.told_by = Some(Rc::new(move |id, place| Rc::new(told(id, place))));
        self
    }

    /// The lists it is in, as the board's, which hold its rows' keys among theirs: they move its rows, to another lane too.
    pub fn lists(mut self, lists: Lists) -> NextLine {
        self.lists = Some(lists);
        self
    }

    /// The person moved a row to a place, from 0, the rest keeping their order: the line shows it so at once, and goes
    /// back where the [`MoveAnswer`] it gives is refused. Without it, nothing moves and no grip shows.
    pub fn on_move(
        mut self,
        on_move: impl Fn(&str, usize, &mut App) -> Option<MoveAnswer> + 'static,
    ) -> NextLine {
        self.on_move = Some(Rc::new(on_move));
        self
    }

    /// Where a row put at `to`, from 0, among the others (the line without it) goes: another place where it can't
    /// stand there, or none where it doesn't move at all. Without it, where it is put. The line shows it there, and the
    /// menu offers only moves that move it.
    pub fn place(
        mut self,
        place: impl Fn(&str, usize, &[SharedString]) -> Option<usize> + 'static,
    ) -> NextLine {
        self.place = Some(Rc::new(place));
        self
    }

    /// A heading by group, over the first of its rows that follows another group's: a quiet divider, such as Planned.
    pub fn head(
        mut self,
        group: impl Into<SharedString>,
        head: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> NextLine {
        self.heads.insert(group.into(), Rc::new(head));
        self
    }

    /// NextLineMore of what a row's menu offers, after its moves; none for nothing more. A row with more has its grip though
    /// nothing moves.
    pub fn more(mut self, more: impl Fn(&str) -> Vec<MenuItem> + 'static) -> NextLine {
        self.more = Some(Rc::new(more));
        self
    }

    /// Hands out each row's grip's focus as the line is drawn: what a test focuses to use the keys.
    #[cfg(test)]
    fn grips(mut self, sink: Grips) -> NextLine {
        self.sink = Some(sink);
        self
    }

    /// The scroller the line is in, which scrolls when the pointer is held at its edge while a row is dragged.
    pub fn scroller(mut self, scroller: ScrollHandle) -> NextLine {
        self.scroller = Some(scroller);
        self
    }
}

impl RenderOnce for NextLine {
    /// A part of its own, drawn anew with what it is in, and by itself as its own state moves: a row dragged draws the line,
    /// a frame at a time, and none of the board around it.
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = ElementId::from((self.id.clone(), "part"));
        css::kept(id, css::Anew, move |window, cx| {
            self.clone().drawn(window, cx)
        })
    }
}

impl NextLine {
    fn drawn(mut self, window: &mut Window, cx: &mut App) -> AnyElement {
        let id = self.id.clone();
        let props = self.props.clone();
        let state = window.use_keyed_state((id.clone(), "line"), cx, |_, _| State {
            put: None,
            menu: None,
            reorder: Reorder::default().axis(Axis::Y).settle(LAND),
            moves: 0,
            refocus: None,
            measured: String::new(),
            drawn: Vec::new(),
            order: Vec::new(),
            remade: HashMap::new(),
            scrolling: false,
            layout: Rc::new(RefCell::new(Layout::default())),
            grips: Grips::default(),
            escape: None,
            settling: None,
            landing: None,
            dragged: false,
            came: 0,
        });
        #[cfg(test)]
        if let Some(sink) = &self.sink {
            state.update(cx, |kept, _| kept.grips = sink.clone());
        }
        let ids: Vec<SharedString> = props.rows.iter().map(|row| row.id.clone()).collect();
        let given: HashMap<&SharedString, &NextLineRow> =
            props.rows.iter().map(|row| (&row.id, row)).collect();

        // What was put, with what joined since at its end and what left gone.
        let shown_for = |put: &Option<Put>| -> Vec<SharedString> {
            match put {
                None => ids.clone(),
                Some(put) => put
                    .order
                    .iter()
                    .filter(|one| given.contains_key(one))
                    .cloned()
                    .chain(ids.iter().filter(|one| !put.order.contains(one)).cloned())
                    .collect(),
            }
        };
        let mut shown = shown_for(&state.read(cx).put);
        // The line given says what is shown, or has changed since the move was acknowledged: it rules again.
        let rules = state
            .read(cx)
            .put
            .as_ref()
            .is_some_and(|put| same(&shown, &ids) || (put.settled && !same(&ids, &put.from)));
        if rules {
            state.update(cx, |state, _| state.put = None);
            shown = ids.clone();
        }
        // Each row with the group it stands in as shown: a split group's first rows keep it, the rest are its rest.
        let mut group_of: HashMap<SharedString, Option<SharedString>> = HashMap::new();
        let mut seen = 0;
        for one in &shown {
            let Some(row) = given.get(one) else { continue };
            let group = match (&props.split, &row.group) {
                (Some(split), Some(group)) if *group == split.group => {
                    seen += 1;
                    match seen <= split.first {
                        true => Some(group.clone()),
                        false => Some(split.rest.clone()),
                    }
                }
                _ => row.group.clone(),
            };
            group_of.insert(one.clone(), group);
        }
        let movable = self.on_move.is_some() && props.rows.len() > 1;

        // Rows measured at the press are no longer the rows there are, where one joined or left under the pointer.
        let line = shown.join("\n");
        let (refocus, fresh, remade) = state.update(cx, |kept, _| {
            kept.reorder
                .set_ids(shown.clone(), if movable { shown.len() } else { 0 });
            if kept.measured != line {
                kept.reorder.cancel();
                kept.landing = None;
                kept.measured = line.clone();
            }
            kept.drawn = ids.clone();
            let fresh = put_back(&kept.order, &shown);
            for row in &fresh {
                *kept.remade.entry(row.clone()).or_default() += 1;
            }
            kept.remade.retain(|row, _| shown.contains(row));
            // What a row that left had: back later, it is a row like any other.
            kept.grips.borrow_mut().retain(|row, _| shown.contains(row));
            kept.menu.take_if(|row| !shown.contains(row));
            kept.order = shown.clone();
            (kept.refocus.take(), fresh, kept.remade.clone())
        });
        if !fresh.is_empty() {
            window.request_animation_frame();
        }
        let ctx = Rc::new(Ctx {
            state: state.clone(),
            ids: ids.clone(),
            shown: shown.clone(),
            place: self.place.clone(),
            on_move: self.on_move.clone(),
        });
        let latest = Latest::of(
            (id.clone(), "latest"),
            (ctx.clone(), self.more.clone()),
            window,
            cx,
        );
        // A row moved by key has been taken out of the document and put back where it goes: its grip is given the
        // focus again.
        if let Some(row) = refocus {
            let grip = state.read(cx).grips.borrow().get(&row).cloned();
            if let Some(grip) = grip {
                after_frame(window, cx, move |window, cx| grip.focus(window, cx));
            }
        }

        let dragging = state.read(cx).reorder.dragging().cloned();
        if dragging.is_none() && state.read(cx).escape.is_some() {
            state.update(cx, |kept, _| kept.escape = None);
        }
        // On a board that moves its cards, its rows are among them (a task goes from the line to Running): the lists it
        // is given, whose line within keeps its own order as one is dragged, or those the board provides, where the
        // drag's rows are held, and the update that ends it moves nothing.
        let handed = self.lists.take();
        let board = match &handed {
            Some(_) => None,
            None => provided::<Lists>(),
        };
        let held = board.is_some() && (dragging.is_some() || state.read(cx).dragged);
        state.update(cx, |kept, _| kept.dragged = dragging.is_some());
        let outer = handed.is_some() || board.is_some();
        let lists = match (&handed, &board) {
            (Some(lists), _) => {
                lists.line("line", &shown, dragging.is_some(), cx);
                lists.clone()
            }
            (None, Some(board)) => (**board).clone(),
            (None, None) => list_motion(
                (id.clone(), "motion"),
                vec![(SharedString::from("line"), shown.clone())],
                MotionOptions {
                    still: dragging.is_some(),
                    ..MotionOptions::default()
                },
                window,
                cx,
            ),
        };
        let layout = state.read(cx).layout.clone();
        let grips = state.read(cx).grips.clone();
        let open_menu = state.read(cx).menu.clone();

        let line = Rc::new(self);
        let whole = window.is_read_whole()
            || copying_all(cx)
            || dragging.is_some()
            || (line.scroller.as_ref()).is_some_and(|scroller| scroller.offset().y != px(0.));
        let view = f32::from(window.viewport_size().height);
        // Apart from what else the line keeps, which its rows may read: more coming in has those there stay as they are. Gone
        // with the lane, so one come back to starts with its first again.
        // Drawn larger or smaller, it is all drawn anew, and has its first rows first too.
        let large = (window.scale_factor(), window.rem_size());
        let coming_in = window.use_passing_state((id.clone(), "came"), cx, |_, _| ComingIn {
            came: 0,
            all: false,
            large,
            more: false,
            waits: false,
        });
        let came = coming_in.update(cx, |kept, _| {
            if kept.large != large {
                (kept.came, kept.all, kept.large) = (0, false, large);
            }
            let more = std::mem::take(&mut kept.more);
            // One that joins a line all there is in with it.
            kept.came = coming(shown.len(), kept.came, more, whole || kept.all, view);
            kept.all = kept.came == shown.len();
            kept.came
        });
        state.update(cx, |kept, _| kept.came = came);
        if came < shown.len() && !coming_in.read(cx).waits {
            coming_in.update(cx, |kept, _| kept.waits = true);
            // Under what shows, so nothing misses them: the page they are on is still coming in, which they would hold up.
            window.once_still(cx, move |_, cx| {
                coming_in.update(cx, |kept, cx| {
                    (kept.more, kept.waits) = (true, false);
                    cx.notify();
                })
            });
        }
        let mut rows = Vec::new();
        for (index, row_id) in shown.iter().enumerate().take(came) {
            let Some(row) = given.get(row_id) else {
                continue;
            };
            let group = group_of.get(row_id).cloned().flatten();
            let lifted = dragging.as_ref().is_some_and(|drag| drag.id == *row_id);
            let more = (line.more.as_ref()).map_or(0, |more| more(row_id).len());
            let before = index
                .checked_sub(1)
                .and_then(|at| shown.get(at))
                .and_then(|one| group_of.get(one));
            let head = match (&group, before) {
                (Some(group), Some(before)) if before.as_ref() != Some(group) => {
                    line.heads.get(group).cloned()
                }
                _ => None,
            };
            let open = open_menu.as_ref() == Some(row_id);
            let says = RowSays {
                told: match &line.told_by {
                    Some(told) => Told::Row(told(row_id, index + 1)),
                    None => Told::Line(line.given.clone()),
                },
                id: row_id.clone(),
                index,
                head: head.is_some().then_some(group).flatten(),
                sorting: dragging.is_some(),
                lifted,
                settling: lifted && dragging.as_ref().is_some_and(|drag| drag.settling),
                shift: match &dragging {
                    None => 0.,
                    Some(drag) if drag.id == *row_id => drag.offset,
                    Some(drag) => drag.shifts.get(row_id).copied().unwrap_or(0.),
                },
                // Held, a row has the pointer to itself, as the web's capture gives it: none it is moved over is pointed at.
                pointed: match &dragging {
                    Some(drag) if !drag.settling => Some(lifted),
                    _ => None,
                },
                grip: (movable || more > 0).then(|| GripSays {
                    title: row.title.clone(),
                    remade: remade.get(row_id).copied().unwrap_or_default(),
                    fresh: fresh.contains(row_id),
                    open,
                    goes: movable.then(|| {
                        let last = shown.len().saturating_sub(1);
                        // Asked of the whole line, for each: only where it shows.
                        let goes = |to: usize| !open || ctx.putting(row_id, to).is_some();
                        [
                            (0, goes(0)),
                            (
                                index.saturating_sub(1),
                                index > 0 && goes(index.saturating_sub(1)),
                            ),
                            (index + 1, goes(index + 1)),
                            (last, goes(last)),
                        ]
                    }),
                    more,
                }),
            };
            let of = Row {
                line: line.clone(),
                says: says.clone(),
                head,
                state: state.clone(),
                grips: grips.clone(),
                latest: latest.clone(),
            };
            let kept_as = (id.clone(), SharedString::from(format!("kept-row-{row_id}")));
            let layout = layout.clone();
            let measured = row_id.clone();
            // Where it is laid out, however it is moved from there.
            let place = canvas(
                move |bounds, _, _| layout.borrow_mut().items.push((measured, bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0();
            // Behind a row as it slides past the others, the first paint the web finds behind it: the board's sheet, or
            // paper for a line on its own.
            let paper = colour(match outer {
                true => cx.theme().tokens.n_2,
                false => cx.theme().tokens.paper,
            });
            let drawn = css::kept(ElementId::from(kept_as), says, move |window, cx| {
                of.drawn(window, cx)
            });
            // The first gives up the room of the rule it has none of (`.item:first-child`): drawn on its own, a row's
            // stylesheet can't tell which it is.
            let own = div().relative().when(index == 0, |row| row.mt(px(-1.)));
            // Moved as a whole, which its own box, the row's, is not a part of.
            rows.push(
                lists
                    .item(row_id.clone(), own.child(drawn).child(place))
                    .held(held)
                    .backdrop(paper),
            );
        }

        let sorting = dragging.is_some();
        let hearing = {
            let (ctx, state, scroller) = (ctx.clone(), state.clone(), line.scroller.clone());
            move |bounds: Bounds<Pixels>, window: &mut Window| {
                if sorting {
                    window.set_window_cursor_style(CursorStyle::ClosedHand);
                }
                hear(&ctx, &state, scroller.as_ref(), bounds, window)
            }
        };
        let gather = layout.clone();
        let list = el(&BOARD, "list")
            .class(&STYLES, "list")
            // Of a row it says the rule over it and how it moves, which each is drawn anew for ([`RowSays`]); of what is in one,
            // the grip, shown of the row held alone as it is, and the pointer, which the window has while a row is held.
            .when(sorting, |list| list.class_aside(&STYLES, "sorting"))
            .tag("ol")
            .on(div().id(id.clone()).role(Role::List))
            .observed()
            .element(
                canvas(
                    move |bounds, _, _| {
                        let mut layout = gather.borrow_mut();
                        layout.items.clear();
                        layout.list = bounds;
                    },
                    move |bounds, (), window, _| hearing(bounds, window),
                )
                .absolute()
                .inset_0(),
            );
        let list = rows.into_iter().fold(list, |list, row| list.element(row));
        // The room of those still to come, so what scrolls has its length.
        let list = match shown.len() - came {
            0 => list,
            away => list.element(div().flex_none().h(px(away as f32 * TALL))),
        };
        match outer {
            true => list.into_any_element(),
            false => lists.root(list).into_any_element(),
        }
    }
}

/// What a row is told by, whoever draws it: what [`NextLine::told_by`] gave for it, or the line it was given with.
#[derive(Clone)]
enum Told {
    Line(Rc<()>),
    Row(Rc<dyn Tells>),
}

impl PartialEq for Told {
    fn eq(&self, other: &Told) -> bool {
        match (self, other) {
            (Told::Line(one), Told::Line(other)) => Rc::ptr_eq(one, other),
            (Told::Row(one), Told::Row(other)) => one.same(&**other),
            _ => false,
        }
    }
}

/// Something of any type compared with another of the same.
trait Tells: Any {
    fn same(&self, other: &dyn Tells) -> bool;
}

impl<T: PartialEq + 'static> Tells for T {
    fn same(&self, other: &dyn Tells) -> bool {
        (other as &dyn Any).downcast_ref::<T>() == Some(self)
    }
}

/// What a row is drawn from: drawn again only as this isn't what it was, so a drag draws the row held and those that make
/// way for it, as they do.
#[derive(Clone)]
struct RowSays {
    told: Told,
    id: SharedString,
    index: usize,
    /// The group whose heading it has over it.
    head: Option<SharedString>,
    /// Whether a row of the line is held.
    sorting: bool,
    lifted: bool,
    settling: bool,
    shift: f32,
    /// Whether it is taken as pointed at, where the pointer doesn't say.
    pointed: Option<bool>,
    grip: Option<GripSays>,
}

impl PartialEq for RowSays {
    fn eq(&self, other: &RowSays) -> bool {
        self.told == other.told
            && self.id == other.id
            && self.index == other.index
            && self.head == other.head
            && self.sorting == other.sorting
            && self.lifted == other.lifted
            && self.settling == other.settling
            && self.shift == other.shift
            && self.pointed == other.pointed
            && self.grip == other.grip
    }
}

/// A row of the line, with its grip.
struct Row {
    line: Rc<NextLine>,
    says: RowSays,
    head: Option<NextLineHead>,
    state: Entity<State>,
    grips: Grips,
    latest: Latest<(Rc<Ctx>, Option<NextLineMore>)>,
}

impl Row {
    fn drawn(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let (id, says, state) = (&self.line.id, &self.says, &self.state);
        let row_id = &says.id;
        // Whether it is pointed at (`.item:hover .grip`), said to its grip, which its menu draws apart from the row. Its own: the
        // line isn't drawn for a pointer that goes from row to row.
        let own = ElementId::from((id.clone(), SharedString::from(format!("pointed-{row_id}"))));
        let own = window.use_keyed_state(own, cx, |_, _| false);
        let pointed = says.pointed.unwrap_or(*own.read(cx));
        let host = div()
            .id((id.clone(), SharedString::from(format!("row-{row_id}"))))
            .role(Role::ListItem)
            .on_hover({
                let state = state.clone();
                move |on, _, cx| {
                    let on = *on && !unfelt();
                    // A drag says of each whether it is.
                    let said = state.read(cx).reorder.dragging().is_some();
                    own.update(cx, |own, cx| {
                        if std::mem::replace(own, on) != on && !said {
                            cx.notify();
                        }
                    });
                }
            })
            // Ahead of the grip's own: ⌥⇧↓ must not open its menu.
            .capture_key_down({
                let (latest, row_id) = (self.latest.clone(), row_id.clone());
                let state = state.clone();
                move |event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    // Not the menu's, which is the row's too in the tree.
                    let menu = state.read(cx).menu.as_ref() == Some(&row_id);
                    if menu {
                        return;
                    }
                    let others = key.modifiers.control || key.modifiers.platform;
                    let landing = state.read(cx).reorder.key(
                        &row_id,
                        &key.key,
                        key.modifiers.alt,
                        key.modifiers.shift,
                        others,
                    );
                    let Some(landing) = landing else { return };
                    window.prevent_default();
                    cx.stop_propagation();
                    state.update(cx, |kept, _| kept.refocus = Some(row_id.clone()));
                    latest.get().0.land(landing, cx);
                }
            });
        let mut body = el(&STYLES, "body");
        if let Some(grip) = &says.grip {
            let menu = GripMenu {
                id: menu_id(id, row_id),
                row: row_id.clone(),
                says: grip.clone(),
                state: state.clone(),
                grips: self.grips.clone(),
                latest: self.latest.clone(),
            };
            let kept_as = SharedString::from(format!("kept-grip-{row_id}"));
            body = body.element(css::kept(kept_as, grip.clone(), move |_, _| menu.kit()));
        }
        let body = body.element((self.line.render)(row_id, says.index + 1, window, cx));
        let head = self.head.as_ref().map(|head| head(window, cx));
        let mut item = el(&STYLES, "item")
            .when(head.is_some(), |item| item.class(&STYLES, "headed"))
            .when(says.lifted, |item| item.class(&STYLES, "lifted"))
            .when(says.settling, |item| item.class(&STYLES, "settling"))
            .tag("li")
            .state(Css::Hover, pointed)
            // The same row as it lifts and lands, whatever its classes say.
            .id((id.clone(), SharedString::from(format!("item-{row_id}"))))
            .attr("data-row", row_id.clone())
            .attr("data-move", row_id.clone())
            .on(host)
            .observed()
            .when_some(head, |item, head| {
                item.child(el(&STYLES, "head").element(head))
            })
            .child(body);
        if says.shift != 0. {
            item = item.style("transform", format!("translateY({}px)", says.shift));
        }
        item.into_any_element()
    }
}

/// What a row's grip and its menu are drawn from: drawn again only as this isn't what it was, so a row dragged past the
/// others draws none of theirs.
#[derive(Clone, PartialEq)]
struct GripSays {
    title: SharedString,
    remade: usize,
    fresh: bool,
    open: bool,
    /// Where each of its moves puts it (to the front, up, down, to the back), and whether that moves it; none where
    /// nothing moves. While the menu is shut, each does.
    goes: Option<[(usize, bool); 4]>,
    /// How many items are offered after them.
    more: usize,
}

/// The grip of a row and the menu it opens.
struct GripMenu {
    id: ElementId,
    row: SharedString,
    says: GripSays,
    state: Entity<State>,
    grips: Grips,
    latest: Latest<(Rc<Ctx>, Option<NextLineMore>)>,
}

impl GripMenu {
    fn kit(&self) -> Menu {
        let text = &words().kit.board.next_line;
        let (row, state) = (&self.row, &self.state);
        let grip = Grip {
            id: (self.id.clone(), "grip").into(),
            label: SharedString::from(text.grip(&self.says.title)),
            on_click: Rc::new({
                let (state, row) = (state.clone(), row.clone());
                move |_, window: &mut Window, cx: &mut App| {
                    state.update(cx, |kept, _| kept.menu = Some(row.clone()));
                    window.refresh();
                }
            }),
            grips: self.grips.clone(),
            row: row.clone(),
            remade: self.says.remade,
            fresh: self.says.fresh,
            opening: None,
        };
        let mut menu = Menu::new(self.id.clone(), grip, text.menu)
            .placement(Placement::Below)
            .align(Align::Start)
            .open(self.says.open)
            .on_open_change({
                let (state, row) = (state.clone(), row.clone());
                move |open, window, cx| {
                    // Opened by its click, which a drag from it doesn't make, rather than by the press that may start one.
                    if open && !window.last_input_was_keyboard() {
                        return;
                    }
                    state.update(cx, |kept, _| {
                        kept.menu = open.then(|| row.clone());
                    });
                    window.refresh();
                }
            });
        if let Some([front, up, down, back]) = self.says.goes {
            let item = |words: &'static str, (to, moves): (usize, bool)| {
                let (latest, row) = (self.latest.clone(), row.clone());
                MenuItem::new(words).disabled(!moves).on_select(
                    move |_, _: &mut Window, cx: &mut App| latest.get().0.move_row(&row, to, cx),
                )
            };
            menu = menu
                .child(item(text.front, front).icon(IconName::Up))
                .child(item(text.up, up))
                .child(item(text.down, down))
                .child(item(text.back, back).icon(IconName::Down));
        }
        let (_, more) = self.latest.get();
        let more = more.map(|more| more(row)).unwrap_or_default();
        if self.says.goes.is_some() && !more.is_empty() {
            menu = menu.child(MenuSeparator::new());
        }
        for item in more {
            menu = menu.child(item);
        }
        menu
    }
}

fn menu_id(id: &ElementId, row: &SharedString) -> ElementId {
    (id.clone(), SharedString::from(format!("menu-{row}"))).into()
}

/// Listens to the window while the line paints: the press that may start a drag, the moves that follow, the release
/// that ends it, Escape that puts the row back, and a frame at a time the lane scrolling at its edge.
fn hear(
    ctx: &Rc<Ctx>,
    state: &Entity<State>,
    scroller: Option<&ScrollHandle>,
    list: Bounds<Pixels>,
    window: &mut Window,
) {
    let scrolled = |scroller: Option<&ScrollHandle>| match scroller {
        Some(handle) => -f32::from(handle.offset().y),
        None => 0.,
    };
    let room = move |scroller: Option<&ScrollHandle>| match scroller {
        Some(handle) => handle.bounds(),
        None => list,
    };
    let at = |position: gpui_kit::Point<Pixels>| f32::from(position.y);

    window.on_mouse_event({
        let (state, scroller) = (state.clone(), scroller.cloned());
        move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                return;
            }
            let kept = state.read(cx);
            // A menu, or a press outside the line, isn't a press on a row; nor can one be moved before all are there.
            if kept.menu.is_some() || kept.came < kept.order.len() {
                return;
            }
            let layout = kept.layout.clone();
            let layout = layout.borrow();
            // A row's grip stands in the lane's margin, which is still the row: a press there takes it.
            let Some((id, _)) = layout.items.iter().find(|(_, bounds)| {
                event.position.y >= bounds.top()
                    && event.position.y < bounds.bottom()
                    && event.position.x >= bounds.left() - px(GRIP_MARGIN)
                    && event.position.x < bounds.right()
            }) else {
                return;
            };
            let items: Vec<Bounds<Pixels>> =
                layout.items.iter().map(|(_, bounds)| *bounds).collect();
            let (id, scroll, room) = (
                id.clone(),
                scrolled(scroller.as_ref()),
                room(scroller.as_ref()),
            );
            drop(layout);
            state.update(cx, |kept, _| {
                kept.reorder
                    .press(&id, at(event.position), &items, room, scroll)
            });
            window.refresh();
        }
    });
    window.on_mouse_event({
        let (ctx, state, scroller) = (ctx.clone(), state.clone(), scroller.cloned());
        move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let held = event.pressed_button == Some(MouseButton::Left);
            let moved = state.update(cx, |kept, _| kept.reorder.moved(at(event.position), held));
            match moved {
                Moved::Nothing => {}
                Moved::Dragging => {
                    if !state.read(cx).scrolling {
                        state.update(cx, |kept, _| kept.scrolling = true);
                        scroll_at_edge(state.clone(), scroller.clone(), None, window);
                    }
                    // Escape puts the row back, wherever the focus is: heard for as long as it is dragged.
                    if state.read(cx).escape.is_none() {
                        let (ctx, kept) = (ctx.clone(), state.clone());
                        // The app hears every window's keys: another's Escape is its own.
                        let here = window.window_handle();
                        let sub = cx.intercept_keystrokes(move |event, window, cx| {
                            if event.keystroke.key != "escape" || window.window_handle() != here {
                                return;
                            }
                            if kept.read(cx).reorder.dragging().is_none() {
                                kept.update(cx, |kept, _| kept.escape = None);
                                return;
                            }
                            cx.stop_propagation();
                            let reduced = reduced_motion(cx);
                            let release =
                                kept.update(cx, |kept, _| kept.reorder.release(false, reduced));
                            ctx.released(release, cx);
                            window.refresh();
                        });
                        state.update(cx, |kept, _| kept.escape = Some(sub));
                    }
                    clear_selection(window);
                    window.refresh();
                }
                Moved::Ended => {
                    // Its release was missed: it settles back where it was taken from.
                    let settling = state
                        .read(cx)
                        .reorder
                        .dragging()
                        .is_some_and(|drag| drag.settling);
                    if settling {
                        ctx.settle_row(LAND, cx);
                    }
                    window.refresh();
                }
            }
        }
    });
    window.on_mouse_event({
        let (ctx, state) = (ctx.clone(), state.clone());
        move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                return;
            }
            let reduced = reduced_motion(cx);
            let release = state.update(cx, |kept, _| kept.reorder.release(true, reduced));
            // The click that ends a drag reaches nothing.
            if ctx.released(release, cx) {
                cx.stop_propagation();
            }
            window.refresh();
        }
    });
}

/// While a row is dragged, the lane scrolls as the pointer is held at its edge: a step a frame, from the next on.
fn scroll_at_edge(
    state: Entity<State>,
    scroller: Option<ScrollHandle>,
    last: Option<Instant>,
    window: &mut Window,
) {
    window.on_next_frame(move |window, cx| {
        if state.read(cx).reorder.dragging().is_none() {
            state.update(cx, |kept, _| kept.scrolling = false);
            return;
        }
        let by =
            (scroller.as_ref()).map_or(0., |handle| state.read(cx).reorder.edge(handle.bounds()));
        let at = now(cx);
        // Nor for one drawn ahead of when it shows, as a test's may be: that frame is still to come.
        let ahead = at.saturating_duration_since(heard(cx)) > SAME_FRAME;
        let taken = last.is_some_and(|last| at.saturating_duration_since(last) <= SAME_FRAME);
        let steps = by != 0. && !ahead && !taken;
        if let Some(handle) = &scroller
            && steps
        {
            let was = handle.offset();
            // The row held is placed by where the lane stood as the step began, as React draws it: a step behind while
            // the lane goes, and under the pointer once it stops.
            state.update(cx, |kept, _| kept.reorder.scrolled(-f32::from(was.y)));
            let to = (was.y - px(by)).clamp(-handle.max_offset().y, px(0.));
            if to != was.y {
                handle.set_offset(point(was.x, to));
            }
            // The pointer held still away from the edge, nothing moves, and nothing is drawn.
            cx.notify(state.entity_id());
        }
        scroll_at_edge(state, scroller, if steps { Some(at) } else { last }, window);
    });
}

/// The rows React takes out of the document and puts back where they go as the line drawn as `was` becomes `now`: each
/// that stood before one it now stands after.
fn put_back(was: &[SharedString], now: &[SharedString]) -> HashSet<SharedString> {
    let mut last = 0;
    let mut moved = HashSet::new();
    for row in now {
        let Some(at) = was.iter().position(|one| one == row) else {
            continue;
        };
        if at < last {
            moved.insert(row.clone());
        }
        last = last.max(at);
    }
    moved
}

/// Two draws no further apart than this are one frame's: the lane takes one step for them.
const SAME_FRAME: Duration = Duration::from_micros(100);

/// The words under a dragged row are not for selecting.
fn clear_selection(_: &mut Window) {}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        collections::HashMap,
        rc::Rc,
        time::Duration,
    };

    #[test]
    fn a_long_line_shows_its_first_rows_and_has_the_rest_some_at_a_time() {
        let first = coming(60, 0, false, false, 900.);
        assert_eq!(first, 15);
        assert_eq!(coming(60, first, false, false, 900.), 15, "none are due");
        let mut came = first;
        let times: Vec<usize> = std::iter::from_fn(|| {
            (came < 60).then(|| {
                came = coming(60, came, true, false, 900.);
                came
            })
        })
        .collect();
        assert_eq!(times, [25, 35, 45, 55, 60]);
        assert_eq!(coming(20, 0, false, false, 900.), 20);
        assert_eq!(coming(60, 0, false, true, 900.), 60);
    }

    /// Its rows still to come wait for what moves, as the page the line is on: no frame of that has the time for them.
    #[test]
    fn the_rows_still_to_come_wait_for_nothing_to_move() {
        let ids: Vec<String> = (0..60).map(|at| format!("t{at}")).collect();
        let rig = Rig::new(&ids.iter().map(String::as_str).collect::<Vec<_>>());
        let mut app = app();
        let line = rig.drawn();
        let moves = Rc::new(Cell::new(true));
        let moving = moves.clone();
        let cx = open(&mut app, move |window, cx| {
            if moving.get() {
                window.request_animation_frame();
            }
            line(window, cx)
        });
        let rows = |cx: &mut gpui_kit::VisualTestContext| {
            let nodes = cx.update(|window, _| althar_kit::observe::nodes(window));
            (nodes.iter())
                .filter(|one| {
                    one.node
                        .label()
                        .is_some_and(|name| name.starts_with("Open t"))
                })
                .count()
        };
        let first = rows(cx);
        assert!((10..60).contains(&first), "{first}");
        for _ in 0..20 {
            after(Duration::from_millis(16), cx);
        }
        assert_eq!(rows(cx), first, "it moves yet");
        moves.set(false);
        for _ in 0..20 {
            after(Duration::from_millis(100), cx);
        }
        assert_eq!(rows(cx), 60);
    }

    #[test]
    fn a_row_that_goes_after_one_it_stood_before_is_put_back() {
        let line = |ids: &str| -> Vec<gpui_kit::SharedString> {
            ids.chars().map(|id| id.to_string().into()).collect()
        };
        let back = |now: &str| {
            let mut back: Vec<_> = super::put_back(&line("abc"), &line(now))
                .into_iter()
                .collect();
            back.sort();
            back
        };
        assert_eq!(back("abc"), line(""));
        assert_eq!(back("bca"), line("a"));
        assert_eq!(back("cab"), line("ab"));
        assert_eq!(back("bcda"), line("a"));
    }

    use althar_kit::{
        observe::{Node, Observe as _},
        primitives::MenuItem,
    };
    use gpui_kit::{
        AnyElement, App, InteractiveElement as _, IntoElement as _, Modifiers, MouseButton,
        ParentElement as _, Point, Role, ScrollHandle, SharedString,
        StatefulInteractiveElement as _, Styled as _, VisualTestContext, Window, div, point, px,
    };

    use super::{
        LAND, MoveAnswer, NextLine, NextLineProps, NextLineRow, NextLineSplit, SETTLE, coming,
    };
    use crate::harness::{after, app, click, frame, keys, open};

    const PLAIN: Modifiers = Modifiers {
        control: false,
        alt: false,
        shift: false,
        platform: false,
        function: false,
    };

    /// What a test draws the line from, and what it hears of it.
    #[derive(Clone)]
    struct Rig {
        rows: Rc<RefCell<Vec<NextLineRow>>>,
        /// A row's height, 40 where not said.
        heights: Rc<RefCell<HashMap<String, f32>>>,
        moves: Rc<RefCell<Vec<(String, usize)>>>,
        answers: Rc<RefCell<Vec<MoveAnswer>>>,
        opened: Rc<RefCell<Vec<String>>>,
        /// Moves answer with a promise the test gives.
        promises: bool,
        /// Without a way to move them.
        fixed: bool,
        split: Option<NextLineSplit>,
        heads: Vec<(&'static str, &'static str)>,
        more: Option<&'static str>,
        scroller: Option<ScrollHandle>,
        shown: Rc<Cell<bool>>,
        /// Each row's grip's focus, taken as the line is drawn.
        grips: super::Grips,
    }

    fn row(id: &str) -> NextLineRow {
        NextLineRow {
            id: id.to_string().into(),
            title: format!("Task {id}").into(),
            group: None,
        }
    }

    impl Rig {
        fn new(ids: &[&str]) -> Rig {
            Rig {
                rows: Rc::new(RefCell::new(ids.iter().map(|id| row(id)).collect())),
                heights: Rc::default(),
                moves: Rc::default(),
                answers: Rc::default(),
                opened: Rc::default(),
                promises: false,
                fixed: false,
                split: None,
                heads: Vec::new(),
                more: None,
                scroller: None,
                shown: Rc::new(Cell::new(true)),
                grips: Rc::default(),
            }
        }

        fn promising(mut self) -> Rig {
            self.promises = true;
            self
        }

        fn set(&self, ids: &[&str]) {
            *self.rows.borrow_mut() = ids.iter().map(|id| row(id)).collect();
        }

        /// Rows given their groups.
        fn grouped(&self, rows: &[(&str, &str)]) {
            *self.rows.borrow_mut() = rows
                .iter()
                .map(|(id, group)| NextLineRow {
                    group: Some(group.to_string().into()),
                    ..row(id)
                })
                .collect();
        }

        fn height(&self, id: &str, height: f32) {
            self.heights.borrow_mut().insert(id.to_string(), height);
        }

        fn drawn(&self) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
            let rig = self.clone();
            move |_, _| {
                if !rig.shown.get() {
                    return div().into_any_element();
                }
                let (heights, opened) = (rig.heights.clone(), rig.opened.clone());
                let mut line = NextLine::new(
                    "line",
                    NextLineProps {
                        rows: rig.rows.borrow().clone(),
                        split: rig.split.clone(),
                    },
                    move |id, place, _, _| {
                        let height = heights.borrow().get(id).copied().unwrap_or(40.);
                        let opened = opened.clone();
                        let name = id.to_string();
                        div()
                            .h(px(height))
                            .w(px(300.))
                            .flex()
                            .child(
                                div()
                                    .id(SharedString::from(format!("p-{id}")))
                                    .role(Role::Paragraph)
                                    .aria_label(format!("{place}: Task {id}"))
                                    .w(px(180.))
                                    .h_full()
                                    .observe(),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("open-{id}")))
                                    .role(Role::Button)
                                    .aria_label(format!("Open {id}"))
                                    .on_click(move |_, _, _| opened.borrow_mut().push(name.clone()))
                                    .w(px(100.))
                                    .h_full()
                                    .observe(),
                            )
                            .into_any_element()
                    },
                );
                line = line.grips(rig.grips.clone());
                if !rig.fixed {
                    let (moves, answers, promises) =
                        (rig.moves.clone(), rig.answers.clone(), rig.promises);
                    line = line.on_move(move |id, to, _| {
                        moves.borrow_mut().push((id.to_string(), to));
                        promises.then(|| {
                            let answer = MoveAnswer::new();
                            answers.borrow_mut().push(answer.clone());
                            answer
                        })
                    });
                }
                for &(group, words) in &rig.heads {
                    line = line.head(group, move |_, _| {
                        div()
                            .id(SharedString::from(format!("head-{words}")))
                            .role(Role::Heading)
                            .aria_label(words)
                            .h(px(20.))
                            .observe()
                            .into_any_element()
                    });
                }
                if let Some(label) = rig.more {
                    let picked = rig.opened.clone();
                    line = line.more(move |id| match id == "b" {
                        true => {
                            let picked = picked.clone();
                            vec![MenuItem::new(label).on_select(move |_, _, _| {
                                picked.borrow_mut().push(format!("{label} b"))
                            })]
                        }
                        false => Vec::new(),
                    });
                }
                if let Some(scroller) = &rig.scroller {
                    line = line.scroller(scroller.clone());
                    return div()
                        .id("lane")
                        .h(px(200.))
                        .overflow_y_scroll()
                        .track_scroll(scroller)
                        .child(line)
                        .into_any_element();
                }
                line.into_any_element()
            }
        }
    }

    /// The nodes of a role, in the order the tree has them.
    fn of(role: Role, cx: &mut VisualTestContext) -> Vec<Node> {
        // What the window drew as it settled (a menu shutting draws it again) is read once, from a frame of its own.
        frame(cx);
        raw(role, cx)
    }

    /// The nodes of a role the last frame drew, with no frame of ours: positions read mid-drag.
    fn raw(role: Role, cx: &mut VisualTestContext) -> Vec<Node> {
        crate::harness::nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == role)
            .collect()
    }

    fn named(role: Role, name: &str, cx: &mut VisualTestContext) -> Node {
        of(role, cx)
            .into_iter()
            .find(|node| node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a {role:?} named {name}"))
    }

    /// The rows' words, in the order the line draws them.
    fn shown(cx: &mut VisualTestContext) -> Vec<String> {
        of(Role::Paragraph, cx)
            .iter()
            .filter_map(|node| node.node.label().map(str::to_string))
            .collect()
    }

    fn texts(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    /// Where a row's words are drawn, as the line has it now.
    fn at(id: &str, cx: &mut VisualTestContext) -> Point<gpui_kit::Pixels> {
        raw(Role::Paragraph, cx)
            .into_iter()
            .find(|node| {
                node.node
                    .label()
                    .is_some_and(|label| label.ends_with(&format!("Task {id}")))
            })
            .unwrap_or_else(|| panic!("row {id}"))
            .bounds
            .center()
    }

    fn top_of(id: &str, cx: &mut VisualTestContext) -> f32 {
        f32::from(
            raw(Role::Paragraph, cx)
                .into_iter()
                .find(|node| {
                    node.node
                        .label()
                        .is_some_and(|label| label.ends_with(&format!("Task {id}")))
                })
                .unwrap_or_else(|| panic!("row {id}"))
                .bounds
                .top(),
        )
    }

    fn press(position: Point<gpui_kit::Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(position, MouseButton::Left, PLAIN);
        frame(cx);
    }

    fn drag_to(position: Point<gpui_kit::Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(position, MouseButton::Left, PLAIN);
        frame(cx);
    }

    fn release(position: Point<gpui_kit::Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_up(position, MouseButton::Left, PLAIN);
        frame(cx);
    }

    fn settle(cx: &mut VisualTestContext) {
        after(LAND + Duration::from_millis(1), cx);
    }

    /// `to` px below where `point` is.
    fn below(point: Point<gpui_kit::Pixels>, by: f32) -> Point<gpui_kit::Pixels> {
        gpui_kit::point(point.x, point.y + px(by))
    }

    /// Presses a row's own part, or its grip.
    fn grip_of(id: &str, cx: &mut VisualTestContext) -> Point<gpui_kit::Pixels> {
        named(Role::Button, &format!("Move Task {id} in the line"), cx)
            .bounds
            .center()
    }

    fn focus_grip(rig: &Rig, id: &str, cx: &mut VisualTestContext) {
        let handle = rig.grips.borrow()[&SharedString::from(id.to_string())].clone();
        cx.update(|window, cx| handle.focus(window, cx));
        frame(cx);
    }

    fn focused_grip(rig: &Rig, id: &str, cx: &mut VisualTestContext) -> bool {
        let handle = rig.grips.borrow()[&SharedString::from(id.to_string())].clone();
        cx.update(|window, _| handle.is_focused(window))
    }

    /// Moves a row from its grip's menu.
    fn move_from_menu(rig: &Rig, id: &str, to: &str, cx: &mut VisualTestContext) {
        focus_grip(rig, id, cx);
        keys("enter", cx);
        after(Duration::from_millis(300), cx);
        assert_eq!(
            of(Role::Menu, cx)
                .iter()
                .filter_map(|menu| menu.node.label().map(str::to_string))
                .collect::<Vec<_>>(),
            texts(&["Move in the line"])
        );
        let at = named(Role::MenuItem, to, cx).bounds.center();
        click(at, cx);
        after(Duration::from_millis(300), cx);
    }

    fn say(answer: &MoveAnswer, ok: bool, cx: &mut VisualTestContext) {
        cx.update(|_, cx| match ok {
            true => answer.acknowledge(cx),
            false => answer.refuse(cx),
        });
        frame(cx);
    }

    /// How far each row stands from where the line puts it.
    fn base(ids: &[&str], cx: &mut VisualTestContext) -> Vec<f32> {
        ids.iter().map(|id| top_of(id, cx)).collect()
    }

    /// The rows headed, by their words.
    fn headed(cx: &mut VisualTestContext) -> Vec<String> {
        let mut heads = Vec::new();
        let mut waiting = false;
        for node in crate::harness::nodes(cx) {
            match node.node.role() {
                Role::Heading => waiting = true,
                Role::Paragraph if waiting => {
                    heads.push(node.node.label().unwrap_or_default().to_string());
                    waiting = false;
                }
                _ => {}
            }
        }
        heads
    }

    // ---- NextLine.test.tsx: the line up next, put in the person's order ----

    #[test]
    fn shows_a_move_at_once_and_the_runtimes_line_once_it_says_it() {
        let rig = Rig::new(&["a", "b", "c"]).promising();
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        move_from_menu(&rig, "c", "Move to the front of the line", cx);
        assert_eq!(*rig.moves.borrow(), vec![("c".to_string(), 0)]);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
        say(&rig.answers.borrow()[0], true, cx);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
        rig.set(&["c", "a", "b"]);
        frame(cx);
        // Then put back the oldest first, as the runtime says.
        rig.set(&["a", "b", "c"]);
        frame(cx);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task b", "3: Task c"]));
    }

    #[test]
    fn goes_back_where_the_runtime_refuses_the_move() {
        let rig = Rig::new(&["a", "b", "c"]).promising();
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        move_from_menu(&rig, "c", "Move up", cx);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task c", "3: Task b"]));
        say(&rig.answers.borrow()[0], false, cx);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task b", "3: Task c"]));
    }

    #[test]
    fn follows_the_runtime_once_it_acknowledged_the_move_though_a_task_joined_before_it_said_the_new_order()
     {
        let rig = Rig::new(&["a", "b", "c"]).promising();
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        move_from_menu(&rig, "c", "Move to the front of the line", cx);
        // One joins before the runtime says the order put: it goes at the end, the order put kept.
        rig.set(&["a", "b", "c", "d"]);
        frame(cx);
        assert_eq!(
            shown(cx),
            texts(&["1: Task c", "2: Task a", "3: Task b", "4: Task d"])
        );
        say(&rig.answers.borrow()[0], true, cx);
        assert_eq!(
            shown(cx),
            texts(&["1: Task c", "2: Task a", "3: Task b", "4: Task d"])
        );
        rig.set(&["c", "a", "b", "d"]);
        frame(cx);
        // The runtime's line now rules: the person put it back to the oldest first.
        rig.set(&["a", "b", "c", "d"]);
        frame(cx);
        assert_eq!(
            shown(cx),
            texts(&["1: Task a", "2: Task b", "3: Task c", "4: Task d"])
        );
    }

    #[test]
    fn follows_the_runtime_shortly_after_it_acknowledged_the_move_though_its_line_never_changed() {
        let rig = Rig::new(&["a", "b", "c"]).promising();
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        move_from_menu(&rig, "c", "Move to the front of the line", cx);
        rig.set(&["a", "b", "c", "d"]);
        frame(cx);
        say(&rig.answers.borrow()[0], true, cx);
        // The move and a reset to the oldest first came in one fetch: the line given is as it was at the
        // acknowledgement.
        rig.set(&["a", "b", "c", "d"]);
        frame(cx);
        assert_eq!(
            shown(cx),
            texts(&["1: Task c", "2: Task a", "3: Task b", "4: Task d"])
        );
        after(SETTLE, cx);
        assert_eq!(
            shown(cx),
            texts(&["1: Task a", "2: Task b", "3: Task c", "4: Task d"])
        );
    }

    #[test]
    fn follows_the_runtime_once_it_acknowledged_the_move_though_one_left_before_it_said_the_new_order()
     {
        let rig = Rig::new(&["a", "b", "c"]).promising();
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        move_from_menu(&rig, "c", "Move to the front of the line", cx);
        // The oldest starts before the runtime says the order put.
        rig.set(&["b", "c"]);
        frame(cx);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task b"]));
        say(&rig.answers.borrow()[0], true, cx);
        // The runtime's next word: the person moved b first from its own view.
        rig.set(&["b", "c", "e"]);
        frame(cx);
        assert_eq!(shown(cx), texts(&["1: Task b", "2: Task c", "3: Task e"]));
    }

    // ---- the line up next, moving as a whole ----

    #[test]
    fn slides_a_row_moved_by_key_to_its_place_and_back_where_the_move_is_refused() {
        let rig = Rig::new(&["a", "b", "c"]).promising();
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let (a, b) = (top_of("a", cx), top_of("b", cx));
        focus_grip(&rig, "a", cx);
        keys("alt-shift-down", cx);
        assert_eq!(shown(cx), texts(&["1: Task b", "2: Task a", "3: Task c"]));
        // Each row is drawn where it stood, and slides to where the line has it.
        assert!(
            top_of("a", cx) < b - 1.0 + (b - a),
            "a starts from its own place"
        );
        assert!(
            (top_of("a", cx) - a).abs() < 1.0,
            "a is still where it stood"
        );
        assert!(
            (top_of("b", cx) - b).abs() < 1.0,
            "b is still where it stood"
        );
        after(Duration::from_millis(600), cx);
        assert!((top_of("b", cx) - a).abs() < 1.5, "b is in a's place");
        assert!((top_of("a", cx) - b).abs() < 1.5, "a is in b's place");
        say(&rig.answers.borrow()[0], false, cx);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task b", "3: Task c"]));
        assert!(
            (top_of("a", cx) - b).abs() < 1.0,
            "a starts back from where it stood"
        );
        after(Duration::from_millis(600), cx);
        assert!((top_of("a", cx) - a).abs() < 1.5, "a is home");
    }

    // ---- the line up next, its first rows apart by their place ----

    #[test]
    fn heads_the_rows_past_the_first_ones_and_the_heading_stays_at_that_place_when_a_row_is_moved_past_it()
     {
        let mut rig = Rig::new(&["a", "b", "c"]).promising();
        rig.grouped(&[("a", "waiting"), ("b", "waiting"), ("c", "waiting")]);
        rig.split = Some(NextLineSplit {
            group: "waiting".into(),
            first: 2,
            rest: "after".into(),
        });
        rig.heads = vec![("after", "After")];
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        assert_eq!(headed(cx), texts(&["3: Task c"]));
        // The last put first: the row that was second goes past the first two, under the heading.
        move_from_menu(&rig, "c", "Move to the front of the line", cx);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
        assert_eq!(headed(cx), texts(&["3: Task b"]));
    }

    // ---- the line up next, across its groups ----

    #[test]
    fn heads_the_first_of_a_group_after_anothers_and_moves_a_row_across_them() {
        let mut rig = Rig::new(&["a", "b", "p"]);
        rig.grouped(&[("a", "waiting"), ("b", "waiting"), ("p", "planned")]);
        rig.heads = vec![("planned", "Planned")];
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        assert_eq!(headed(cx), texts(&["3: Task p"]));
        move_from_menu(&rig, "p", "Move to the front of the line", cx);
        assert_eq!(*rig.moves.borrow(), vec![("p".to_string(), 0)]);
        assert_eq!(shown(cx), texts(&["1: Task p", "2: Task a", "3: Task b"]));
        assert_eq!(headed(cx), Vec::<String>::new());
    }

    #[test]
    fn offers_more_than_moves_in_a_rows_menu_after_them_and_a_grip_for_it_though_nothing_moves() {
        let mut rig = Rig::new(&["a", "b", "p"]);
        rig.grouped(&[("a", "waiting"), ("b", "waiting"), ("p", "planned")]);
        rig.more = Some("Cancel this turn");
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        move_from_menu(&rig, "b", "Cancel this turn", cx);
        assert_eq!(*rig.opened.borrow(), texts(&["Cancel this turn b"]));

        let mut alone = Rig::new(&["b"]);
        alone.fixed = true;
        alone.more = Some("Cancel this turn");
        let mut app = crate::harness::app();
        let cx = open(&mut app, alone.drawn());
        focus_grip(&alone, "b", cx);
        keys("enter", cx);
        after(Duration::from_millis(300), cx);
        let menu: Vec<String> = of(Role::MenuItem, cx)
            .iter()
            .filter_map(|item| item.node.label().map(str::to_string))
            .collect();
        assert_eq!(menu, texts(&["Cancel this turn"]));
    }

    // ---- NextLineDrag.test.tsx: dragging a row up next ----

    /// A press on `id`, `by` px on, and the drag's frames.
    fn pull(id: &str, by: f32, cx: &mut VisualTestContext) -> Point<gpui_kit::Pixels> {
        let from = at(id, cx);
        press(from, cx);
        drag_to(below(from, by), cx);
        after(Duration::from_millis(300), cx);
        below(from, by)
    }

    #[test]
    fn lifts_a_row_pressed_by_its_grip_though_the_pointer_leaves_the_row_before_it_has_gone_far_enough()
     {
        let rig = Rig::new(&["a", "b", "c", "d"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c", "d"], cx);
        let grip = grip_of("d", cx);
        press(grip, cx);
        // Up and off the row at once, into the lane's margin.
        drag_to(point(px(-10.), grip.y - px(40.)), cx);
        // The others give way by its height, the rule over it too, as Chromium measures it.
        let pitch = 41.;
        after(Duration::from_millis(300), cx);
        assert!(top_of("d", cx) < tops[3], "the row follows");
        drag_to(point(px(-10.), px(-200.)), cx);
        after(Duration::from_millis(300), cx);
        assert!(
            (top_of("a", cx) - (tops[0] + pitch)).abs() < 1.0,
            "a gives way"
        );
        release(point(px(-10.), px(-200.)), cx);
        settle(cx);
        assert_eq!(*rig.moves.borrow(), vec![("d".to_string(), 0)]);
    }

    #[test]
    fn follows_a_press_no_longer_once_the_line_is_gone() {
        let rig = Rig::new(&["a", "b", "c", "d"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c", "d"], cx);
        let grip = grip_of("d", cx);
        press(grip, cx);
        rig.shown.set(false);
        frame(cx);
        drag_to(point(px(-10.), px(0.)), cx);
        rig.shown.set(true);
        frame(cx);
        release(point(px(-10.), px(0.)), cx);
        settle(cx);
        assert!(rig.moves.borrow().is_empty());
        assert_eq!(base(&["a", "b", "c", "d"], cx), tops);
    }

    #[test]
    fn lifts_the_row_with_the_pointer_the_others_giving_way_and_lands_it_where_it_is_let_go() {
        let rig = Rig::new(&["a", "b", "c", "d"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c", "d"], cx);
        let pitch = tops[1] - tops[0];
        let from = at("a", cx);
        press(from, cx);
        drag_to(below(from, 90.), cx);
        after(Duration::from_millis(300), cx);
        // The row follows the pointer; the document keeps its order, and only the shifts say where each would be.
        assert_eq!(
            shown(cx),
            texts(&["1: Task a", "2: Task b", "3: Task c", "4: Task d"])
        );
        assert!((top_of("a", cx) - (tops[0] + 90.)).abs() < 0.5);
        // Past the middles of b and c: they give way by a row.
        assert!((top_of("b", cx) - (tops[1] - pitch)).abs() < 0.5);
        assert!((top_of("c", cx) - (tops[2] - pitch)).abs() < 0.5);
        assert!((top_of("d", cx) - tops[3]).abs() < 0.5);
        drag_to(below(from, -15.), cx);
        after(Duration::from_millis(300), cx);
        assert!((top_of("a", cx) - tops[0]).abs() < 0.5);
        assert!((top_of("b", cx) - tops[1]).abs() < 0.5);
        drag_to(below(from, 150.), cx);
        after(Duration::from_millis(300), cx);
        assert!((top_of("d", cx) - (tops[3] - pitch)).abs() < 0.5);
        release(below(from, 150.), cx);
        // Let go, it settles into the place it lands in, the others where they are, and the line is told after.
        assert!((top_of("a", cx) - (tops[0] + 3. * pitch)).abs() < 0.5);
        assert!(rig.moves.borrow().is_empty());
        settle(cx);
        assert_eq!(*rig.moves.borrow(), vec![("a".to_string(), 3)]);
        assert_eq!(
            shown(cx),
            texts(&["1: Task b", "2: Task c", "3: Task d", "4: Task a"])
        );
        assert_eq!(
            base(&["b", "c", "d", "a"], cx),
            vec![tops[0], tops[1], tops[2], tops[3]]
        );
        // Nothing follows the pointer once it is let go.
        drag_to(below(from, 10.), cx);
        assert_eq!(
            base(&["b", "c", "d", "a"], cx),
            vec![tops[0], tops[1], tops[2], tops[3]]
        );
    }

    /// What is in a row that neither is held nor makes way, as its card, is drawn for none of a drag: not as the one held is
    /// taken, nor as it is put.
    #[test]
    fn a_row_taken_and_put_draws_what_is_in_none_that_stays() {
        let drawn = Rc::new(RefCell::new(Vec::<String>::new()));
        let told = drawn.clone();
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let told = told.clone();
            let rows = ["a", "b", "c", "d", "e", "f"].map(row).to_vec();
            let line = NextLine::new(
                "line",
                NextLineProps { rows, split: None },
                move |id, _, _, _| {
                    let (told, id) = (told.clone(), id.to_string());
                    let kept_as = SharedString::from(format!("card-{id}"));
                    althar_kit::css::kept(kept_as, (), move |_, _| {
                        told.borrow_mut().push(id.clone());
                        div()
                            .id(SharedString::from(format!("p-{id}")))
                            .role(Role::Paragraph)
                            .aria_label(format!("Task {id}"))
                            .h(px(40.))
                            .w(px(300.))
                            .observe()
                    })
                    .into_any_element()
                },
            );
            line.on_move(|_, _, _| None).into_any_element()
        });
        let from = at("a", cx);
        settle(cx);
        press(from, cx);
        drawn.borrow_mut().clear();
        cx.simulate_mouse_move(below(from, 90.), MouseButton::Left, PLAIN);
        for _ in 0..4 {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        cx.simulate_mouse_move(from, MouseButton::Left, PLAIN);
        cx.simulate_mouse_up(from, MouseButton::Left, PLAIN);
        for _ in 0..40 {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        let others: Vec<_> = (drawn.borrow().iter())
            .filter(|one| one.as_str() > "c")
            .cloned()
            .collect();
        assert!(others.is_empty(), "{others:?}");
        assert!(
            drawn.borrow().iter().any(|one| one == "a"),
            "the one held is"
        );
    }

    /// Given again, as what the line is in is drawn, a row is drawn only where what it is told by changed.
    #[test]
    fn a_line_given_again_draws_the_rows_told_of_something_else() {
        let drawn = Rc::new(RefCell::new(Vec::<String>::new()));
        let says = Rc::new(Cell::new(0));
        let (told, now) = (drawn.clone(), says.clone());
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let (told, now) = (told.clone(), now.get());
            let rows = ["a", "b", "c"].map(row).to_vec();
            NextLine::new(
                "line",
                NextLineProps { rows, split: None },
                move |id, _, _, _| {
                    told.borrow_mut().push(id.to_string());
                    div().h(px(40.)).w(px(300.)).into_any_element()
                },
            )
            .told_by(move |id, place| (place, (id == "b").then_some(now)))
            .into_any_element()
        });
        let mut again = || {
            drawn.borrow_mut().clear();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            drawn.borrow().clone()
        };
        again();
        assert!(again().is_empty());
        says.set(1);
        assert_eq!(again(), ["b"]);
    }

    #[test]
    fn gives_way_by_the_height_of_the_row_held_and_settles_by_the_heights_of_those_it_passes() {
        let rig = Rig::new(&["a", "b", "c", "d"]);
        rig.height("b", 90.);
        rig.height("c", 60.);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c", "d"], cx);
        let from = at("a", cx);
        press(from, cx);
        // a's leading edge (40 tall) passes b's middle but not c's.
        drag_to(below(from, 80.), cx);
        after(Duration::from_millis(300), cx);
        assert!((top_of("a", cx) - (tops[0] + 80.)).abs() < 0.5);
        assert!((top_of("b", cx) - (tops[1] - 41.)).abs() < 0.5);
        assert!((top_of("c", cx) - tops[2]).abs() < 0.5);
        drag_to(below(from, 150.), cx);
        after(Duration::from_millis(300), cx);
        assert!((top_of("c", cx) - (tops[2] - 41.)).abs() < 0.5);
        release(below(from, 150.), cx);
        // It glides there from where it was let go. Its bottom edge ends where c's does: b and c, 150 pixels and their
        // rules, above it.
        assert!((top_of("a", cx) - (tops[0] + 150.)).abs() < 0.5);
        after(LAND - Duration::from_millis(5), cx);
        assert!((top_of("a", cx) - (tops[2] + 60. - 40.)).abs() < 0.5);
        settle(cx);
        assert_eq!(*rig.moves.borrow(), vec![("a".to_string(), 2)]);
        assert_eq!(
            shown(cx),
            texts(&["1: Task b", "2: Task c", "3: Task a", "4: Task d"])
        );
        // Back up, the row held goes to the top of the place it takes.
        let tops = base(&["b", "c", "a", "d"], cx);
        let from = at("d", cx);
        press(from, cx);
        drag_to(below(from, -300.), cx);
        after(Duration::from_millis(300), cx);
        assert!((top_of("d", cx) - tops[0]).abs() < 0.5);
        release(below(from, -300.), cx);
        assert!((top_of("d", cx) - tops[0]).abs() < 0.5);
    }

    #[test]
    fn goes_no_further_than_the_first_place_and_the_last_however_far_the_pointer_goes() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c"], cx);
        let from = at("b", cx);
        press(from, cx);
        drag_to(below(from, -500.), cx);
        assert!((top_of("b", cx) - tops[0]).abs() < 0.5);
        drag_to(below(from, 2000.), cx);
        assert!((top_of("b", cx) - tops[2]).abs() < 0.5);
        release(below(from, 2000.), cx);
        settle(cx);
        assert_eq!(*rig.moves.borrow(), vec![("b".to_string(), 2)]);
    }

    #[test]
    fn lets_go_where_it_was_taken_from_without_moving_anything() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c"], cx);
        let from = at("b", cx);
        press(from, cx);
        drag_to(below(from, 10.), cx);
        assert!((top_of("b", cx) - (tops[1] + 10.)).abs() < 0.5);
        release(below(from, 10.), cx);
        // It settles back into its own place.
        settle(cx);
        assert!(rig.moves.borrow().is_empty());
        assert_eq!(base(&["a", "b", "c"], cx), tops);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task b", "3: Task c"]));
    }

    #[test]
    fn takes_a_press_that_doesnt_move_as_a_click_which_reaches_the_button_pressed() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c"], cx);
        let button = named(Role::Button, "Open c", cx).bounds.center();
        press(button, cx);
        // A few pixels is still a press.
        drag_to(below(button, 2.), cx);
        assert_eq!(base(&["a", "b", "c"], cx), tops);
        release(below(button, 2.), cx);
        assert_eq!(*rig.opened.borrow(), texts(&["c"]));
        assert!(rig.moves.borrow().is_empty());
    }

    #[test]
    fn can_be_taken_by_the_button_in_the_row_and_the_click_that_ends_the_drag_reaches_nothing_though_the_next_one_does()
     {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c"], cx);
        let button = named(Role::Button, "Open a", cx).bounds.center();
        press(button, cx);
        drag_to(below(button, 80.), cx);
        assert!((top_of("a", cx) - (tops[0] + 80.)).abs() < 0.5);
        release(below(button, 80.), cx);
        assert!(rig.opened.borrow().is_empty());
        settle(cx);
        let again = named(Role::Button, "Open a", cx).bounds.center();
        click(again, cx);
        assert_eq!(*rig.opened.borrow(), texts(&["a"]));
    }

    #[test]
    fn opens_the_moves_as_a_menu_where_the_grip_is_clicked_and_not_where_it_is_dragged_from() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        click(grip_of("c", cx), cx);
        after(Duration::from_millis(300), cx);
        assert_eq!(of(Role::Menu, cx).len(), 1);
        // The last row can go up, not down.
        assert!(named(Role::MenuItem, "Move down", cx).node.is_disabled());
        assert!(
            named(Role::MenuItem, "Move to the back of the line", cx)
                .node
                .is_disabled()
        );
        assert!(!named(Role::MenuItem, "Move up", cx).node.is_disabled());
        assert!(rig.moves.borrow().is_empty());

        // Pressed on the grip and dragged, it opens no menu.
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = crate::harness::app();
        let cx = open(&mut app, rig.drawn());
        let grip = grip_of("c", cx);
        press(grip, cx);
        after(Duration::from_millis(300), cx);
        assert!(
            of(Role::Menu, cx).is_empty(),
            "a press on the grip opens nothing"
        );
        drag_to(below(grip, -90.), cx);
        release(below(grip, -90.), cx);
        settle(cx);
        after(Duration::from_millis(300), cx);
        assert!(of(Role::Menu, cx).is_empty());
        assert_eq!(*rig.moves.borrow(), vec![("c".to_string(), 0)]);
    }

    #[test]
    fn puts_the_row_back_on_escape_settling_into_its_own_place_and_the_release_after_it_moves_nothing()
     {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c"], cx);
        let to = pull("a", 60., cx);
        // Another key leaves the drag be.
        keys("tab", cx);
        assert!((top_of("a", cx) - (tops[0] + 60.)).abs() < 0.5);
        keys("escape", cx);
        after(Duration::from_millis(300), cx);
        assert_eq!(base(&["a", "b", "c"], cx), tops);
        release(to, cx);
        settle(cx);
        assert!(rig.moves.borrow().is_empty());
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task b", "3: Task c"]));
    }

    #[test]
    fn takes_a_move_with_no_button_down_as_hover_after_a_missed_release_and_puts_the_row_back() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c"], cx);
        let to = pull("a", 90., cx);
        cx.simulate_mouse_move(below(to, 5.), None, PLAIN);
        frame(cx);
        settle(cx);
        assert_eq!(base(&["a", "b", "c"], cx), tops);
        release(below(to, 5.), cx);
        assert!(rig.moves.borrow().is_empty());
    }

    #[test]
    fn lets_a_new_press_take_over_from_one_whose_release_was_missed() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c"], cx);
        press(at("a", cx), cx);
        let from = at("c", cx);
        press(from, cx);
        // The first press is no longer followed.
        drag_to(below(from, -90.), cx);
        after(Duration::from_millis(300), cx);
        assert!(
            (top_of("a", cx) - (tops[0] + 41.)).abs() < 0.5,
            "a gives way to c"
        );
        release(below(from, -90.), cx);
        settle(cx);
        assert_eq!(*rig.moves.borrow(), vec![("c".to_string(), 0)]);
    }

    #[test]
    fn takes_no_new_press_while_the_row_let_go_settles() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c"], cx);
        let to = pull("a", 90., cx);
        release(to, cx);
        let from = at("c", cx);
        press(from, cx);
        drag_to(below(from, -90.), cx);
        after(Duration::from_millis(50), cx);
        // c gives way to a, and is not itself lifted.
        assert!((top_of("c", cx) - (tops[2] - 41.)).abs() < 12.0 || top_of("c", cx) < tops[2]);
        assert!(top_of("c", cx) > tops[0]);
        settle(cx);
        assert_eq!(*rig.moves.borrow(), vec![("a".to_string(), 2)]);
    }

    #[test]
    fn doesnt_drag_on_a_press_with_another_button() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let tops = base(&["a", "b", "c"], cx);
        let from = at("a", cx);
        cx.simulate_mouse_down(from, MouseButton::Right, PLAIN);
        frame(cx);
        cx.simulate_mouse_move(below(from, 90.), MouseButton::Right, PLAIN);
        frame(cx);
        cx.simulate_mouse_up(below(from, 90.), MouseButton::Right, PLAIN);
        frame(cx);
        settle(cx);
        assert_eq!(base(&["a", "b", "c"], cx), tops);
        assert!(rig.moves.borrow().is_empty());
    }

    #[test]
    fn lands_at_once_for_someone_who_asked_for_less_motion() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let tops = base(&["a", "b", "c"], cx);
        let to = pull("a", 90., cx);
        release(to, cx);
        assert_eq!(*rig.moves.borrow(), vec![("a".to_string(), 2)]);
        assert_eq!(shown(cx), texts(&["1: Task b", "2: Task c", "3: Task a"]));
        assert_eq!(base(&["b", "c", "a"], cx), tops);
    }

    #[test]
    fn stops_the_drag_once_a_row_joined_or_left_under_it() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let to = pull("a", 90., cx);
        // b starts while a is held.
        rig.set(&["a", "c"]);
        frame(cx);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task c"]));
        let tops = base(&["a", "c"], cx);
        // The first a pixel up, into the room of the rule it has none of (`.item:first-child`).
        assert!((tops[0] - 12.).abs() < 0.5 && (tops[1] - 53.).abs() < 0.5);
        release(to, cx);
        settle(cx);
        assert!(rig.moves.borrow().is_empty());
    }

    #[test]
    fn shows_no_grip_with_one_row_in_line_or_without_a_way_to_move_them_and_takes_no_drag() {
        let rig = Rig::new(&["a"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        assert!(of(Role::Button, cx).iter().all(|button| {
            !button
                .node
                .label()
                .unwrap_or_default()
                .ends_with("in the line")
        }));
        let mut fixed = Rig::new(&["a", "b"]);
        fixed.fixed = true;
        let mut app = crate::harness::app();
        let cx = open(&mut app, fixed.drawn());
        assert!(of(Role::Button, cx).iter().all(|button| {
            !button
                .node
                .label()
                .unwrap_or_default()
                .ends_with("in the line")
        }));
        let tops = base(&["a", "b"], cx);
        let to = pull("a", 90., cx);
        assert_eq!(base(&["a", "b"], cx), tops);
        release(to, cx);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task b"]));
    }

    #[test]
    fn a_row_back_in_the_line_opens_no_menu_and_shows_no_grip_it_left_with() {
        let mut app = app();
        let rig = Rig::new(&["a", "b", "c"]);
        let cx = open(&mut app, rig.drawn());
        focus_grip(&rig, "b", cx);
        keys("enter", cx);
        assert_eq!(of(Role::Menu, cx).len(), 1);
        rig.set(&["a", "c"]);
        settle(cx);
        assert!(!rig.grips.borrow().contains_key("b"));
        rig.set(&["a", "b", "c"]);
        settle(cx);
        assert_eq!(of(Role::Menu, cx).len(), 0);
    }

    #[test]
    fn shows_a_rows_grip_while_it_is_pointed_at() {
        let rig = Rig::new(&["a", "b"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        let grip = |cx: &mut VisualTestContext| {
            let grips = of(Role::Button, cx).into_iter();
            let grips = grips.filter(|one| {
                let label = one.node.label().unwrap_or_default();
                label.ends_with("in the line")
            });
            grips.map(|one| one.opacity).collect::<Vec<_>>()
        };
        assert_eq!(grip(cx), [0., 0.]);
        let row = at("b", cx);
        cx.simulate_mouse_move(row, None, PLAIN);
        settle(cx);
        settle(cx);
        assert_eq!(grip(cx), [0., 1.]);
        // On the grip itself, in the margin, it stays.
        let grips = of(Role::Button, cx).into_iter();
        let shown = grips.filter(|one| one.opacity > 0.);
        let on = shown
            .map(|one| one.bounds)
            .find(|bounds| bounds.size.width == px(16.));
        cx.simulate_mouse_move(on.expect("the grip").center(), None, PLAIN);
        settle(cx);
        settle(cx);
        assert_eq!(grip(cx), [0., 1.]);
        cx.simulate_mouse_move(point(px(290.), px(1.)), None, PLAIN);
        settle(cx);
        settle(cx);
        assert_eq!(grip(cx)[1], 0.);
    }

    // ---- scrolling the lane while a row is dragged ----

    /// The display's next frame.
    fn next(cx: &mut VisualTestContext) {
        after(Duration::from_micros(16_667), cx);
    }

    #[test]
    fn scrolls_while_the_pointer_is_held_at_an_edge_the_row_going_with_it() {
        let mut rig = Rig::new(&["a", "b", "c", "d", "e", "f", "g", "h"]);
        let scroller = ScrollHandle::new();
        rig.scroller = Some(scroller.clone());
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        frame(cx);
        let lane = scroller.bounds();
        let from = at("a", cx);
        press(from, cx);
        let edge = point(from.x, lane.bottom() - px(8.));
        drag_to(edge, cx);
        let held = top_of("a", cx);
        let first = scroller.offset().y;
        assert!(
            first < px(0.),
            "the lane scrolls while the pointer is held at its edge"
        );
        next(cx);
        assert_eq!(scroller.offset().y, first - px(10.));
        // The row is still under the pointer, though the lane has moved.
        assert!((top_of("a", cx) - held).abs() < 0.5);
        next(cx);
        assert_eq!(scroller.offset().y, first - px(20.));
        // Away from the edge, it stops.
        drag_to(below(from, 40.), cx);
        next(cx);
        let stopped = scroller.offset().y;
        next(cx);
        assert_eq!(scroller.offset().y, stopped);
        // At the top's edge, back the other way, as far as the top.
        drag_to(point(from.x, lane.top() + px(4.)), cx);
        for _ in 0..4 {
            next(cx);
        }
        assert_eq!(scroller.offset().y, px(0.));
        release(point(from.x, lane.top() + px(4.)), cx);
        settle(cx);
        // Let go, it scrolls no more.
        cx.simulate_mouse_move(edge, None, PLAIN);
        next(cx);
        next(cx);
        assert_eq!(scroller.offset().y, px(0.));
    }

    #[test]
    fn reaches_the_last_place_by_scrolling_to_it() {
        let mut rig = Rig::new(&["a", "b", "c", "d", "e", "f", "g", "h"]);
        let scroller = ScrollHandle::new();
        rig.scroller = Some(scroller.clone());
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        frame(cx);
        let lane = scroller.bounds();
        let from = at("a", cx);
        press(from, cx);
        let edge = point(from.x, lane.bottom() - px(8.));
        drag_to(edge, cx);
        for _ in 0..40 {
            next(cx);
        }
        assert_eq!(scroller.offset().y, -scroller.max_offset().y);
        release(edge, cx);
        settle(cx);
        assert_eq!(*rig.moves.borrow(), vec![("a".to_string(), 7)]);
    }

    // ---- moving a row up next by key ----

    #[test]
    fn moves_the_focused_row_one_place_either_way_with_alt_shift_arrows_without_opening_its_menu() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        focus_grip(&rig, "b", cx);
        keys("alt-shift-down", cx);
        assert_eq!(rig.moves.borrow().last(), Some(&("b".to_string(), 2)));
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task c", "3: Task b"]));
        keys("alt-shift-up", cx);
        assert_eq!(rig.moves.borrow().last(), Some(&("b".to_string(), 1)));
        assert!(of(Role::Menu, cx).is_empty());
    }

    #[test]
    fn stops_at_either_end_and_leaves_other_keys_and_other_modifiers_alone() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        focus_grip(&rig, "a", cx);
        keys("alt-shift-up", cx);
        focus_grip(&rig, "c", cx);
        keys("alt-shift-down", cx);
        focus_grip(&rig, "b", cx);
        keys("alt-down", cx);
        keys("shift-down", cx);
        keys("ctrl-alt-shift-down", cx);
        keys("alt-shift-left", cx);
        assert!(rig.moves.borrow().is_empty());
    }

    #[test]
    fn gives_the_grip_the_focus_again_once_the_row_is_put_where_it_goes() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        focus_grip(&rig, "c", cx);
        keys("alt-shift-up", cx);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task c", "3: Task b"]));
        frame(cx);
        assert!(focused_grip(&rig, "c", cx));
    }

    // ---- a move the line given has yet to say ----

    /// A row pulled from where it stands, `by` px on, and let go.
    fn drag(id: &str, by: f32, cx: &mut VisualTestContext) {
        let to = pull(id, by, cx);
        release(to, cx);
        settle(cx);
    }

    #[test]
    fn keeps_the_order_put_after_a_drop_until_the_runtimes_list_says_it_however_long_that_takes() {
        let rig = Rig::new(&["a", "b", "c"]).promising();
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        drag("c", -100., cx);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
        say(&rig.answers.borrow()[0], true, cx);
        // The board's list hasn't caught up: the line stays as it was put.
        after(SETTLE - Duration::from_millis(1), cx);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
        rig.set(&["c", "a", "b"]);
        frame(cx);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
        after(SETTLE, cx);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
    }

    #[test]
    fn keeps_the_order_put_while_the_runtime_has_yet_to_acknowledge_it_however_long_that_takes() {
        let rig = Rig::new(&["a", "b", "c"]).promising();
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        drag("c", -100., cx);
        after(10 * SETTLE, cx);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
    }

    #[test]
    fn goes_back_where_the_runtime_refuses_a_move_dropped() {
        let rig = Rig::new(&["a", "b", "c"]).promising();
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        drag("c", -100., cx);
        say(&rig.answers.borrow()[0], false, cx);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task b", "3: Task c"]));
    }

    #[test]
    fn shows_a_move_with_no_promise_at_once_and_the_line_given_again_after_a_long_while() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        drag("c", -100., cx);
        assert_eq!(*rig.moves.borrow(), vec![("c".to_string(), 0)]);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
        after(SETTLE - Duration::from_millis(1) - LAND, cx);
        assert_eq!(shown(cx), texts(&["1: Task c", "2: Task a", "3: Task b"]));
        after(LAND + Duration::from_millis(2), cx);
        assert_eq!(shown(cx), texts(&["1: Task a", "2: Task b", "3: Task c"]));
    }

    #[test]
    fn opens_from_the_keyboard_as_before() {
        let rig = Rig::new(&["a", "b", "c"]);
        let mut app = app();
        let cx = open(&mut app, rig.drawn());
        focus_grip(&rig, "c", cx);
        keys("enter", cx);
        after(Duration::from_millis(300), cx);
        let at = named(Role::MenuItem, "Move up", cx).bounds.center();
        click(at, cx);
        assert_eq!(rig.moves.borrow().last(), Some(&("c".to_string(), 1)));
    }

    /// A lane as narrow as a small window's, whose rows change as they are pointed at, scrolled and pointed at any way: each
    /// frame is one that can be drawn.
    #[test]
    fn a_narrow_lane_is_scrolled_and_pointed_at_any_way() {
        use crate::next_row::{NextRow, NextRowProps};
        use gpui_kit::{ElementId, ScrollDelta, ScrollEvent};
        for seed in 1..=2u64 {
            let mut turn = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut any = move |below: u64| {
                turn ^= turn << 13;
                turn ^= turn >> 7;
                turn ^= turn << 17;
                turn % below
            };
            let scroller = ScrollHandle::new();
            let mut app = app();
            let given = scroller.clone();
            let cx = open(&mut app, move |_, _| {
                let given = given.clone();
                let lane = althar_kit::css::kept("lane", (), move |_, _| {
                    let rows = (0..60).map(|at| row(&format!("r{at}"))).collect();
                    let line = NextLine::new(
                        "line",
                        NextLineProps { rows, split: None },
                        |id, place, _, _| {
                            let props = NextRowProps {
                                place: place as u32,
                                task: "".into(),
                                kind: None,
                                continues: None,
                                title: format!("Plan the next change, part {id}").into(),
                                wait: althar_kit::foundations::vocabulary::Wait::You,
                                reason: "Held".into(),
                                current: false,
                            };
                            let id = SharedString::from(id.to_string());
                            let named = ElementId::from(SharedString::from(format!("next-{id}")));
                            althar_kit::css::kept(named, (), move |_, _| {
                                NextRow::new(ElementId::from(id.clone()), props.clone())
                                    .on_open(|_, _| {})
                                    .on_start(|_, _| {})
                                    .start_words("Start it now, before the others are done")
                            })
                            .into_any_element()
                        },
                    )
                    .on_move(|_, _, _| None)
                    .scroller(given.clone());
                    div()
                        .id("lane")
                        .h(px(300.))
                        .w(px(160.))
                        .overflow_y_scroll()
                        .track_scroll(&given)
                        .slides()
                        .child(line)
                });
                lane.into_any_element()
            });
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            let mut at = point(px(80.), px(150.));
            for _ in 0..100 {
                if any(3) == 0 {
                    at = point(px(20. + any(130) as f32), px(any(300) as f32));
                    cx.simulate_mouse_move(at, None, PLAIN);
                }
                for _ in 0..any(4) {
                    let by = any(400) as f32 / 4. - if seed % 2 == 0 { 40. } else { 60. };
                    cx.simulate_event(ScrollEvent {
                        position: at,
                        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
                        ..Default::default()
                    });
                }
                let rests = if any(12) == 0 { 60 + any(60) } else { any(24) };
                cx.executor().advance_clock(Duration::from_millis(rests));
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                });
                cx.run_until_parked();
            }
        }
    }
}
