//! Dragging an item of a list to another place in it (`lib/motion/useReorder.ts`): a project's tab along the bar, a row
//! up next down the lane. The items are measured once, when the press is made; the dragged one follows the pointer by
//! an offset, and the others give way by its extent, so the gap shows where it would land. Nothing is reordered until
//! the item is let go, so no item is measured twice and no place flickers at a boundary. Let go there and it lands: it
//! settles into its place first where the list asks for it ([`Reorder::settle`]), and only then is the new order given.
//! The list scrolls when the pointer is held at its edge. A press that doesn't move is a click. ⌥⇧ and an arrow along
//! the axis move a focused item one place; Escape while dragging puts it back.
//!
//! The web's hook binds pointer events to each item and captures the pointer. A GPUI window hears every move and
//! release wherever the pointer is (`Window::on_mouse_event`), so nothing need be captured: [`Reorder`] is the drag's
//! state and arithmetic, and its place wires it: [`Reorder::press`] from an item's mouse down, given where the items
//! and their scroller are drawn; [`Reorder::moved`] from the window's mouse moves, [`Reorder::release`] from its mouse
//! up, [`Reorder::edge`] each frame of a drag to scroll, and [`Reorder::key`] from an item's key down. Where it settles,
//! its place waits [`Release::Settling`]'s time (on the executor's timer) and then gives the order [`Reorder::settled`]
//! says. What the web's `grab: 'drag'` is for (a click must still reach buttons in the item until it is dragged) is how
//! GPUI's own clicks work already.

use std::{collections::HashMap, time::Duration};

use gpui_kit::{Bounds, Pixels, SharedString};

/// How far the pointer goes before a press is a drag, in pixels.
pub const SLOP: f32 = 4.;
/// How near the list's edge the pointer scrolls it, and how fast, in pixels.
pub const EDGE: f32 = 28.;
pub const SCROLL: f32 = 10.;

/// Along the bar (`X`, the default) or down a column (`Y`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    #[default]
    X,
    Y,
}

impl Axis {
    fn start(self, bounds: Bounds<Pixels>) -> f32 {
        match self {
            Axis::X => bounds.left().into(),
            Axis::Y => bounds.top().into(),
        }
    }

    fn end(self, bounds: Bounds<Pixels>) -> f32 {
        match self {
            Axis::X => bounds.right().into(),
            Axis::Y => bounds.bottom().into(),
        }
    }

    fn size(self, bounds: Bounds<Pixels>) -> f32 {
        match self {
            Axis::X => bounds.size.width.into(),
            Axis::Y => bounds.size.height.into(),
        }
    }

    /// The arrows that move along it: back, forward.
    fn arrows(self) -> (&'static str, &'static str) {
        match self {
            Axis::X => ("left", "right"),
            Axis::Y => ("up", "down"),
        }
    }
}

/// A drag under way.
#[derive(Clone, Debug, PartialEq)]
pub struct Dragging {
    pub id: SharedString,
    /// How far the dragged item is from its place, in pixels.
    pub offset: f32,
    /// How far each of the others gives way, by id.
    pub shifts: HashMap<SharedString, f32>,
    /// Let go: the item is settling into its place, and the new order is given when it has.
    pub settling: bool,
}

/// `id` goes before `before`; at the end where that is None.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landing {
    pub id: SharedString,
    pub before: Option<SharedString>,
}

#[derive(Clone, Debug)]
struct Press {
    id: SharedString,
    start: f32,
    client: f32,
    scroll: f32,
    now_scroll: f32,
    /// Each item's start and size along the axis, in the scroller's own scrolled space, in order.
    starts: Vec<f32>,
    sizes: Vec<f32>,
    from: usize,
    /// How far the items between the dragged one and its place give way: its size and a gap.
    step: f32,
    to: usize,
    moving: bool,
}

/// What a move of the held pointer did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// Nothing of ours: no press, or one not yet a drag.
    Nothing,
    /// The drag goes on, or has just begun.
    Dragging,
    /// The button is no longer down, so its release was missed: the press is over.
    Ended,
}

/// What letting go did.
#[derive(Clone, Debug, PartialEq)]
pub enum Release {
    /// No press of ours.
    Nothing,
    /// A press that didn't move: a click.
    Click,
    /// Let go: the order to give now, if it moved.
    Landed(Option<Landing>),
    /// Let go, settling into its place: give [`Reorder::settled`]'s order once this has passed.
    Settling(Duration),
}

/// A list's drag. See the module.
#[derive(Clone, Debug, Default)]
pub struct Reorder {
    ids: Vec<SharedString>,
    movable: usize,
    axis: Axis,
    settle: Duration,
    press: Option<Press>,
    dragging: Option<Dragging>,
    landing: Option<Option<Landing>>,
    dragged: bool,
}

impl Reorder {
    /// A list of `ids`, in order, the first `movable` of which may move; the rest, such as a project still being made,
    /// stay at the end.
    pub fn new(ids: Vec<SharedString>, movable: usize) -> Reorder {
        Reorder {
            ids,
            movable,
            ..Reorder::default()
        }
    }

    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }

    /// How long a dragged item takes to settle into its place once let go; zero for no settling.
    pub fn settle(mut self, settle: Duration) -> Self {
        self.settle = settle;
        self
    }

    /// The list as it is drawn now.
    pub fn set_ids(&mut self, ids: Vec<SharedString>, movable: usize) {
        self.ids = ids;
        self.movable = movable;
    }

    pub fn dragging(&self) -> Option<&Dragging> {
        self.dragging.as_ref()
    }

    /// A press on `id` at `client` along the axis, its items drawn at `items` (in order) and their scroller at
    /// `scroller`, scrolled by `scroll`. False where it isn't a press that may drag: settling, or an item that stays.
    pub fn press(
        &mut self,
        id: &SharedString,
        client: f32,
        items: &[Bounds<Pixels>],
        scroller: Bounds<Pixels>,
        scroll: f32,
    ) -> bool {
        // A drag let go off its item sends it no click: the next press isn't one to swallow.
        self.dragged = false;
        let Some(from) = self.ids.iter().position(|one| one == id) else {
            return false;
        };
        if self.landing.is_some() || from >= self.movable || from >= items.len() {
            return false;
        }
        let axis = self.axis;
        let starts: Vec<f32> = items
            .iter()
            .map(|item| axis.start(*item) - axis.start(scroller) + scroll)
            .collect();
        let sizes: Vec<f32> = items.iter().map(|item| axis.size(*item)).collect();
        let gap = match items.get(from + 1) {
            None if axis == Axis::X => 2.,
            None => 0.,
            Some(next) => axis.start(*next) - axis.end(items[from]),
        };
        self.press = Some(Press {
            id: id.clone(),
            start: client,
            client,
            scroll,
            now_scroll: scroll,
            step: sizes[from] + gap,
            starts,
            sizes,
            from,
            to: from,
            moving: false,
        });
        true
    }

    /// The held pointer moved to `client`, `held` while its button is down.
    pub fn moved(&mut self, client: f32, held: bool) -> Moved {
        let Some(press) = self.press.as_mut() else {
            return Moved::Nothing;
        };
        if !held {
            self.release(false, false);
            return Moved::Ended;
        }
        press.client = client;
        if !press.moving {
            if (press.client - press.start).abs() < SLOP {
                return Moved::Nothing;
            }
            press.moving = true;
        }
        self.place();
        Moved::Dragging
    }

    /// Its scroller scrolled to `scroll` under a drag.
    pub fn scrolled(&mut self, scroll: f32) {
        if let Some(press) = self.press.as_mut() {
            press.now_scroll = scroll;
            self.place();
        }
    }

    /// How far to scroll its scroller this frame, the pointer held near its edge: `-SCROLL`, `SCROLL` or 0.
    pub fn edge(&self, scroller: Bounds<Pixels>) -> f32 {
        match &self.press {
            Some(press) if press.moving => {
                if press.client < self.axis.start(scroller) + EDGE {
                    -SCROLL
                } else if press.client > self.axis.end(scroller) - EDGE {
                    SCROLL
                } else {
                    0.
                }
            }
            _ => 0.,
        }
    }

    fn place(&mut self) {
        let Some(press) = self.press.as_mut() else {
            return;
        };
        if !press.moving {
            return;
        }
        let count = self.movable;
        let at = |list: &[f32], index: usize| list.get(index).copied().unwrap_or(0.);
        let first = at(&press.starts, 0);
        let last = count.saturating_sub(1);
        let size = at(&press.sizes, press.from);
        let start = at(&press.starts, press.from);
        let highest = at(&press.starts, last) + at(&press.sizes, last) - size;
        let offset = (press.client - press.start + press.now_scroll - press.scroll)
            .max(first - start)
            .min(highest - start);
        let near = start + offset;
        let far = near + size;
        // Its place is past every item on the side it goes whose middle its leading edge has passed.
        let mut to = press.from;
        for index in 0..count {
            let middle = at(&press.starts, index) + at(&press.sizes, index) / 2.;
            if index > press.from && far > middle {
                to = index;
            }
            if index < press.from && near < middle {
                to = to.min(index);
            }
        }
        press.to = to;
        let mut shifts = HashMap::new();
        for (index, id) in self.ids.iter().enumerate() {
            if index == press.from {
                continue;
            }
            if press.from < to && index > press.from && index <= to {
                shifts.insert(id.clone(), -press.step);
            } else if press.from > to && index >= to && index < press.from {
                shifts.insert(id.clone(), press.step);
            }
        }
        self.dragging = Some(Dragging {
            id: press.id.clone(),
            offset,
            shifts,
            settling: false,
        });
    }

    /// Let go (`commit`), or the press was dropped (Escape, a cancel): where it moved, it lands, settling first unless
    /// `reduced`.
    pub fn release(&mut self, commit: bool, reduced: bool) -> Release {
        let Some(press) = self.press.take() else {
            return Release::Nothing;
        };
        if !press.moving {
            self.dragging = None;
            return Release::Click;
        }
        // A drag ends in the click GPUI sends to the item: that one is not a press to switch.
        self.dragged = true;
        let lands = commit && press.to != press.from;
        let landing = lands.then(|| {
            let others: Vec<&SharedString> =
                self.ids.iter().filter(|id| **id != press.id).collect();
            Landing {
                id: press.id.clone(),
                before: others.get(press.to).map(|id| (*id).clone()),
            }
        });
        if self.settle.is_zero() || reduced {
            self.dragging = None;
            return Release::Landed(landing);
        }
        // To the place it lands in, or back to its own, the others with it.
        let at = |list: &[f32], index: usize| list.get(index).copied().unwrap_or(0.);
        let from = at(&press.starts, press.from);
        let target = match (lands, press.to > press.from) {
            (false, _) => 0.,
            (true, true) => {
                at(&press.starts, press.to) + at(&press.sizes, press.to)
                    - at(&press.sizes, press.from)
                    - from
            }
            (true, false) => at(&press.starts, press.to) - from,
        };
        if let Some(dragging) = self.dragging.as_mut() {
            dragging.offset = target;
            dragging.settling = true;
            if !lands {
                dragging.shifts.clear();
            }
        }
        self.landing = Some(landing);
        Release::Settling(self.settle)
    }

    /// Settled into its place: the order to give, and the drag is over.
    pub fn settled(&mut self) -> Option<Landing> {
        self.dragging = None;
        self.landing.take().flatten()
    }

    /// Drops the drag where it is, for the list changed under it: nothing is given, nothing settles.
    pub fn cancel(&mut self) {
        self.press = None;
        self.landing = None;
        self.dragging = None;
    }

    /// Whether a click that reaches an item now ends a drag, and isn't one: asked once.
    pub fn swallows_click(&mut self) -> bool {
        std::mem::take(&mut self.dragged)
    }

    /// The tick after a release (its place calls it from `Window::on_next_frame`): a drag let go off its item sent
    /// it no click to swallow, and the next click is a click, as the web's flag clears on a `setTimeout(0)`.
    pub fn ticked(&mut self) {
        self.dragged = false;
    }

    /// ⌥⇧ and an arrow along the axis on a focused `id` (GPUI's key name, "left", "up"…): where it moves one place.
    pub fn key(
        &self,
        id: &SharedString,
        key: &str,
        alt: bool,
        shift: bool,
        others: bool,
    ) -> Option<Landing> {
        if !alt || !shift || others {
            return None;
        }
        let (back, forward) = self.axis.arrows();
        if key != back && key != forward {
            return None;
        }
        let index = self.ids.iter().position(|one| one == id)?;
        if index >= self.movable {
            return None;
        }
        let before = |at: usize| self.ids.get(at).cloned();
        match key == back {
            true if index > 0 => Some(Landing {
                id: id.clone(),
                before: before(index - 1),
            }),
            false if index + 1 < self.movable => Some(Landing {
                id: id.clone(),
                before: before(index + 2),
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px, size};

    use super::*;

    /// Three tabs of 100 along the bar, 2 apart, in a scroller from 0 to 400.
    fn bar(movable: usize) -> (Reorder, Vec<Bounds<Pixels>>, Bounds<Pixels>) {
        let ids = ["a", "b", "c"].map(SharedString::from).to_vec();
        let items = (0..3)
            .map(|at| Bounds::new(point(px(at as f32 * 102.), px(0.)), size(px(100.), px(30.))))
            .collect();
        let scroller = Bounds::new(point(px(0.), px(0.)), size(px(400.), px(30.)));
        (Reorder::new(ids, movable), items, scroller)
    }

    fn id(name: &'static str) -> SharedString {
        SharedString::from(name)
    }

    #[test]
    fn a_press_that_doesnt_move_is_a_click() {
        let (mut reorder, items, scroller) = bar(3);
        assert!(reorder.press(&id("a"), 50., &items, scroller, 0.));
        assert_eq!(reorder.moved(52., true), Moved::Nothing);
        assert_eq!(reorder.dragging(), None);
        assert_eq!(reorder.release(true, false), Release::Click);
        assert!(!reorder.swallows_click());
    }

    #[test]
    fn the_others_give_way_by_its_extent_once_its_edge_passes_their_middle() {
        let (mut reorder, items, scroller) = bar(3);
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        assert_eq!(reorder.moved(100., true), Moved::Dragging);
        let dragging = reorder.dragging().unwrap();
        assert_eq!(dragging.offset, 50.);
        // Its far edge (150) has passed b's middle (152)? Not yet.
        assert!(dragging.shifts.is_empty());
        reorder.moved(110., true);
        let dragging = reorder.dragging().unwrap();
        assert_eq!(dragging.shifts.get(&id("b")), Some(&-102.));
        assert_eq!(
            reorder.release(true, false),
            Release::Landed(Some(Landing {
                id: id("a"),
                before: Some(id("c"))
            }))
        );
        assert!(reorder.swallows_click());
        assert!(!reorder.swallows_click());
        // Let go off its item, no click comes: the tick after, or the next press, clears what would swallow one.
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        reorder.moved(110., true);
        reorder.release(false, false);
        reorder.ticked();
        assert!(!reorder.swallows_click());
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        reorder.moved(110., true);
        reorder.release(false, false);
        reorder.press(&id("b"), 160., &items, scroller, 0.);
        assert!(!reorder.swallows_click());
    }

    #[test]
    fn keeps_it_within_the_movable_items_and_lands_it_at_the_end() {
        let (mut reorder, items, scroller) = bar(3);
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        reorder.moved(900., true);
        let dragging = reorder.dragging().unwrap();
        assert_eq!(dragging.offset, 204.);
        assert_eq!(dragging.shifts.len(), 2);
        assert_eq!(
            reorder.release(true, false),
            Release::Landed(Some(Landing {
                id: id("a"),
                before: None
            }))
        );
        // What stays at the end can't be pressed, nor passed.
        let (mut reorder, items, scroller) = bar(2);
        assert!(!reorder.press(&id("c"), 250., &items, scroller, 0.));
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        reorder.moved(900., true);
        assert_eq!(reorder.dragging().unwrap().offset, 102.);
    }

    #[test]
    fn follows_its_scroller_as_it_scrolls_at_the_edge() {
        let (mut reorder, items, scroller) = bar(3);
        reorder.press(&id("b"), 150., &items, scroller, 0.);
        reorder.moved(390., true);
        assert_eq!(reorder.edge(scroller), SCROLL);
        reorder.moved(10., true);
        assert_eq!(reorder.edge(scroller), -SCROLL);
        reorder.moved(150., true);
        assert_eq!(reorder.edge(scroller), 0.);
        reorder.scrolled(10.);
        assert_eq!(reorder.dragging().unwrap().offset, 10.);
    }

    #[test]
    fn settles_into_its_place_before_the_order_is_given() {
        let (reorder, items, scroller) = bar(3);
        let mut reorder = reorder.settle(Duration::from_millis(180));
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        reorder.moved(160., true);
        assert_eq!(
            reorder.release(true, false),
            Release::Settling(Duration::from_millis(180))
        );
        let dragging = reorder.dragging().unwrap();
        assert!(dragging.settling);
        // To where b stood, its far edge at b's.
        assert_eq!(dragging.offset, 102.);
        // No new press until it has.
        assert!(!reorder.press(&id("b"), 150., &items, scroller, 0.));
        assert_eq!(
            reorder.settled(),
            Some(Landing {
                id: id("a"),
                before: Some(id("c"))
            })
        );
        assert_eq!(reorder.dragging(), None);
        // Put back: it settles home, the others with it.
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        reorder.moved(160., true);
        reorder.release(false, false);
        let dragging = reorder.dragging().unwrap();
        assert_eq!((dragging.offset, dragging.shifts.len()), (0., 0));
        assert_eq!(reorder.settled(), None);
        // With reduced motion, at once.
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        reorder.moved(160., true);
        assert!(matches!(
            reorder.release(true, true),
            Release::Landed(Some(_))
        ));
    }

    #[test]
    fn ends_a_press_whose_release_was_missed_and_drops_one_cancelled() {
        let (mut reorder, items, scroller) = bar(3);
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        reorder.moved(100., true);
        assert_eq!(reorder.moved(120., false), Moved::Ended);
        assert_eq!(reorder.dragging(), None);
        reorder.press(&id("a"), 50., &items, scroller, 0.);
        reorder.moved(100., true);
        reorder.cancel();
        assert_eq!(reorder.dragging(), None);
        assert_eq!(reorder.release(true, false), Release::Nothing);
    }

    #[test]
    fn moves_a_focused_item_one_place_by_key() {
        let (reorder, ..) = bar(3);
        assert_eq!(
            reorder.key(&id("b"), "left", true, true, false),
            Some(Landing {
                id: id("b"),
                before: Some(id("a"))
            })
        );
        assert_eq!(
            reorder.key(&id("b"), "right", true, true, false),
            Some(Landing {
                id: id("b"),
                before: None
            })
        );
        assert_eq!(reorder.key(&id("a"), "left", true, true, false), None);
        assert_eq!(reorder.key(&id("c"), "right", true, true, false), None);
        assert_eq!(reorder.key(&id("b"), "right", true, false, false), None);
        assert_eq!(reorder.key(&id("b"), "down", true, true, false), None);
        let (reorder, ..) = bar(3);
        let reorder = reorder.axis(Axis::Y);
        assert_eq!(
            reorder.key(&id("a"), "down", true, true, false),
            Some(Landing {
                id: id("a"),
                before: Some(id("c"))
            })
        );
    }
}
