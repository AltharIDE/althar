//! `thread/Thread/VirtualBlocks`: a long thread's blocks, drawn only near the view: what is on screen, and about a
//! screen above and below it, so the thread opens, scrolls and switches as fast with two thousand messages as with
//! twenty (DEV-57).
//!
//! On the web the blocks stay the thread's own children under one scroller, with gaps as tall as what isn't drawn.
//! Natively the thread drawn in part is GPUI's `list` ([`ListState`]): it is the scroller, it lays out only what
//! shows and [`OVERSCAN`] beyond it, keeps the height each block was last drawn at, follows its bottom while the
//! person is at it, and holds what is in view where it was as blocks above it grow or come.
//!
//! Each block is drawn in the thread's column of its own (`.measure > .thread`), since a list's rows know nothing of
//! one another. The thread's rhythm (Thread.module.css) reads a part against the one before it, so each block
//! starts with a stand-in for the end of the block before: an element that draws nothing and carries its rhythm
//! ([`Ending`]), as the web's gap takes the rhythm of the block it stands after. What follows is spaced as it would
//! be in a thread drawn whole. A margin under a block's last part would stay in its own row, over the next one's: the
//! block leaves it out, and the stand-in carries it, so the two collapse as they do between siblings.
//!
//! What it keeps working: a reply streaming in place (a block in view is laid out again each frame), the thread
//! following its bottom, the navigator's stops and a search or link that takes the person to an item
//! (`althar_kit::dom::virtual_thread`, which draws its block first), and its blocks' heights for the thread opened
//! again ([`Blocks::remembered`]).

use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::{
    css::{El, Module, el, kept},
    dom::{
        Rhythm,
        virtual_thread::{VirtualStop, VirtualThread},
    },
    motion::{
        self, Transform,
        arrivals::{self, FRESH},
        moved,
    },
    observe::Observe as _,
    text::selection::whole,
};
use althar_kit_reads::shell::NameAt;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Edges, Element, ElementId, Entity, FollowMode, Global,
    GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement, LayoutId,
    ListAlignment, ListOffset, ListState, ParentElement as _, Pixels, Position, RenderOnce, Role,
    ScrollbarGutter, SharedString, StatefulInteractiveElement as _, Style, Styled as _, Window,
    div, list, point, prelude::FluentBuilder as _, px, size,
};

use crate::part::{Held, holding};
use crate::thread_navigator::navigation::{self, ThreadStop};

static STYLES: Module = Module::new("thread/Thread/Thread.module.css");

/// How far beyond the view it draws, at least, in px.
pub const OVERSCAN: f32 = 900.;
/// The space over a message of the person's, within its block, and over one that follows another of theirs
/// (Thread.module.css).
const LEAD: f32 = 30.;
const LEAD_AFTER_YOU: f32 = 6.;
/// How many blocks each way of the view's top are looked at for having changed: more than show and [`OVERSCAN`] holds.
const NEAR: usize = 40;
/// How many of them are measured again in a frame where they say what they said, and only what is around them moved; and how long
/// after the thread last scrolled, once nothing moves. Few enough that a press in the midst of it waits for none it would notice,
/// and enough that the scrollbar is right as the thread comes to rest.
const AROUND: usize = 8;
const RESTS: Duration = Duration::from_millis(300);
/// Threads whose heights are kept, at most.
const MEMORIES: usize = 40;

/// How a block ends: what the block after it is spaced against.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ending {
    /// Its last part's rhythm.
    pub rhythm: Option<Rhythm>,
    /// Its last part is a turn with an actions row, which is the space under it already.
    pub actions: bool,
    /// The margin under its last part, in px, which collapses with the next block's space over it.
    pub under: f32,
}

/// What a block is to the rest of the window: its key, which stays with it as blocks come before or after it, the
/// navigator's stop where it is a message of the person's, and the items it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub key: SharedString,
    pub stop: Option<(SharedString, SharedString)>,
    pub items: Vec<SharedString>,
}

struct Inner {
    list: ListState,
    blocks: RefCell<Vec<Block>>,
    /// Where the thread was as last laid out, for its navigator.
    place: RefCell<Option<Place>>,
    /// The block to stand in the middle of the view, once it is laid out and so has a height ([`Blocks::bring_to_middle`]).
    middle: RefCell<Option<Middle>>,
    /// What each block was drawn from as it was last measured, by its key ([`Blocks::measure_changed`]).
    measured: RefCell<HashMap<SharedString, Of>>,
    /// The navigator's stops, and whether they are the blocks' still ([`Blocks::thread_stops`]).
    stops: RefCell<(Rc<Vec<ThreadStop>>, bool)>,
    /// When the thread was first drawn since it was opened or shown again.
    opened: Cell<Option<Instant>>,
    /// The blocks that came at its end since, and when each was first drawn ([`Blocks::rise_of`]).
    arriving: RefCell<HashMap<SharedString, Option<Instant>>>,
}

/// A block brought to the middle of the view: by its own, or by a name in it, once that says where it is.
struct Middle {
    key: SharedString,
    name: Option<NameAt>,
}

/// Where a thread is, as its navigator says it: the message being read, and whether there is any other place to go.
pub(crate) type Place = (Option<SharedString>, bool);

/// A thread drawn in part, as its consumer keeps it: the blocks it has and where the person is in them.
#[derive(Clone)]
pub struct Blocks(Rc<Inner>);

/// The threads whose heights are kept, the latest used last.
#[derive(Default)]
struct Memories(VecDeque<(SharedString, Blocks)>);

impl Global for Memories {}

impl Default for Blocks {
    fn default() -> Blocks {
        Blocks::new()
    }
}

impl Blocks {
    /// A thread with no blocks yet, which opens at its bottom and follows it.
    pub fn new() -> Blocks {
        let list = ListState::new(0, ListAlignment::Top, px(OVERSCAN));
        list.set_follow_mode(FollowMode::Tail);
        Blocks(Rc::new(Inner {
            list,
            blocks: RefCell::new(Vec::new()),
            place: RefCell::default(),
            middle: RefCell::default(),
            measured: RefCell::default(),
            stops: RefCell::default(),
            opened: Cell::default(),
            arriving: RefCell::default(),
        }))
    }

    /// The thread kept under `memory` (its id), so one opened again is laid out as it was; a new one where none is.
    pub fn remembered(memory: impl Into<SharedString>, cx: &mut App) -> Blocks {
        let memory: SharedString = memory.into();
        let memories = &mut cx.default_global::<Memories>().0;
        if let Some(at) = memories.iter().position(|(key, _)| *key == memory) {
            let kept = memories.remove(at).expect("the one found");
            memories.push_back(kept.clone());
            return kept.1;
        }
        let made = Blocks::new();
        memories.push_back((memory, made.clone()));
        while memories.len() > MEMORIES {
            memories.pop_front();
        }
        made
    }

    /// The blocks the thread has now. Those that stay keep the height they were drawn at: only what changed between
    /// the blocks that open and close both lists is laid out anew.
    pub fn set(&self, blocks: Vec<Block>) {
        let mut kept = self.0.blocks.borrow_mut();
        let told = |blocks: &[Block]| -> Vec<_> {
            let stops = blocks.iter().filter(|block| block.stop.is_some());
            stops
                .map(|block| (block.key.clone(), block.stop.clone()))
                .collect()
        };
        if told(&kept) != told(&blocks) {
            self.0.stops.borrow_mut().1 = false;
        }
        let (was, now) = (kept.len(), blocks.len());
        let head = kept
            .iter()
            .zip(&blocks)
            .take_while(|(old, new)| old.key == new.key)
            .count();
        let tail = kept[head..]
            .iter()
            .rev()
            .zip(blocks[head..].iter().rev())
            .take_while(|(old, new)| old.key == new.key)
            .count();
        if head + tail < was || head + tail < now {
            // Earlier ones come in under what always opens the thread, which holds nothing said: where that is what is at the
            // view's top, the first block under it is what the person reads, and it stays where it was.
            let list = &self.0.list;
            let reading = (head + tail == was && tail > 0 && !list.is_following_tail())
                .then(|| list.logical_scroll_top().item_ix)
                .filter(|&top| {
                    top < head && kept[top..head].iter().all(|block| block.items.is_empty())
                })
                .and_then(|_| {
                    let block = list.bounds_for_item(head)?;
                    Some(block.top() - list.viewport_bounds().top())
                });
            list.splice(head..was - tail, now - head - tail);
            if let Some(top) = reading {
                list.scroll_to(ListOffset {
                    item_ix: now - tail,
                    offset_in_item: -top,
                });
            }
        }
        // What comes at its end where nothing left arrives (`useArrivals`): a placeholder's place is taken, and earlier ones
        // were there. What the person said comes by a motion of its own.
        let ends_with_room = kept[head..].iter().all(|block| block.items.is_empty());
        if head + tail == was && was > 0 && ends_with_room && now - was <= FRESH {
            let mut arriving = self.0.arriving.borrow_mut();
            for came in blocks[head..now - tail]
                .iter()
                .filter(|block| block.stop.is_none())
            {
                arriving.insert(came.key.clone(), None);
            }
        }
        if head + tail < was {
            let mut measured = self.0.measured.borrow_mut();
            for gone in &kept[head..was - tail] {
                measured.remove(&gone.key);
            }
        }
        *kept = blocks;
    }

    /// What the block at `at` is now, by the same key: what it says to the navigator moved, and nothing else of the thread.
    pub fn set_one(&self, at: usize, block: Block) {
        let mut kept = self.0.blocks.borrow_mut();
        debug_assert_eq!(kept[at].key, block.key);
        if kept[at].stop != block.stop {
            self.0.stops.borrow_mut().1 = false;
        }
        kept[at] = block;
    }

    /// Has the blocks beyond the view that aren't drawn from what they were measured from measured again, those alone: the
    /// list takes the height of what it doesn't show as it was, so a card that came to say more out of sight left the
    /// scrollbar as if it said less. The web's `ResizeObserver` hears of it.
    ///
    /// `looks` at most at so many of those around which alone something moved, and says whether there are more.
    fn measure_changed(&self, of: impl Fn(usize) -> Of, looks: usize) -> bool {
        let (list, count) = (&self.0.list, self.len());
        let top = match list.is_following_tail() {
            true => count,
            false => list.logical_scroll_top().item_ix,
        };
        let (blocks, measured) = (self.0.blocks.borrow(), self.0.measured.borrow());
        // What opens the thread goes with those near: it says it reads what came before while that comes in under it. And it
        // is measured from the start, as it is like no other block: one never laid out stands as tall as they are on average.
        let near = top.saturating_sub(NEAR)..count.min(top + NEAR);
        let (mut changed, mut around) = (Vec::new(), Vec::new());
        for at in (0..near.start.min(1)).chain(near) {
            match (measured.get(&blocks[at].key), of(at)) {
                (Some(was), now) if *was == now => {}
                (Some(was), now) if says_the_same(was, &now) => {
                    // One in view is laid out anyway.
                    if list.bounds_for_item(at).is_none() {
                        around.push(at);
                    }
                }
                (Some(_), _) => changed.push(at),
                (None, _) if at == 0 => changed.push(at),
                (None, _) => {}
            }
        }
        // Any model moves what is around every block, twenty times a second while agents work, and hardly ever how tall one is:
        // laid out as it did, those out of sight held every such frame up, and stayed in memory with it. Those next to the view
        // first, and none while anything moves ([`Looks`]).
        around.sort_by_key(|at| at.abs_diff(top));
        let more = around.len() > looks;
        changed.extend(around.into_iter().take(looks));
        list.measure_again(changed);
        more
    }

    /// Hears that the thread is drawn, on screen since `opened`: what came to it before then, or in its first moments, is
    /// what it opens with.
    fn drawn(&self, opened: Instant, cx: &App) {
        let anew = self.0.opened.replace(Some(opened)) != Some(opened);
        if anew || arrivals::opening(opened, motion::now(cx)) {
            self.0.arriving.borrow_mut().clear();
        }
    }

    /// How the block `key` is drawn now: rising into its place where it has just come at the thread's end.
    fn rise_of(&self, key: &SharedString, window: &mut Window, cx: &App) -> Transform {
        let mut arriving = self.0.arriving.borrow_mut();
        let Some(since) = arriving.get_mut(key) else {
            return Transform::NONE;
        };
        let now = motion::now(cx);
        let elapsed = now.saturating_duration_since(*since.get_or_insert(now));
        let rise = arrivals::arrival(motion::reduced_motion(cx), elapsed);
        if rise.is_none() {
            arriving.remove(key);
        } else {
            window.request_animation_frame();
        }
        rise
    }

    pub fn len(&self) -> usize {
        self.0.blocks.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the thread follows its bottom: the person is at it.
    pub fn follows(&self) -> bool {
        self.0.list.is_following_tail()
    }

    /// Whether its start is less than a view above what shows: near enough to read what came before it. Asked once the
    /// list has scrolled, never from its scroll handler, which has it borrowed.
    pub fn near_start(&self) -> bool {
        // The blocks drawn beyond the view are all it knows the height of: closer than that, it knows every one above.
        let near = f32::from(self.0.list.viewport_bounds().size.height).min(OVERSCAN);
        -f32::from(self.0.list.scroll_px_offset_for_scrollbar().y) < near
    }

    /// Takes the person to the thread's bottom, which it then follows.
    pub fn to_bottom(&self) {
        self.0.list.scroll_to_end();
    }

    /// Takes the person to the thread's very start, which it stays at.
    pub fn to_top(&self) {
        self.0.list.pause_following_tail();
        self.0.list.scroll_to(ListOffset::default());
    }

    /// Scrolls by `distance` px, as a wheel does: up from the bottom, it stops following it.
    pub fn scroll_by(&self, distance: f32) {
        if distance < 0. {
            self.0.list.pause_following_tail();
        }
        self.0.list.scroll_by(px(distance));
    }

    /// Brings a block into the middle of the view, as `scrollIntoView({ block: 'center' })` does, wherever it is: near
    /// it at once, and in the middle by its own height once it is laid out.
    pub fn bring_to_middle(&self, key: &str) {
        self.bring_middle(key, None);
    }

    /// Brings a name said in a block into the middle of the view: `name` holds where it is, once the block is drawn.
    pub fn bring_name_to_middle(&self, key: &str, name: NameAt) {
        self.bring_middle(key, Some(name));
    }

    fn bring_middle(&self, key: &str, name: Option<NameAt>) {
        let Some(at) = self.index_of(key) else {
            return;
        };
        self.0.list.pause_following_tail();
        self.0.list.scroll_to(ListOffset {
            item_ix: at,
            offset_in_item: self.0.list.viewport_bounds().size.height / -3.,
        });
        *self.0.middle.borrow_mut() = Some(Middle {
            key: key.to_owned().into(),
            name,
        });
    }

    /// Puts what was brought to the middle there, now that it is laid out.
    fn settle_middle(&self, window: &mut Window) {
        let Some(Middle { key, name }) = self.0.middle.take() else {
            return;
        };
        let list = &self.0.list;
        let Some((at, block)) =
            (self.index_of(&key)).and_then(|at| Some((at, list.bounds_for_item(at)?)))
        else {
            return;
        };
        if let Some(name) = name.and_then(|name| name.get()) {
            let half = list.viewport_bounds().size.height / 2.;
            list.scroll_to(ListOffset {
                item_ix: at,
                offset_in_item: name.center().y - block.top() - half,
            });
            window.request_animation_frame();
            return;
        }
        // The space over a message of the person's isn't the message.
        let lead = match self.0.blocks.borrow()[at].stop {
            Some(_) => px(self.lead(&key)).min(block.size.height),
            None => px(0.),
        };
        let over = (list.viewport_bounds().size.height - (block.size.height - lead)) / 2.;
        list.scroll_to(ListOffset {
            item_ix: at,
            offset_in_item: lead - over,
        });
        window.refresh_before_shown();
    }

    /// The list's own state, for a scrollbar.
    pub fn list(&self) -> &ListState {
        &self.0.list
    }

    /// Where the thread was as last laid out ([`Self::set_place`]).
    pub(crate) fn place(&self) -> Option<Place> {
        self.0.place.borrow().clone()
    }

    /// Keeps where the thread is as it has just been laid out: whether that is elsewhere than before.
    pub(crate) fn set_place(&self, place: Place) -> bool {
        self.0.place.replace(Some(place.clone())) != Some(place)
    }

    /// The navigator's stops, the same ones for as long as they say the same: what is drawn from them needn't be again.
    pub(crate) fn thread_stops(&self, cx: &App) -> Rc<Vec<ThreadStop>> {
        let mut held = self.0.stops.borrow_mut();
        if !held.1 {
            let stops = navigation::index(self.stops(cx));
            if *held.0 != stops {
                held.0 = Rc::new(stops);
            }
            held.1 = true;
        }
        held.0.clone()
    }

    /// Whether the thread is taller than its view, as last laid out.
    pub fn overflows(&self) -> bool {
        self.0.list.max_offset_for_scrollbar().y > px(1.)
    }

    /// Where a message of the person's is, from the view's top, for the navigator: under the space its block starts
    /// with. One over the view is known to be there though it isn't drawn.
    pub fn message_top(&self, key: &str, cx: &App) -> Option<f32> {
        if self.index_of(key)? < self.0.list.logical_scroll_top().item_ix {
            return Some(f32::NEG_INFINITY);
        }
        Some(self.top_of(key, cx)? + self.lead(key))
    }

    /// Scrolls to a message of the person's, itself `offset` px under the view's top.
    pub fn bring_message(&self, key: &str, offset: f32, cx: &mut App) {
        self.bring(key, offset - self.lead(key), cx);
    }

    /// The space over a message, within its block.
    fn lead(&self, key: &str) -> f32 {
        let at = self.index_of(key).unwrap_or_default();
        let blocks = self.0.blocks.borrow();
        match at.checked_sub(1).and_then(|before| blocks.get(before)) {
            None => 0.,
            Some(before) if before.stop.is_some() => LEAD_AFTER_YOU,
            Some(_) => LEAD,
        }
    }

    fn index_of(&self, key: &str) -> Option<usize> {
        self.0
            .blocks
            .borrow()
            .iter()
            .position(|block| &*block.key == key)
    }
}

impl VirtualThread for Blocks {
    fn stops(&self, _: &App) -> Vec<VirtualStop> {
        self.0
            .blocks
            .borrow()
            .iter()
            .filter_map(|block| {
                let (prompt, reply) = block.stop.clone()?;
                Some(VirtualStop {
                    key: block.key.clone(),
                    prompt,
                    reply,
                })
            })
            .collect()
    }

    fn top_of(&self, key: &str, _: &App) -> Option<f32> {
        // Where a block drawn is, from the view's top; one not drawn has no place until it is brought.
        let at = self.index_of(key)?;
        let (item, view) = (
            self.0.list.bounds_for_item(at)?,
            self.0.list.viewport_bounds(),
        );
        Some(f32::from(item.top() - view.top()))
    }

    fn bring(&self, key: &str, offset: f32, _: &mut App) {
        if let Some(at) = self.index_of(key) {
            self.0.list.scroll_to(ListOffset {
                item_ix: at,
                offset_in_item: px(-offset),
            });
        }
    }

    fn bring_item(&self, item: &str, _: &mut App) -> bool {
        let at = self
            .0
            .blocks
            .borrow()
            .iter()
            .position(|block| block.items.iter().any(|one| &**one == item));
        match at {
            Some(at) => {
                self.0.list.scroll_to_reveal_item(at);
                true
            }
            None => false,
        }
    }
}

type RenderBlock = Rc<dyn Fn(usize, &mut Window, &mut App) -> Vec<Held>>;
type EndingOf = Rc<dyn Fn(usize) -> Ending>;
type DrawnFrom = Rc<dyn Fn(usize) -> Option<DrawnOf>>;

/// All a block is drawn from, compared to know whether it is drawn again ([`VirtualBlocks::drawn_from`]).
#[derive(Clone)]
pub struct DrawnOf {
    of: Rc<dyn Any>,
    same: fn(&dyn Any, &dyn Any) -> bool,
    /// Whether it says itself what it said, whatever is around it.
    says: fn(&dyn Any, &dyn Any) -> bool,
    every_frame: bool,
}

impl DrawnOf {
    pub fn new<T: PartialEq + 'static>(of: T) -> DrawnOf {
        DrawnOf {
            of: Rc::new(of),
            same: |one, other| {
                let (one, other) = (one.downcast_ref::<T>(), other.downcast_ref::<T>());
                one.is_some() && one == other
            },
            says: |_, _| false,
            every_frame: false,
        }
    }

    /// Of what a block says itself and what is around it, told apart by [`SaysItself`].
    pub fn around<T: SaysItself + 'static>(of: T) -> DrawnOf {
        DrawnOf {
            says: |one, other| {
                let (one, other) = (one.downcast_ref::<T>(), other.downcast_ref::<T>());
                matches!((one, other), (Some(one), Some(other)) if one.says_the_same(other))
            },
            ..DrawnOf::new(of)
        }
    }

    /// Of one drawn in every frame it shows in all the same: compared only to know, out of the view, whether it is as tall
    /// as it was.
    pub fn every_frame(self) -> DrawnOf {
        DrawnOf {
            every_frame: true,
            ..self
        }
    }
}

impl PartialEq for DrawnOf {
    fn eq(&self, other: &DrawnOf) -> bool {
        (self.same)(&*self.of, &*other.of)
    }
}

/// What a block is drawn from, part of which it says itself.
pub trait SaysItself: PartialEq {
    /// Whether it says itself what `other` did: how tall it is then changes only by what is around it, which is seldom.
    fn says_the_same(&self, other: &Self) -> bool;
}

/// All a block's row is drawn from: what its consumer draws it from, where it stands, and how wide its column is.
type Of = (Option<DrawnOf>, Set, bool);

/// Whether a block that isn't drawn from what it was says itself, and stands, as it did.
fn says_the_same((one, stood, was): &Of, (other, stands, is): &Of) -> bool {
    let says = match (one, other) {
        (Some(one), Some(other)) => (one.says)(&*one.of, &*other.of),
        _ => false,
    };
    says && stood == stands && was == is
}

/// A long thread, drawn in part: the scroller, and in it each block near the view in the thread's column.
#[derive(IntoElement)]
pub struct VirtualBlocks {
    blocks: Blocks,
    render: RenderBlock,
    ending: EndingOf,
    from: DrawnFrom,
    wide: bool,
    label: Option<SharedString>,
    top: f32,
    roomed: bool,
    gutter: ScrollbarGutter,
}

impl VirtualBlocks {
    /// The thread `blocks` keeps, each block drawn by `render` as the parts of the flow it holds.
    pub fn new(
        blocks: &Blocks,
        render: impl Fn(usize, &mut Window, &mut App) -> Vec<Held> + 'static,
    ) -> VirtualBlocks {
        VirtualBlocks {
            blocks: blocks.clone(),
            render: Rc::new(render),
            ending: Rc::new(|_| Ending::default()),
            from: Rc::new(|_| None),
            wide: false,
            label: None,
            top: 0.,
            roomed: false,
            gutter: ScrollbarGutter::Auto,
        }
    }

    /// The thread's name, for assistive technology, as [`Thread`](crate::thread::Thread) has it.
    pub fn label(mut self, label: impl Into<SharedString>) -> VirtualBlocks {
        self.label = Some(label.into());
        self
    }

    /// Room over its first block, in px, which scrolls with it.
    pub fn top(mut self, top: f32) -> VirtualBlocks {
        self.top = top;
        self
    }

    /// When its scrollbar has its room (`scrollbar-gutter`): the list is what scrolls, and its scrollbar is its own.
    pub fn gutter(mut self, gutter: ScrollbarGutter) -> VirtualBlocks {
        self.gutter = gutter;
        self
    }

    /// Its last block is only the room at its end ([`clear`](crate::task_face::clear)): the thread ends with the block
    /// before it, whose last turn's actions keep their room out of that one.
    pub fn roomed(mut self, roomed: bool) -> VirtualBlocks {
        self.roomed = roomed;
        self
    }

    /// All that each block is drawn from: one for which it is as it was, where it was, is taken from the last frame. None
    /// for one drawn in every frame of the thread.
    pub fn drawn_from(
        mut self,
        from: impl Fn(usize) -> Option<DrawnOf> + 'static,
    ) -> VirtualBlocks {
        self.from = Rc::new(from);
        self
    }

    /// How each block ends, which the block after it is spaced against.
    pub fn ending(mut self, ending: impl Fn(usize) -> Ending + 'static) -> VirtualBlocks {
        self.ending = Rc::new(ending);
        self
    }

    /// The wider column (`ThreadMeasure`'s `wide`).
    pub fn wide(mut self, wide: bool) -> VirtualBlocks {
        self.wide = wide;
        self
    }
}

/// What stands for the end of the block before: nothing drawn, with its rhythm and its actions row for the
/// selectors that read them, and the margin under it.
fn stand_in(ending: Ending) -> El {
    let mut before = match ending.under > 0. {
        true => El::new().style("margin-bottom", format!("{}px", ending.under)),
        false => El::new().style("display", "none"),
    };
    if let Some(rhythm) = ending.rhythm {
        before = before.attr("data-rhythm", rhythm.name());
    }
    if ending.actions {
        before = before.child(El::new().attr("data-turn-actions", ""));
    }
    before
}

/// How a block is set among the others.
#[derive(Clone, PartialEq)]
struct Set {
    key: SharedString,
    /// How the block before it ends.
    before: Option<Ending>,
    /// It is the thread's end: its column's, for the rule that keeps the last turn's actions out of the room left there, as
    /// each block is a column of its own here.
    last: bool,
    room: f32,
    /// The margin under its last part that the block after it has instead.
    under: f32,
}

impl Set {
    fn of(at: usize, blocks: &Blocks, ending: &EndingOf, roomed: bool, top: f32) -> Set {
        let (key, count) = {
            let blocks = blocks.0.blocks.borrow();
            (blocks[at].key.clone(), blocks.len())
        };
        Set {
            key,
            before: at.checked_sub(1).map(|before| ending(before)),
            last: at + 1 + usize::from(roomed) == count,
            // The room over the thread is the first block's own: the list's padding is out of its view, and a block
            // scrolled into it would go before it is out of sight.
            room: if at == 0 { top } else { 0. },
            under: if at + 1 < count { ending(at).under } else { 0. },
        }
    }
}

/// One block in the thread's column: `.measure > .thread`, after the stand-in for the block before it, named by its key,
/// which stays with it as blocks come before it.
fn block(set: &Set, held: Vec<Held>, wide: bool) -> AnyElement {
    let Set {
        key,
        before,
        last,
        room,
        under,
    } = set.clone();
    let mut thread = el(&STYLES, "thread")
        .attr("data-arrivals", "")
        .when(last, |thread| thread.attr("data-thread-column", ""))
        // Collapsed with its last part's own, it leaves nothing.
        .when(under > 0., |thread| {
            thread.style("margin-bottom", format!("-{under}px"))
        })
        .id(SharedString::from(format!("block-{key}")));
    if let Some(before) = before {
        thread = thread.child(stand_in(before));
    }
    let thread = holding(thread, held);
    // A row of its own, so the first part's margin stays inside it: a list's rows are measured each by itself.
    div()
        .flex()
        .flex_col()
        .w_full()
        .pt(px(room))
        .child(el(&STYLES, if wide { "measure wide" } else { "measure" }).child(thread))
        .into_any_element()
}

type RenderAt = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

/// Every block of the thread, drawn where it isn't seen as all of it is copied, so the copy has those the list doesn't draw
/// (the web draws each a selection spans).
struct Whole {
    blocks: Blocks,
    count: usize,
    make: RenderAt,
}

impl Element for Whole {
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
        let style = Style {
            position: Position::Absolute,
            inset: Edges::all(px(0.).into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // The list before it is laid out by now.
        self.blocks.settle_middle(window);
        let (count, make) = (self.count, self.make.clone());
        whole(window, cx, |window, cx| {
            let room = size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::MinContent,
            );
            for at in 0..count {
                // Under an id of its own, so what the list keeps of the block it draws there stays the list's.
                let block = make(at, window, cx);
                let mut block = div().id(("whole", at)).child(block).into_any_element();
                block.layout_as_root(room, window, cx);
                window.with_absolute_element_offset(point(px(0.), AWAY), |window| {
                    block.prepaint(window, cx)
                });
            }
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// Which of the blocks out of sight are looked at again, for being as tall as they were: a few once nothing moves, and then a few more.
#[derive(Default)]
struct Looks {
    /// How many may be in the next frame.
    due: usize,
    /// More wait for nothing to move.
    waits: bool,
    /// Where the thread was, and when it last was elsewhere.
    top: (usize, Pixels),
    scrolled: Option<Instant>,
}

/// Has `looks` drawn by once nothing moves, and the thread hasn't scrolled for a moment.
fn look_again(looks: Entity<Looks>, window: &mut Window, cx: &mut App) {
    window.once_still(cx, move |window, cx| {
        let now = motion::now(cx);
        let scrolls =
            (looks.read(cx).scrolled).is_some_and(|at| now.saturating_duration_since(at) < RESTS);
        if scrolls {
            return look_again(looks, window, cx);
        }
        // Its view hears nothing of it: one whose rows are drawn from how often it was told that anything changed would
        // have them all looked at again for this, and for ever.
        looks.update(cx, |looks, _| (looks.due, looks.waits) = (AROUND, false));
        window.refresh();
    });
}

/// Far over the window, where nothing drawn is seen or pressed.
const AWAY: Pixels = px(-1_000_000.);

impl RenderOnce for VirtualBlocks {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Kept for as long as the thread is on screen, and made anew as it comes back.
        let thread = Rc::as_ptr(&self.blocks.0) as usize;
        let opened = window.use_keyed_state(("thread-opened", thread), cx, |_, cx| motion::now(cx));
        let opened = *opened.read(cx);
        self.blocks.drawn(opened, cx);
        let (render, ending, wide, roomed) = (self.render, self.ending, self.wide, self.roomed);
        let (blocks, top, from) = (self.blocks.clone(), self.top, self.from);
        let set = {
            let (blocks, ending) = (blocks.clone(), ending.clone());
            move |at: usize| Set::of(at, &blocks, &ending, roomed, top)
        };
        let of: Rc<dyn Fn(usize) -> Of> = {
            let set = set.clone();
            Rc::new(move |at| (from(at), set(at), wide))
        };
        let looks = window.use_keyed_state(("thread-looks", thread), cx, |_, _| Looks::default());
        let due = looks.update(cx, |looks, cx| {
            let top = self.blocks.0.list.logical_scroll_top();
            if std::mem::replace(&mut looks.top, (top.item_ix, top.offset_in_item))
                != (top.item_ix, top.offset_in_item)
            {
                looks.scrolled = Some(motion::now(cx));
            }
            std::mem::take(&mut looks.due)
        });
        if self.blocks.measure_changed(&*of, due) && !looks.read(cx).waits {
            looks.update(cx, |looks, _| looks.waits = true);
            look_again(looks, window, cx);
        }
        let make: RenderAt = Rc::new(move |at, window, cx| {
            let set = set(at);
            let held = arrivals::within(Some(opened), || render(at, window, cx));
            block(&set, held, wide)
        });
        let whole = Whole {
            blocks: self.blocks.clone(),
            count: self.blocks.len(),
            make: make.clone(),
        };
        let measured = self.blocks.clone();
        let mut drawn = list(self.blocks.0.list.clone(), move |at, window, cx| {
            let of = of(at);
            let id = of.1.key.clone();
            (measured.0.measured.borrow_mut()).insert(id.clone(), of.clone());
            let rise = measured.rise_of(&id, window, cx);
            let drawn = if of.0.as_ref().is_none_or(|of| of.every_frame) {
                make(at, window, cx)
            } else {
                let make = make.clone();
                kept(
                    SharedString::from(format!("kept-{id}")),
                    of,
                    move |window, cx| make(at, window, cx),
                )
                // As it scrolls it is put where it comes to be, not drawn again there in every frame.
                .travels(true)
                .into_any_element()
            };
            match rise.is_none() {
                true => drawn,
                false => moved(div().w_full().child(drawn), rise).into_any_element(),
            }
        })
        .size_full();
        drawn.style().scrollbar_gutter = Some(self.gutter);
        // The room over the thread is kept clear of what Tab reaches (`scroll-padding-top`).
        drawn.style().scroll_padding.top = Some(px(top).into());
        let drawn = div().relative().size_full().child(drawn).child(whole);
        match self.label {
            None => drawn.into_any_element(),
            Some(label) => div()
                .id("thread")
                .role(Role::Region)
                .aria_label(label)
                .size_full()
                .child(drawn)
                .observe()
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::{Duration, Instant},
    };

    use althar_kit::{
        css::{El, kept},
        dom::{Rhythm, virtual_thread::VirtualThread as _},
        foundations::vocabulary::ToolKind,
        observe::Observe as _,
        primitives::{Button, HoverCard, ModelInfo},
        text::Selection,
    };
    use gpui_kit::{
        AnyElement, App, AppContext as _, Bounds, Context, InteractiveElement as _, IntoElement,
        ListOffset, Modifiers, MouseButton, ParentElement as _, Render, Role, SharedString,
        StatefulInteractiveElement as _, Styled as _, Window, div, point, px, size,
    };

    use althar_kit_reads::markdown::Markdown;

    use super::{AROUND, Block, Blocks, DrawnOf, Ending, NameAt, SaysItself, VirtualBlocks};
    use crate::{
        flow_test::{after, app, frame, keys, named, nodes, open, opus, read},
        part::{Held, IntoEl as _, Landing},
        selecting::Selecting,
        task_face::TaskFace,
        tool::Tool,
        turn::{Turn, prose},
        worked_for::WorkedFor,
        you::You,
    };

    fn blocks(keys: &[&str]) -> Vec<Block> {
        keys.iter()
            .map(|key| Block {
                key: (*key).into(),
                stop: key
                    .starts_with('y')
                    .then(|| (format!("asked {key}").into(), "answered".into())),
                items: vec![format!("item-{key}").into()],
            })
            .collect()
    }

    #[test]
    fn it_has_the_blocks_it_was_last_given() {
        let thread = Blocks::new();
        assert!(thread.is_empty());
        thread.set(blocks(&["y1", "t1", "y2"]));
        assert_eq!(thread.len(), 3);
        assert_eq!(thread.list().item_count(), 3);
        thread.set(blocks(&["y0", "y1", "t1", "y2", "t2"]));
        assert_eq!(thread.list().item_count(), 5);
        thread.set(blocks(&["y1"]));
        assert_eq!(thread.list().item_count(), 1);
    }

    #[test]
    fn it_follows_its_bottom_from_the_start() {
        assert!(Blocks::new().follows());
    }

    #[test]
    fn it_tells_the_navigator_every_message_it_holds_drawn_or_not() {
        let cx = app();
        let thread = Blocks::new();
        thread.set(blocks(&["y1", "t1", "y2", "t2"]));
        cx.update(|cx| {
            let stops = thread.stops(cx);
            assert_eq!(
                stops.iter().map(|stop| &*stop.key).collect::<Vec<_>>(),
                ["y1", "y2"]
            );
            assert_eq!(&*stops[0].prompt, "asked y1");
            assert!(thread.bring_item("item-t2", cx));
            assert!(!thread.bring_item("nowhere", cx));
        });
    }

    #[test]
    fn its_stops_are_the_same_ones_until_one_says_otherwise() {
        let cx = app();
        let thread = Blocks::new();
        let long = "word ".repeat(100);
        let said = |reply: &str| {
            let mut said = blocks(&["y1", "t1", "y2"]);
            said[2].stop = Some(("asked".into(), reply.to_owned().into()));
            said
        };
        cx.update(|cx| {
            thread.set(said(&long));
            let first = thread.thread_stops(cx);
            assert_eq!(first.len(), 2);
            thread.set(said(&long));
            assert!(Rc::ptr_eq(&first, &thread.thread_stops(cx)));
            // A reply still coming in, longer already than a preview says.
            thread.set_one(2, said(&format!("{long} and more")).remove(2));
            assert!(Rc::ptr_eq(&first, &thread.thread_stops(cx)));
            thread.set_one(2, said("Done.").remove(2));
            let other = thread.thread_stops(cx);
            assert_eq!(&*other[1].reply, "Done.");
            thread.set(blocks(&["y0", "y1", "t1"]));
            assert_eq!(&*thread.thread_stops(cx)[0].key, "y0");
        });
    }

    #[test]
    fn it_remembers_a_thread_opened_again() {
        let cx = app();
        cx.update(|cx| {
            let first = Blocks::remembered("thread-1", cx);
            first.set(blocks(&["y1", "t1"]));
            assert_eq!(Blocks::remembered("thread-1", cx).len(), 2);
            assert_eq!(Blocks::remembered("thread-2", cx).len(), 0);
        });
    }

    /// A thread of `count` blocks, a message of the person's and the turn that answered it by turns, in a window a
    /// little smaller than a laptop's.
    fn long_thread(count: usize) -> (Blocks, Vec<Block>) {
        let keys: Vec<Block> = (0..count)
            .map(|at| Block {
                key: format!("b{at}").into(),
                stop: at
                    .is_multiple_of(2)
                    .then(|| (format!("asked {at}").into(), "answered".into())),
                items: vec![format!("item-{at}").into()],
            })
            .collect();
        let thread = Blocks::new();
        thread.set(keys.clone());
        (thread, keys)
    }

    fn draw_block(at: usize, window: &mut Window, cx: &mut App) -> Vec<Held> {
        if at.is_multiple_of(2) {
            return vec![Held::part(
                You::new(("you", at))
                    .said(format!("Refunds should rate-limit like charges do. Match the headers exactly. ({at})"))
                    .at("2h ago"),
                window,
                cx,
            )];
        }
        let model = ModelInfo {
            id: "opus".into(),
            name: "Claude Opus 5".into(),
            short: "Opus 5".into(),
            ..ModelInfo::default()
        };
        vec![Held::part(
            Turn::model(("turn", at), model)
                .at("2h ago")
                .part(Tool::new(("read", at), ToolKind::Read, "Read", "src/charges/limit.ts").meta("42 lines").into_el(window, cx))
                .part(Tool::new(("run", at), ToolKind::Run, "Ran", "pnpm test refunds").took("4s").into_el(window, cx))
                .part(prose(false).text(format!(
                    "Refunds now share the partner budget with charges and answer 429 with Retry-After in seconds. \
                     Tests and lint pass. The refund router was added after the limiter and never wrapped, so it now \
                     goes through the same bucket as charges do. ({at})"
                )))
                .copy("Done."),
            window,
            cx,
        )]
    }

    fn ending(at: usize) -> Ending {
        Ending {
            rhythm: at.is_multiple_of(2).then_some(Rhythm::You),
            actions: at % 2 == 1,
            under: 0.,
        }
    }

    /// How far under its place the first line that says `words` is drawn, a while on when what brought it in is over.
    fn below(words: &str, cx: &mut gpui_kit::VisualTestContext) -> f32 {
        let top = |cx: &mut gpui_kit::VisualTestContext| {
            read(cx);
            let lines = cx.update(|window, _| althar_kit::observe::painted_text(window));
            let line = lines.iter().find(|line| line.text.contains(words));
            f32::from(
                line.unwrap_or_else(|| panic!("no line says {words}"))
                    .bounds
                    .top(),
            )
        };
        let now = top(cx);
        after(Duration::from_secs(1), cx);
        now - top(cx)
    }

    /// `keys`' blocks, then the room at the thread's end, which holds nothing.
    fn roomed(keys: &[&str]) -> Vec<Block> {
        let mut all = blocks(keys);
        all.push(Block {
            key: "closing".into(),
            ..Block::default()
        });
        all
    }

    /// A window with `thread`, each block a line that says its key.
    fn lines<'a>(
        thread: &Blocks,
        app: &'a mut gpui_kit::TestAppContext,
    ) -> &'a mut gpui_kit::VisualTestContext {
        let thread = thread.clone();
        open(app, move |_, _| {
            let drawn = thread.clone();
            let list = VirtualBlocks::new(&thread, move |at, _, _| {
                let key = drawn.0.blocks.borrow()[at].key.clone();
                vec![Held::El(prose(false).text(format!("says {key}")))]
            });
            let list = list.drawn_from(|at| Some(DrawnOf::new(at)));
            div().w(px(900.)).h(px(800.)).child(list).into_any_element()
        })
    }

    #[test]
    fn what_comes_at_its_end_rises_into_its_place() {
        let mut app = app();
        let thread = Blocks::new();
        thread.set(roomed(&["y1"]));
        let cx = lines(&thread, &mut app);
        // What it opens with is the thread.
        thread.set(roomed(&["y1", "t1"]));
        assert_eq!(below("says t1", cx), 0.);
        thread.set(roomed(&["y1", "t1", "t2"]));
        assert_eq!(below("says t2", cx), 6.);
        // Only the newcomer moves, and once.
        thread.set(roomed(&["y1", "t1", "t2", "t3"]));
        assert_eq!(below("says t2", cx), 0.);
        assert_eq!(below("says t3", cx), 0.);
    }

    #[test]
    fn nothing_rises_that_was_there_or_takes_anothers_place() {
        let mut app = app();
        let thread = Blocks::new();
        thread.set(roomed(&["y1", "waiting"]));
        let cx = lines(&thread, &mut app);
        after(Duration::from_secs(1), cx);
        // A placeholder's, by what it held.
        thread.set(roomed(&["y1", "t1"]));
        assert_eq!(below("says t1", cx), 0.);
        // What came before, read as the person scrolls up.
        thread.set(roomed(&["t0", "y1", "t1"]));
        assert_eq!(below("says t0", cx), 0.);
        // The person's own, which comes from their composer.
        thread.set(roomed(&["t0", "y1", "t1", "y2"]));
        assert_eq!(below("says y2", cx), 0.);
        // Another thread's worth.
        thread.set(roomed(&[
            "t0", "y1", "t1", "y2", "a", "b", "c", "d", "e", "f", "g",
        ]));
        assert_eq!(below("says g", cx), 0.);
    }

    #[test]
    fn what_lands_in_a_turn_rises_and_its_actions_with_it() {
        let mut app = app();
        let done = Rc::new(Cell::new(false));
        let landed = done.clone();
        let cx = open(&mut app, move |window, cx| {
            let mut landing = Landing::default();
            landing.add("worked", [Held::El(prose(false).text("Worked for 2s"))]);
            let mut turn = Turn::model("turn", opus());
            if landed.get() {
                landing.add("said", [Held::El(prose(false).text("It is done."))]);
                turn = turn.copy("It is done.");
            }
            let turn = turn.landing(landing).into_el(window, cx);
            div().w(px(600.)).child(turn).into_any_element()
        });
        after(Duration::from_secs(1), cx);
        done.set(true);
        frame(cx);
        let copy = |cx: &mut gpui_kit::VisualTestContext| {
            let copy = named(Role::Button, "Copy", cx).expect("Copy");
            f32::from(copy.bounds.top())
        };
        let coming = copy(cx);
        assert_eq!(below("It is done.", cx), 6.);
        assert_eq!(coming - copy(cx), 6.);
        assert_eq!(below("Worked for 2s", cx), 0.);
    }

    fn show<'a>(
        thread: &Blocks,
        app: &'a mut gpui_kit::TestAppContext,
    ) -> &'a mut gpui_kit::VisualTestContext {
        let thread = thread.clone();
        open(app, move |_, _| {
            div()
                .w(px(900.))
                .h(px(800.))
                .child(VirtualBlocks::new(&thread, draw_block).ending(ending))
                .into_any_element()
        })
    }

    /// With its navigator, it comes to rest whatever its view's height, wherever that leaves its messages: a window that
    /// went on being drawn cost a processor for as long as the thread was open.
    #[test]
    fn it_comes_to_rest_with_its_navigator_at_its_bottom() {
        for height in (300..800).step_by(60) {
            let mut app = app();
            let (thread, _) = long_thread(20);
            let drawn = Rc::new(std::cell::Cell::new(0));
            let (shown, count) = (thread.clone(), drawn.clone());
            let cx = open(&mut app, move |_, _| {
                count.set(count.get() + 1);
                // As the screens do: what a block holds may have changed.
                shown.list().remeasure();
                let blocks = VirtualBlocks::new(&shown, draw_block).ending(ending);
                div()
                    .w(px(520.))
                    .h(px(height as f32))
                    .child(TaskFace::new("face").blocks(&shown, blocks))
                    .into_any_element()
            });
            let next = |cx: &mut gpui_kit::VisualTestContext| {
                cx.update(|window, cx| window.simulate_next_frame(cx));
                cx.run_until_parked();
            };
            for _ in 0..5 {
                next(cx);
            }
            assert!(thread.follows());
            // As a caret, or a figure in the bar, has it drawn again.
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            let before = drawn.get();
            for _ in 0..10 {
                next(cx);
            }
            assert_eq!(drawn.get(), before, "a view {height} px tall");
        }
    }

    #[test]
    fn it_opens_a_long_thread_at_its_bottom_drawing_only_what_is_near_it() {
        let mut app = app();
        let (thread, _) = long_thread(400);
        let cx = show(&thread, &mut app);
        let articles: Vec<_> = nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Article)
            .collect();
        // What fits in 800 px and 900 px either side of it, never the four hundred.
        assert!(
            articles.len() > 2 && articles.len() < 60,
            "{} articles drawn",
            articles.len()
        );
        assert!(thread.follows());
        // Its last block ends at the view's bottom: the window is 16 px in, and 800 px tall.
        let lowest = articles
            .iter()
            .map(|node| f32::from(node.bounds.bottom()))
            .fold(0., f32::max);
        assert!(
            (lowest - 816.).abs() < 40.,
            "the last block ends at {lowest}"
        );
    }

    /// A turn's work shut by a press, what is under it comes up in the frame that shows it shut, wherever in the thread the
    /// view is: a press there meanwhile would find nothing.
    #[test]
    fn what_is_under_a_fold_comes_up_as_it_shuts() {
        for followed in [true, false] {
            let mut app = app();
            let (thread, _) = long_thread(12);
            let shown = thread.clone();
            // In a part of the window kept between frames, as a screen is.
            let screens = Rc::new(Cell::new(0));
            let drawn = screens.clone();
            let screen = move || {
                drawn.set(drawn.get() + 1);
                let list = VirtualBlocks::new(&shown, |at, window, cx| {
                    if at % 2 == 0 {
                        return draw_block(at, window, cx);
                    }
                    let read = Tool::new(("read", at), ToolKind::Read, "Read", "limit.ts");
                    let work = WorkedFor::new(("work", at), "Worked for 4s")
                        .default_open(true)
                        .held([Held::part(read, window, cx)]);
                    let model = ModelInfo::default();
                    let turn = Turn::model(("turn", at), model)
                        .part(work.into_el(window, cx))
                        .part(prose(false).text("What it came to, said under its work."));
                    vec![Held::part(turn, window, cx)]
                })
                .ending(ending)
                .drawn_from(|at| Some(DrawnOf::new(at)));
                div().w(px(900.)).h(px(500.)).child(list).into_any_element()
            };
            let cx = open(&mut app, move |_, _| {
                let screen = screen.clone();
                kept("screen", 0, move |_, _| screen()).into_any_element()
            });
            if !followed {
                thread.scroll_by(-10_000.);
            }
            (0..3).for_each(|_| frame(cx));
            assert_eq!(thread.follows(), followed);
            let fold = |cx: &mut gpui_kit::VisualTestContext| {
                let all = nodes(cx);
                let mut folds = all.iter().filter(|one| one.node.is_expanded().is_some());
                let at = folds.next().expect("a turn's work shows").bounds;
                (at.top() > px(16.))
                    .then_some(at)
                    .or_else(|| folds.next().map(|one| one.bounds))
            };
            let at = fold(cx).unwrap();
            let rows = || {
                (0..12)
                    .map(|at| thread.list().bounds_for_item(at))
                    .collect::<Vec<_>>()
            };
            let before = rows();
            cx.simulate_click(at.center(), Modifiers::none());
            cx.run_until_parked();
            let shut = rows();
            // As its chevron turns, the row is drawn alone: it takes the room it took.
            let (before_turning, parts) =
                (screens.get(), cx.update(|window, _| window.kept_counts().0));
            for _ in 0..3 {
                cx.executor().advance_clock(Duration::from_millis(16));
                cx.update(|window, cx| window.simulate_next_frame(cx));
                cx.run_until_parked();
            }
            assert!(cx.update(|window, _| window.kept_counts().0) > parts);
            assert_eq!(screens.get(), before_turning);
            frame(cx);
            assert_eq!(shut, rows(), "followed: {followed}");
            assert_ne!(before, shut);
        }
    }

    /// Read whole, as a screen reader or a driver reads it, the blocks near the view are on the page with their words,
    /// as a browser's are: what the person scrolled past, and what is still to come.
    #[test]
    fn read_whole_it_has_what_is_near_the_view_and_its_words() {
        let mut app = app();
        let (thread, _) = long_thread(400);
        let cx = show(&thread, &mut app);
        thread.scroll_by(-4000.);
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let said: Vec<(String, f32)> = cx
            .update(|window, _| althar_kit::observe::painted_text(window))
            .iter()
            .filter(|line| line.text.starts_with("Refunds should rate-limit"))
            .map(|line| (line.text.to_string(), f32::from(line.bounds.center().y)))
            .collect();
        let (above, below) = (
            said.iter().filter(|(_, y)| *y < 16.).count(),
            said.iter().filter(|(_, y)| *y > 816.).count(),
        );
        assert!(above > 0 && below > 0, "{said:?}");
        let mut order = said.clone();
        order.sort_by(|(_, one), (_, other)| one.total_cmp(other));
        assert_eq!(said, order, "read from the top down");
    }

    #[test]
    fn its_navigator_is_as_it_would_be_drawn_anew_as_the_thread_scrolls_and_it_is_pointed_at() {
        let mut app = app();
        // A tick going from one look to another starts from the one it has, stale or not.
        app.update(|cx| cx.set_reduce_motion(true));
        let (thread, _) = long_thread(60);
        let asks = app.update(|cx| cx.new(|_| ()));
        let (shown, asked) = (thread.clone(), asks.clone());
        let cx = open(&mut app, move |_, cx| {
            asked.read(cx);
            let list = VirtualBlocks::new(&shown, draw_block).ending(ending);
            div()
                .w(px(900.))
                .h(px(800.))
                .child(TaskFace::new("face").blocks(&shown, list))
                .into_any_element()
        });
        let read = |cx: &mut gpui_kit::VisualTestContext| {
            // As one frame drew it.
            frame(cx);
            let stops = nodes(cx).into_iter().filter(|node| {
                node.node.role() == Role::Button && node.node.aria_current().is_some()
            });
            stops
                .map(|node| {
                    (
                        node.node.label().unwrap_or_default().to_owned(),
                        node.bounds,
                    )
                })
                .collect::<Vec<_>>()
        };
        let settled = |cx: &mut gpui_kit::VisualTestContext| {
            // Frames that keep what is the same, as the app's do: `frame` draws the whole window.
            for _ in 0..12 {
                asks.update(cx, |_, cx| cx.notify());
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                    window.draw(cx).clear(cx);
                });
                cx.executor().advance_clock(Duration::from_millis(100));
                cx.run_until_parked();
            }
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        };
        settled(cx);
        let mut seen = Vec::new();
        for _ in 0..6 {
            thread.scroll_by(-900.);
            settled(cx);
            let current = read(cx);
            assert_eq!(current.len(), 1, "one is being read: {current:?}");
            seen.push(current[0].0.clone());
        }
        seen.dedup();
        assert!(seen.len() > 3, "it moves with the thread: {seen:?}");
        // Pointed at, a tick and those about it widen, and its preview opens.
        let at = read(cx)[0].1.center();
        cx.simulate_mouse_move(at, None, Modifiers::none());
        settled(cx);
        cx.simulate_mouse_move(at - point(px(0.), px(24.)), None, Modifiers::none());
        settled(cx);
        cx.simulate_mouse_move(point(px(200.), px(300.)), None, Modifiers::none());
        settled(cx);
    }

    /// A long thread whose blocks are kept, scrolled as the app scrolls it: each frame keeps what is the same, and puts what
    /// only moved where it comes to be.
    struct Scrolled<'a> {
        thread: Blocks,
        asks: gpui_kit::Entity<()>,
        /// The blocks whose button was pressed, in turn.
        pressed: Rc<RefCell<Vec<usize>>>,
        selection: gpui_kit::Entity<Selection>,
        cx: &'a mut gpui_kit::VisualTestContext,
    }

    impl Scrolled<'_> {
        /// `card`: the block, if any, whose button has its card open.
        fn over(app: &mut gpui_kit::TestAppContext, card: Option<usize>) -> Scrolled<'_> {
            // What goes from one look to another starts from the one it has, stale or not.
            app.update(|cx| cx.set_reduce_motion(true));
            let (thread, _) = long_thread(60);
            let (asks, selection) = app.update(|cx| (cx.new(|_| ()), cx.new(|_| Selection::new())));
            let pressed = Rc::new(RefCell::new(Vec::new()));
            let (shown, asked, over) = (thread.clone(), asks.clone(), selection.clone());
            let presses = pressed.clone();
            let cx = open(app, move |_, cx| {
                asked.read(cx);
                let presses = presses.clone();
                let block = move |at: usize, window: &mut Window, cx: &mut App| {
                    let presses = presses.clone();
                    let mut held = draw_block(at, window, cx);
                    held.push(Held::Any(
                        div()
                            .id(("press", at))
                            .w(px(700.))
                            .h(px(60.))
                            .role(Role::Button)
                            .aria_label(format!("press {at}"))
                            .on_click(move |_, _, _| presses.borrow_mut().push(at))
                            .observe()
                            .into_any_element(),
                    ));
                    held.push(Held::Any(
                        HoverCard::new(
                            SharedString::from(format!("card-{at}")),
                            Button::new(SharedString::from(format!("of-{at}")), format!("of {at}")),
                            div().child(format!("more of {at}")),
                            format!("more of {at}"),
                        )
                        .default_open(card == Some(at))
                        .into_any_element(),
                    ));
                    held
                };
                let list = VirtualBlocks::new(&shown, block)
                    .ending(ending)
                    .drawn_from(|at| Some(DrawnOf::new(at)));
                let face = TaskFace::new("face")
                    .blocks(&shown, list)
                    .selecting(Selecting::new(&over));
                div().w(px(900.)).h(px(800.)).child(face).into_any_element()
            });
            let mut scrolled = Scrolled {
                thread,
                asks,
                pressed,
                selection,
                cx,
            };
            scrolled.by(-900.);
            scrolled.rests();
            scrolled
        }

        /// Draws the next frame, as the app would.
        fn frame(&mut self) {
            self.asks.update(self.cx, |_, cx| cx.notify());
            self.cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }

        fn by(&mut self, distance: f32) {
            self.thread.scroll_by(distance);
            self.frame();
        }

        fn rests(&mut self) {
            for _ in 0..8 {
                self.cx.executor().advance_clock(Duration::from_millis(100));
                self.cx.run_until_parked();
                self.frame();
            }
        }

        fn nothing_stale(&mut self, at: &str) {
            let stale = self.cx.update(|window, cx| window.stale_in_frame(cx));
            assert_eq!(stale, None, "{at}");
        }

        /// The button drawn under `at`, by a frame drawn whole.
        fn under(&mut self, at: gpui_kit::Point<gpui_kit::Pixels>) -> Option<usize> {
            frame(self.cx);
            let found = nodes(self.cx).into_iter().find(|node| {
                node.node.role() == Role::Button
                    && node.node.label().is_some_and(|it| it.starts_with("press "))
                    && node.bounds.contains(&at)
            })?;
            found.node.label()?.strip_prefix("press ")?.parse().ok()
        }
    }

    #[test]
    fn a_press_in_a_thread_that_scrolls_is_on_what_shows_there() {
        let mut app = app();
        let mut thread = Scrolled::over(&mut app, None);
        let at = point(px(450.), px(400.));
        let mut hits = 0;
        for step in 0..40 {
            thread.by(if step < 25 { -52. } else { 44. });
            thread.by(-8.);
            thread.cx.simulate_click(at, Modifiers::none());
            let pressed = thread.pressed.borrow_mut().pop();
            assert_eq!(pressed, thread.under(at), "step {step}");
            hits += usize::from(pressed.is_some());
        }
        assert!(hits > 5, "{hits} on a button");
    }

    #[test]
    fn a_thread_that_scrolls_shows_what_it_would_drawn_whole() {
        let mut app = app();
        let mut thread = Scrolled::over(&mut app, None);
        let drawn = |cx: &mut gpui_kit::VisualTestContext| cx.update(|w, _| w.kept_counts().0);
        thread.by(-20.);
        let before = drawn(thread.cx);
        for _ in 0..10 {
            thread.by(-20.);
        }
        let each = (drawn(thread.cx) - before) as f32 / 10.;
        assert!(each < 3., "{each} parts drawn anew a frame");
        for step in 0..30 {
            thread.by(if step < 20 { -60. } else { 48. });
            thread.by(-4.);
            thread.nothing_stale(&format!("step {step}"));
        }
    }

    /// It finds that it is at its end only as it is laid out: the way down, drawn by where it was, goes with the next frame.
    #[test]
    fn come_to_its_end_the_way_down_goes() {
        let mut app = app();
        let mut thread = Scrolled::over(&mut app, None);
        thread.by(-400.);
        thread.rests();
        assert!(!thread.thread.follows());
        thread.by(100_000.);
        assert!(thread.thread.follows());
        // No more than the frame it asks for itself.
        thread.cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        });
        thread.cx.run_until_parked();
        let said = |node: &althar_kit::observe::Node| node.node.label() == Some("Latest");
        thread.nothing_stale("at its end");
        frame(thread.cx);
        assert!(!nodes(thread.cx).iter().any(said));
    }

    #[test]
    fn words_selected_go_with_a_thread_that_scrolls() {
        let mut app = app();
        let mut thread = Scrolled::over(&mut app, None);
        let (from, to) = (point(px(120.), px(250.)), point(px(500.), px(520.)));
        thread.by(-40.);
        thread.by(-40.);
        thread
            .cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        thread.frame();
        thread
            .cx
            .simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        thread.frame();
        thread
            .cx
            .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        thread.frame();
        let selected = |thread: &mut Scrolled<'_>| {
            let selection = thread.selection.clone();
            (thread.cx).update(|_, cx| (selection.read(cx).bounds(), selection.read(cx).is_empty()))
        };
        let (was, empty) = selected(&mut thread);
        assert!(!empty, "words are selected");
        for step in 1..6 {
            thread.by(-16.);
            let (now, _) = selected(&mut thread);
            let moved = now.zip(was).map(|(now, was)| now.top() - was.top());
            assert_eq!(
                moved,
                Some(px(16. * step as f32)),
                "where they are is known"
            );
            thread.nothing_stale(&format!("step {step}"));
        }
    }

    #[test]
    fn a_card_open_in_a_thread_that_scrolls_goes_with_what_it_is_of() {
        let mut app = app();
        let mut thread = Scrolled::over(&mut app, Some(55));
        let shown = |cx: &mut gpui_kit::VisualTestContext| {
            frame(cx);
            let all = nodes(cx);
            let of = |role: Role, named: &str| {
                let mut found = all.iter().filter(|node| node.node.role() == role);
                let found = found.find(|node| node.node.label() == Some(named))?;
                Some(found.bounds.top())
            };
            of(Role::Tooltip, "more of 55").zip(of(Role::Button, "of 55"))
        };
        let (card, button) = shown(thread.cx).expect("it is open");
        for step in 0..12 {
            thread.by(-12.);
            thread.nothing_stale(&format!("step {step}"));
        }
        let (card_now, button_now) = shown(thread.cx).expect("it is open still");
        assert_eq!(button_now - button, px(144.));
        assert_eq!(card_now - card, px(144.), "it stands by what it is of");
    }

    #[test]
    fn what_has_the_focus_keeps_it_as_the_thread_scrolls() {
        let mut app = app();
        let mut thread = Scrolled::over(&mut app, None);
        frame(thread.cx);
        let shows = |node: &althar_kit::observe::Node| {
            node.node.label().is_some_and(|it| it.starts_with("of "))
                && node.bounds.top() > px(300.)
        };
        let button = nodes(thread.cx).into_iter().find(shows).expect("one shows");
        let at = button.bounds.center();
        thread.cx.simulate_click(at, Modifiers::none());
        thread.rests();
        let focused = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| window.focused(cx).map(|focus| focus.is_focused(window)))
        };
        assert_eq!(focused(thread.cx), Some(true));
        for step in 0..12 {
            thread.by(-24.);
            assert_eq!(focused(thread.cx), Some(true), "step {step}");
            thread.nothing_stale(&format!("step {step}"));
        }
    }

    #[test]
    fn all_of_it_is_selected_and_copied_what_isnt_drawn_too() {
        let mut app = app();
        let (thread, _) = long_thread(200);
        let selection = app.update(|cx| cx.new(|_| Selection::new()));
        let (shown, over) = (thread.clone(), selection.clone());
        let cx = open(&mut app, move |_, _| {
            let list = VirtualBlocks::new(&shown, draw_block).ending(ending);
            let face = TaskFace::new("face")
                .blocks(&shown, list)
                .selecting(Selecting::new(&over));
            div().w(px(900.)).h(px(800.)).child(face).into_any_element()
        });
        // A press in the conversation gives it the keys.
        cx.simulate_click(point(px(60.), px(400.)), Modifiers::none());
        frame(cx);
        keys(&mod_key("a"), cx);
        frame(cx);
        assert!(!cx.update(|_, cx| selection.read(cx).is_empty()));
        keys(&mod_key("c"), cx);
        frame(cx);
        let copied = cx.update(|_, cx| cx.read_from_clipboard()).expect("a copy");
        let copied = copied.text().expect("its words");
        // From its first message through its middle to its last reply, in order, each once.
        let at = |block: usize| {
            let said: Vec<_> = copied.match_indices(&format!("({block})")).collect();
            assert_eq!(said.len(), 1, "({block})");
            said[0].0
        };
        assert!((1..200).all(|block| at(block - 1) < at(block)));
        // Drawn where it isn't seen: the thread is where it was, at its bottom.
        assert!(thread.follows());
    }

    /// A message long enough to be drawn in part itself, and a list, code and a table in one that are.
    #[test]
    fn all_of_a_long_message_is_copied_what_isnt_drawn_too() {
        let lines = |each: &dyn Fn(usize) -> String, count: usize| -> String {
            (0..count).map(each).collect::<Vec<_>>().join("\n")
        };
        let code = lines(&|at| format!("let a = ({at});"), 2_000);
        let rows = lines(&|at| format!("| why | ({at}) |"), 400);
        for (what, said, count) in [
            ("blocks", lines(&|at| format!("Said ({at}).\n"), 400), 400),
            ("a list", lines(&|at| format!("- item ({at})"), 700), 700),
            ("code", format!("```\n{code}\n```"), 2_000),
            ("a table", format!("| a | b |\n| - | - |\n{rows}"), 400),
        ] {
            let mut app = app();
            let (thread, _) = long_thread(1);
            let selection = app.update(|cx| cx.new(|_| Selection::new()));
            let (shown, over, said) = (thread.clone(), selection.clone(), said.clone());
            let cx = open(&mut app, move |_, _| {
                let said = said.clone();
                let draw = move |_: usize, window: &mut Window, cx: &mut App| {
                    let text = Markdown::new("said", said.clone());
                    let turn = Turn::model("turn", ModelInfo::default());
                    vec![Held::part(turn.part(El::new().element(text)), window, cx)]
                };
                let list = VirtualBlocks::new(&shown, draw).ending(ending);
                let face = TaskFace::new("face")
                    .blocks(&shown, list)
                    .selecting(Selecting::new(&over));
                div().w(px(900.)).h(px(800.)).child(face).into_any_element()
            });
            (0..3).for_each(|_| frame(cx));
            cx.simulate_click(point(px(60.), px(400.)), Modifiers::none());
            frame(cx);
            keys(&mod_key("a"), cx);
            frame(cx);
            keys(&mod_key("c"), cx);
            frame(cx);
            let copied = cx.update(|_, cx| cx.read_from_clipboard()).expect("a copy");
            let copied = copied.text().expect("its words");
            let missing = (0..count).filter(|at| !copied.contains(&format!("({at})")));
            assert_eq!(missing.count(), 0, "{what}, of {count}");
        }
    }

    fn mod_key(key: &str) -> String {
        let secondary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        format!("{secondary}-{key}")
    }

    #[test]
    fn it_draws_what_scrolls_into_view_and_stops_following_once_the_person_scrolls_up() {
        let mut app = app();
        let (thread, _) = long_thread(400);
        let cx = show(&thread, &mut app);
        thread.scroll_by(-4000.);
        frame(cx);
        assert!(!thread.follows());
        let articles = nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Article)
            .count();
        assert!(articles > 2 && articles < 60, "{articles} articles drawn");
    }

    /// One turn of the wheel, however large, goes as far as it says: to the thread's start, over what was never drawn.
    #[test]
    fn a_turn_of_the_wheel_goes_as_far_as_it_says_over_blocks_not_drawn_yet() {
        let mut app = app();
        let (thread, _) = long_thread(400);
        let cx = show(&thread, &mut app);
        let turn = |by: f32, cx: &mut gpui_kit::VisualTestContext| {
            cx.simulate_event(gpui_kit::ScrollEvent {
                position: point(px(300.), px(400.)),
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(by))),
                ..Default::default()
            });
            frame(cx);
        };
        turn(5000., cx);
        let part = thread.list().logical_scroll_top().item_ix;
        assert!(part > 300 && part < 395 && !thread.near_start(), "{part}");
        turn(1_000_000., cx);
        let top = thread.list().logical_scroll_top();
        assert_eq!((top.item_ix, top.offset_in_item), (0, px(0.)));
        assert!(thread.near_start() && !thread.follows());
    }

    /// The margin under a block's last part collapses with the space over the next, as between siblings.
    #[test]
    fn a_margin_under_a_block_collapses_with_the_next_ones_space() {
        let tops = |under: f32| {
            let thread = Blocks::default();
            thread.set(blocks(&["b0", "b1", "b2"]));
            let mut app = app();
            let drawn = thread.clone();
            let cx = open(&mut app, move |_, _| {
                let blocks = VirtualBlocks::new(&drawn, move |_, _, _| {
                    vec![Held::El(
                        El::new()
                            .style("margin-bottom", format!("{under}px"))
                            .element(div().w_full().h(px(100.))),
                    )]
                })
                .ending(move |_| Ending {
                    under,
                    ..Ending::default()
                });
                div()
                    .w(px(600.))
                    .h(px(800.))
                    .child(blocks)
                    .into_any_element()
            });
            frame(cx);
            let mut top = |key: &str| cx.update(|_, cx| thread.top_of(key, cx)).unwrap();
            (top("b1") - top("b0"), top("b2") - top("b1"))
        };
        assert_eq!(tops(0.), (100., 130.));
        assert_eq!(tops(4.), (100., 130.));
        // Taller than the space over the next, it is what stands between them.
        assert_eq!(tops(40.), (100., 140.));
    }

    #[test]
    fn it_brings_a_block_far_off_into_view() {
        let mut app = app();
        let (thread, _) = long_thread(400);
        let cx = show(&thread, &mut app);
        cx.update(|_, cx| thread.bring("b10", 0., cx));
        frame(cx);
        let top = cx.update(|_, cx| thread.top_of("b10", cx));
        assert!(top.is_some_and(|top| top.abs() < 1.), "b10 at {top:?}");
    }

    /// Plain blocks as tall as a test says, in an 800px view.
    #[derive(Clone, Default)]
    struct Column {
        thread: Blocks,
        /// Each block's key and how tall it is.
        list: Rc<RefCell<Vec<(String, f32)>>>,
        /// One drawn in every frame.
        every: Rc<Cell<Option<usize>>>,
        /// What is around them all, where something is; and how many of them were made.
        around: Rc<Cell<Option<u32>>>,
        made: Rc<Cell<usize>>,
    }

    #[derive(PartialEq)]
    struct Within {
        tall: f32,
        around: u32,
    }

    impl SaysItself for Within {
        fn says_the_same(&self, other: &Within) -> bool {
            self.tall == other.tall
        }
    }

    impl Column {
        /// The blocks from `from` up to `to`, each 100px tall.
        fn new(from: usize, to: usize) -> Column {
            let column = Column::default();
            column.set((from..to).map(|at| (format!("b{at}"), 100.)).collect());
            column
        }

        fn set(&self, list: Vec<(String, f32)>) {
            let blocks = list.iter().map(|(key, _)| Block {
                key: key.clone().into(),
                // What always opens a thread holds nothing said.
                items: (key != "opening")
                    .then(|| format!("item-{key}").into())
                    .into_iter()
                    .collect(),
                ..Block::default()
            });
            self.thread.set(blocks.collect());
            *self.list.borrow_mut() = list;
        }

        fn grow(&self, key: &str, tall: f32) {
            let mut list = self.list.borrow_mut();
            (list.iter_mut().find(|one| one.0 == key).unwrap()).1 = tall;
        }

        fn show<'a>(
            &self,
            app: &'a mut gpui_kit::TestAppContext,
        ) -> &'a mut gpui_kit::VisualTestContext {
            let column = self.clone();
            open(app, move |_, _| column.draw(column.around.get()))
        }

        fn draw(&self, around: Option<u32>) -> AnyElement {
            let (list, tall) = (self.list.clone(), self.list.clone());
            let (every, made) = (self.every.get(), self.made.clone());
            let blocks = VirtualBlocks::new(&self.thread, move |at, _, _| {
                made.set(made.get() + 1);
                vec![Held::any(div().w_full().h(px(list.borrow()[at].1)))]
            })
            .drawn_from(move |at| {
                let tall = tall.borrow()[at].1;
                let of = match around {
                    Some(around) => DrawnOf::around(Within { tall, around }),
                    None => DrawnOf::new(tall),
                };
                Some(if every == Some(at) {
                    of.every_frame()
                } else {
                    of
                })
            });
            div()
                .w(px(600.))
                .h(px(800.))
                .child(blocks)
                .into_any_element()
        }

        /// Where a block is, from the view's top.
        fn top(&self, key: &str, cx: &mut gpui_kit::VisualTestContext) -> f32 {
            (cx.update(|_, cx| self.thread.top_of(key, cx)))
                .unwrap_or_else(|| panic!("{key} drawn"))
        }
    }

    #[test]
    fn it_follows_the_bottom_as_blocks_arrive_until_the_person_scrolls_up_from_it() {
        let mut app = app();
        let column = Column::new(0, 300);
        let cx = column.show(&mut app);
        assert_eq!(column.top("b299", cx), 700.);
        let mut more = column.list.borrow().clone();
        more.push(("b300".into(), 240.));
        column.set(more.clone());
        frame(cx);
        assert_eq!(column.top("b300", cx), 560.);
        column.thread.scroll_by(-500.);
        frame(cx);
        let was = column.top("b290", cx);
        more.push(("b301".into(), 100.));
        column.set(more);
        frame(cx);
        assert_eq!(column.top("b290", cx), was);
        assert!(!column.thread.follows());
    }

    /// A block beyond the view, measured once, that comes to say more is as tall as that for the scrollbar.
    #[test]
    fn it_hears_a_block_beyond_the_view_grow() {
        let mut app = app();
        let column = Column::new(0, 12);
        let cx = column.show(&mut app);
        let most = |column: &Column| f32::from(column.thread.0.list.max_offset_for_scrollbar().y);
        assert_eq!(most(&column), 400.);
        column.grow("b1", 184.);
        frame(cx);
        frame(cx);
        assert_eq!(most(&column), 484.);
        assert_eq!(column.top("b11", cx), 700.);
        // Read from further up, what the person reads stays where it was.
        column.thread.scroll_by(-100.);
        frame(cx);
        let was = column.top("b6", cx);
        column.grow("b1", 100.);
        frame(cx);
        frame(cx);
        assert_eq!((most(&column), column.top("b6", cx)), (400., was));
    }

    /// What is around every block moves with any model: those out of sight are looked at a few at a time, not all in a
    /// frame, and one that says something else itself is measured at once.
    #[test]
    fn what_is_around_them_all_moves_and_few_out_of_sight_are_measured_in_a_frame() {
        let mut app = app();
        let column = Column::new(0, 30);
        column.around.set(Some(0));
        let cx = column.show(&mut app);
        let most = |column: &Column| f32::from(column.thread.0.list.max_offset_for_scrollbar().y);
        // Every one was in view once.
        for _ in 0..30 {
            column.thread.scroll_by(-100.);
            frame(cx);
        }
        for _ in 0..30 {
            column.thread.scroll_by(100.);
            frame(cx);
        }
        frame(cx);
        assert_eq!(most(&column), 2200.);
        column.made.set(0);
        frame(cx);
        let still = column.made.get();
        column.around.set(Some(1));
        frame(cx);
        // Eight of 100 px in view, or nine with a part of one at each end.
        assert!(
            column.made.get() <= still + 9 + AROUND,
            "{} made",
            column.made.get()
        );
        assert_eq!(most(&column), 2200.);
        column.around.set(Some(2));
        column.grow("b2", 184.);
        frame(cx);
        assert_eq!(most(&column), 2284.);
    }

    /// While agents work, what is around every block moves all the time: none out of sight is laid out for it as the thread is
    /// scrolled, and all are once it rests, a few at a time.
    #[test]
    fn what_is_out_of_sight_is_looked_at_again_only_once_nothing_moves() {
        let mut app = app();
        let column = Column::new(0, 30);
        column.around.set(Some(0));
        let cx = column.show(&mut app);
        for by in [-100., 100.] {
            for _ in 0..30 {
                column.thread.scroll_by(by);
                frame(cx);
            }
        }
        column.thread.scroll_by(-900.);
        frame(cx);
        let made = |column: &Column, frames: usize, cx: &mut gpui_kit::VisualTestContext| {
            column.made.set(0);
            for _ in 0..frames {
                cx.executor().advance_clock(Duration::from_millis(16));
                cx.run_until_parked();
                frame(cx);
            }
            column.made.get()
        };
        made(&column, 240, cx);
        let still = made(&column, 1, cx);
        for at in 1..60 {
            column.around.set(Some(at));
            column.thread.scroll_by(if at % 20 < 10 { -4. } else { 4. });
            let drawn = made(&column, 1, cx);
            assert!(drawn <= still + 1, "{drawn} made, and {still} at rest");
        }
        // Left alone, each is once, in less than a second: those within reach of the view, and no more then.
        let (drawn, still) = (made(&column, 48, cx), made(&column, 1, cx));
        assert!(drawn > 48 * still + 5, "{drawn}, {still} each at rest");
        assert_eq!(made(&column, 60, cx), 60 * still);
    }

    /// A thread's screen, whose rows are drawn from how often it was told that anything changed, as a conversation's are.
    struct Told {
        column: Column,
        told: u32,
    }

    impl Render for Told {
        fn render(&mut self, _: &mut Window, _: &mut Context<Told>) -> impl IntoElement {
            self.column.draw(Some(self.told))
        }
    }

    #[test]
    fn looking_again_out_of_sight_tells_the_screen_nothing_and_comes_to_an_end() {
        let mut app = app();
        let column = Column::new(0, 30);
        let screen = app.new(|cx| {
            cx.observe_self(|this: &mut Told, _| this.told += 1)
                .detach();
            Told {
                column: column.clone(),
                told: 0,
            }
        });
        let shown = screen.clone();
        let cx = open(&mut app, move |_, _| {
            div().child(shown.clone()).into_any_element()
        });
        for by in [-100., 100.] {
            for _ in 0..30 {
                column.thread.scroll_by(by);
                frame(cx);
            }
        }
        screen.update(cx, |_, cx| cx.notify());
        let made = |frames: usize, cx: &mut gpui_kit::VisualTestContext| {
            column.made.set(0);
            for _ in 0..frames {
                after(Duration::from_millis(16), cx);
            }
            column.made.get()
        };
        let looked = made(300, cx);
        let (told, still) = (screen.read_with(cx, |this, _| this.told), made(1, cx));
        assert!(looked > 300 * still, "{looked}, {still} each at rest");
        assert_eq!(made(60, cx), 60 * still);
        assert_eq!(screen.read_with(cx, |this, _| this.told), told);
    }

    /// A thread opens at its bottom, past where its first block is laid out: the scrollbar knows it all the same.
    #[test]
    fn it_knows_how_tall_what_opens_the_thread_is() {
        let mut app = app();
        let column = Column::new(0, 18);
        column.grow("b0", 20.);
        column.show(&mut app);
        let most = f32::from(column.thread.0.list.max_offset_for_scrollbar().y);
        assert_eq!(most, 920.);
    }

    /// What opens a thread, drawn in every frame it shows in, is as tall as it is once it says less out of sight.
    #[test]
    fn it_hears_what_opens_the_thread_say_less() {
        let mut app = app();
        let column = Column::new(0, 12);
        column.every.set(Some(0));
        column.grow("b0", 184.);
        let cx = column.show(&mut app);
        let most = |column: &Column| f32::from(column.thread.0.list.max_offset_for_scrollbar().y);
        assert_eq!(most(&column), 484.);
        // More come under it, and it is further off than the list measures.
        let mut more = column.list.borrow().clone();
        more.extend((12..28).map(|at| (format!("b{at}"), 100.)));
        column.set(more);
        frame(cx);
        assert_eq!(most(&column), 2084.);
        column.grow("b0", 100.);
        frame(cx);
        assert_eq!(most(&column), 2000.);
        assert_eq!(column.top("b27", cx), 700.);
    }

    /// The room over the thread scrolls away with its first block: a block between the view's top and where the thread
    /// began is in sight still, and is drawn until it is out of it.
    #[test]
    fn it_draws_a_block_in_the_room_over_the_thread_until_it_is_out_of_sight() {
        let mut app = app();
        let thread = Blocks::new();
        let blocks = (0..30).map(|at| Block {
            key: format!("b{at}").into(),
            ..Block::default()
        });
        thread.set(blocks.collect());
        let drawn = Rc::new(RefCell::new(Vec::<usize>::new()));
        let (told, held) = (drawn.clone(), thread.clone());
        let cx = open(&mut app, move |_, _| {
            let told = told.clone();
            let blocks = VirtualBlocks::new(&held, move |at, _, _| {
                told.borrow_mut().push(at);
                vec![Held::any(div().w_full().h(px(100.)))]
            })
            .top(30.);
            div()
                .w(px(600.))
                .h(px(800.))
                .child(blocks)
                .into_any_element()
        });
        // At its end, 3000 px of blocks and the room over them in an 800 px view: up 20 px, that much of the one above.
        assert_eq!(cx.update(|_, cx| thread.top_of("b22", cx)), Some(0.));
        thread.scroll_by(-20.);
        frame(cx);
        assert_eq!(cx.update(|_, cx| thread.top_of("b22", cx)), Some(20.));
        drawn.borrow_mut().clear();
        frame(cx);
        assert!(drawn.borrow().contains(&21), "{:?}", drawn.borrow());
        // At its start, the room is over the first block.
        cx.update(|_, cx| thread.bring("b0", 0., cx));
        frame(cx);
        assert_eq!(cx.update(|_, cx| thread.top_of("b0", cx)), Some(0.));
    }

    /// Brought in with room over it, what stands there is drawn at once, as where the person scrolls to it.
    #[test]
    fn it_draws_what_stands_over_a_block_brought_in_with_room_above() {
        let mut app = app();
        let column = Column::new(0, 300);
        let cx = column.show(&mut app);
        cx.update(|_, cx| column.thread.bring("b30", 150., cx));
        frame(cx);
        assert_eq!(column.top("b30", cx), 150.);
        // Each is 100 px: the one before it whole, and the lower half of the one before that.
        assert_eq!(column.top("b29", cx), 50.);
        assert_eq!(column.top("b28", cx), -50.);
    }

    /// A trackpad's scroll is a few px at a time: each stands, though the bottom is still near, and though the last
    /// block grows in the same frame.
    #[test]
    fn it_leaves_the_bottom_a_little_at_a_time_without_being_pulled_back() {
        let mut app = app();
        let column = Column::new(0, 300);
        let cx = column.show(&mut app);
        let was = column.top("b295", cx);
        for step in 1..=3 {
            column.thread.scroll_by(-3.);
            column.grow("b299", 100. + step as f32 * 20.);
            frame(cx);
            assert_eq!(column.top("b295", cx), was + step as f32 * 3.);
        }
        assert!(!column.thread.follows());
    }

    #[test]
    fn it_keeps_the_block_in_view_where_it_was_as_earlier_blocks_come_before_it() {
        let mut app = app();
        let column = Column::new(100, 400);
        let cx = column.show(&mut app);
        cx.update(|_, cx| column.thread.bring("b150", 40., cx));
        frame(cx);
        assert_eq!(column.top("b150", cx), 40.);
        let mut all: Vec<_> = (0..100).map(|at| (format!("b{at}"), 100.)).collect();
        all.extend(column.list.borrow().iter().cloned());
        column.set(all);
        frame(cx);
        assert_eq!(column.top("b150", cx), 40.);
    }

    /// At its very start, under what always opens it, the first message read stays where it was as earlier ones come in.
    #[test]
    fn it_keeps_its_first_message_where_it_was_as_earlier_ones_come_in_at_its_start() {
        let mut app = app();
        let column = Column::new(0, 0);
        let opening = |from: usize| {
            let mut all = vec![("opening".to_owned(), 60.)];
            all.extend((from..200).map(|at| (format!("b{at}"), 100.)));
            all
        };
        column.set(opening(100));
        let cx = column.show(&mut app);
        column.thread.scroll_by(-1_000_000.);
        frame(cx);
        assert_eq!(column.top("b100", cx), 60.);
        column.set(opening(50));
        frame(cx);
        assert_eq!(column.top("b100", cx), 60.);
    }

    /// One far off, never laid out, comes to the middle by its own height, which the blocks round it don't have.
    #[test]
    fn it_brings_a_block_to_the_middle_of_the_view() {
        let mut app = app();
        let column = Column::new(0, 300);
        column.grow("b40", 260.);
        let cx = column.show(&mut app);
        column.thread.bring_to_middle("b40");
        for _ in 0..3 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            frame(cx);
        }
        let middle = |cx: &mut gpui_kit::VisualTestContext| column.top("b40", cx) + 130.;
        assert!((middle(cx) - 400.).abs() < 0.5, "{}", middle(cx));
        assert!(!column.thread.follows());
        // The person's own scroll moves it from there, once and for all.
        column.thread.scroll_by(120.);
        frame(cx);
        assert!((middle(cx) - 280.).abs() < 0.5, "{}", middle(cx));
    }

    /// A name low in a block taller than the view comes to the middle itself, not the block's own middle.
    #[test]
    fn it_brings_a_name_in_a_tall_block_to_the_middle_of_the_view() {
        let mut app = app();
        let column = Column::new(0, 300);
        column.grow("b40", 4000.);
        let cx = column.show(&mut app);
        column.thread.bring_to_middle("b40");
        let settle = |cx: &mut gpui_kit::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, cx| window.simulate_next_frame(cx));
                frame(cx);
            }
        };
        settle(cx);
        // Where the name is as it is drawn, 3,900 px down the block.
        let at = NameAt::default();
        at.set(Some(Bounds {
            origin: point(px(0.), px(column.top("b40", cx) + 3900.)),
            size: size(px(40.), px(20.)),
        }));
        let block = (column.thread.0.list).bounds_for_item(40).expect("drawn");
        let down = f32::from(at.get().unwrap().center().y - block.top());
        column.thread.bring_name_to_middle("b40", at);
        column.thread.0.list.scroll_to(ListOffset {
            item_ix: 40,
            offset_in_item: px(0.) - (block.top() - column.thread.0.list.viewport_bounds().top()),
        });
        settle(cx);
        let list = &column.thread.0.list;
        let block = list.bounds_for_item(40).expect("drawn");
        let middle = list.viewport_bounds().center().y;
        assert!((f32::from(block.top() - middle) + down).abs() < 0.5);
    }

    /// A message far from the view, never laid out, is gone to as one near it is; those over the view are known to be.
    #[test]
    fn the_navigator_goes_to_a_message_however_far_and_knows_those_over_the_view() {
        let mut app = app();
        let (thread, _) = long_thread(400);
        let cx = show(&thread, &mut app);
        let stops = cx.update(|_, cx| thread.stops(cx));
        let (first, far) = (stops[0].key.clone(), stops[stops.len() / 2].key.clone());
        cx.update(|_, cx| thread.bring_message(&far, 30., cx));
        frame(cx);
        let top = |key: &str, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| thread.message_top(key, cx))
        };
        assert_eq!(top(&far, cx), Some(30.));
        assert_eq!(top(&first, cx), Some(f32::NEG_INFINITY));
        // Below the view, whether it was laid out before or not.
        assert!(top(&stops[stops.len() - 1].key, cx).is_none_or(|top| top > 600.));
    }

    #[test]
    fn it_keeps_the_block_in_view_where_it_was_as_a_block_above_it_grows() {
        let mut app = app();
        let column = Column::new(0, 300);
        let cx = column.show(&mut app);
        cx.update(|_, cx| column.thread.bring("b150", 0., cx));
        frame(cx);
        frame(cx);
        column.grow("b148", 400.);
        frame(cx);
        assert_eq!(column.top("b150", cx), 0.);
        frame(cx);
        assert_eq!(column.top("b150", cx), 0.);
    }

    /// How long a thread of two thousand blocks takes to lay out and to scroll (DEV-57), printed for whoever runs it:
    /// `cargo test --release -p althar-kit-thread two_thousand -- --nocapture`. It holds only to bounds no machine
    /// that runs the suite should miss; the figures are the test platform's, which lays out, prepaints and paints
    /// each frame's scene without a GPU behind it.
    #[test]
    fn a_thread_of_two_thousand_blocks_lays_out_and_scrolls() {
        let mut app = app();
        let (thread, _) = long_thread(2000);
        let began = Instant::now();
        let cx = show(&thread, &mut app);
        let opened = began.elapsed();
        // A second frame, with its styles kept from the first.
        let began = Instant::now();
        frame(cx);
        let again = began.elapsed();
        // A wheel's worth at a time, up through two hundred frames.
        let mut frames = Vec::new();
        for _ in 0..200 {
            let began = Instant::now();
            thread.scroll_by(-120.);
            frame(cx);
            frames.push(began.elapsed());
        }
        // A jump far off, to a block never drawn, as a search or the navigator makes.
        let began = Instant::now();
        cx.update(|_, cx| thread.bring("b100", 0., cx));
        frame(cx);
        let jumped = began.elapsed();
        frames.sort();
        let mean = frames.iter().sum::<Duration>() / frames.len() as u32;
        println!(
            "2,000 blocks: opened in {opened:?}, next frame {again:?}; scrolling 120 px a frame: mean {mean:?}, \
             median {:?}, p95 {:?}, worst {:?}; a jump to block 100 {jumped:?}",
            frames[frames.len() / 2],
            frames[frames.len() * 95 / 100],
            frames[frames.len() - 1],
        );
        assert!(opened < Duration::from_secs(5), "opening took {opened:?}");
        assert!(
            mean < Duration::from_millis(250),
            "a scrolled frame took {mean:?}"
        );
    }

    /// A reply streaming in at the end of a thread of two thousand blocks: its last turn grows a word a frame, and
    /// the thread keeps to its bottom as it does. Printed like the figures above.
    #[test]
    fn a_reply_streams_in_at_the_end_of_a_long_thread_which_follows_it() {
        use std::{cell::RefCell, rc::Rc};

        let mut app = app();
        let (thread, _) = long_thread(2000);
        let said: Rc<RefCell<String>> = Rc::default();
        let cx = {
            let (thread, said) = (thread.clone(), said.clone());
            open(&mut app, move |_, _| {
                let said = said.clone();
                div()
                    .w(px(900.))
                    .h(px(800.))
                    .child(
                        VirtualBlocks::new(&thread, move |at, window, cx| {
                            if at != 1999 {
                                return draw_block(at, window, cx);
                            }
                            vec![Held::part(
                                Turn::model(("turn", at), opus())
                                    .part(prose(false).text(said.borrow().clone())),
                                window,
                                cx,
                            )]
                        })
                        .ending(ending),
                    )
                    .into_any_element()
            })
        };
        let bottom = |cx: &mut gpui_kit::VisualTestContext| {
            nodes(cx)
                .into_iter()
                .filter(|node| node.node.role() == Role::Article)
                .map(|node| f32::from(node.bounds.bottom()))
                .fold(0., f32::max)
        };
        let mut frames = Vec::new();
        for word in 0..300 {
            said.borrow_mut()
                .push_str(["Refunds ", "share ", "the ", "partner ", "budget. "][word % 5]);
            let began = Instant::now();
            frame(cx);
            frames.push(began.elapsed());
        }
        // Thirty lines later, the reply's end is still at the view's bottom.
        let lowest = bottom(cx);
        assert!(thread.follows());
        assert!((lowest - 816.).abs() < 40., "the reply ends at {lowest}");
        frames.sort();
        let mean = frames.iter().sum::<Duration>() / frames.len() as u32;
        println!(
            "2,000 blocks, a reply streaming: a frame takes mean {mean:?}, p95 {:?}, worst {:?}",
            frames[frames.len() * 95 / 100],
            frames[frames.len() - 1],
        );
        assert!(
            mean < Duration::from_millis(250),
            "a streamed frame took {mean:?}"
        );
    }
}
