//! Lists that move as a whole (`lib/motion/ListMotion.tsx`, DESIGN.md "Motion"). Every item is keyed the same
//! wherever it shows: a task's id is its card's key in every lane of the board. Each time its lists change, it takes
//! where every item stood the frame before and, once they are laid out again:
//!
//! - an item still there, somewhere else, slides from where it stood, on the move spring ([`MOVE`]);
//! - an item drawn in another list (a card that changed lanes) travels there above the page, which no lane's edge cuts
//!   off, while its place waits empty;
//! - a new item comes in (rising, or growing, as [`Enter`] says), and a gone one fades where it stood, where the list
//!   it was in still shows.
//!
//! Only moves, scales and opacity change: a move already on its way to the same place carries on, one sent elsewhere
//! turns from where it is, and nothing is laid out again. Nothing moves when the lists are first drawn, where an item
//! changed width (the window or a lane did, not the order), or where much of it changed at once: more than six coming,
//! or going ([`FRESH`]), is a screen drawn afresh, not an arrival. With reduced motion nothing travels; what comes and
//! goes only fades. Where its room is the page's ([`Options::steady`]), an update in which the list itself moved or
//! changed size moves nothing, and stops what of ours was moving its items; while [`Options::still`] its items are a
//! drag's, and the update that ends the drag moves nothing either. When the lists go, or hide, what they set moving
//! goes with their state: nothing of one screen travels over the next.
//!
//! The web reads every item's place from the page before React changes it and after, by a `data-move` key; a GPUI
//! element knows where it is laid out as it prepaints, the same frame it is drawn. So natively the place that draws
//! the lists says what they hold, each frame, as their version ([`list_motion`]'s `lists`: their keys, list by list),
//! wraps them in [`Lists::root`] and each item in [`Lists::item`]: what came and went is read from the version, and
//! each item, as it prepaints, from where it stood the frame before. An update is a frame whose version changed, so
//! a frame that only lays out again (a window resized) moves nothing, as on the web.
//!
//! Where the web clones a gone item's DOM to fade it, a GPUI part has nothing left to draw once its place stops
//! drawing it, so an item that may fade is given its still copy ([`Item::copy`]), drawn above the page at the place
//! it stood, answering nothing. One that travels is drawn itself above the page (`defer_draw`, no lane's clip),
//! answering where it is drawn, rather than as a copy over its hidden self. A see-through item that passes others
//! is given what is behind it ([`Item::backdrop`]), where the web finds the first background behind it. Lists
//! within lists (the web's inner `ListMotion` handing its updates to the outer) are one [`list_motion`] here, its
//! version holding all of them: an item travels between lists of one `list_motion` only.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, DispatchPhase, Element, ElementId, Entity,
    GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, LoopMotion, LoopPose,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Notes, ParentElement, Pixels, Point,
    ScrollEvent, SharedString, Size, StandsIn, Styled, WeakEntity, Window, div, point, px,
};

use crate::{
    dom::Unsaid,
    foundations::{ByScene, MovedByScene},
    primitives::Provide,
};

use super::{
    ENTER, EXIT, FADE, MOVE, Moved, Timing, Transform, moved, reduced_motion, scale_pop,
    undisturbed,
};

/// More than this many items coming, or going, at once is a list drawn afresh: they show, or go, at once.
pub const FRESH: usize = 6;

/// How a new item comes in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Enter {
    /// Rises a little into its place, from `--scale-pop`: a card, a row.
    #[default]
    Rise,
    /// Grows there: a chip, a tab.
    Grow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub enter: Enter,
    /// Its items are a drag's to move, not ours: what moves them stops, and the update that ends it moves nothing.
    pub still: bool,
    /// Its room is the page's, not its items' (a board's lanes): an update in which the root moved or changed size
    /// moves nothing, its items having gone with it, and stops what of ours moved them.
    pub steady: bool,
    /// What else its items' places stand on, such as what makes one taller: another than the last frame's is an update,
    /// though the lists hold what they did. Not where a hand scrolled since the last frame, as what stands elsewhere then
    /// is moved by it; the web reads where each stands just before it changes the page, the scroll included.
    pub revision: u64,
    /// What else stands under its items, such as what comes after them in a thread: another than the last frame's is an
    /// update in which only what goes down slides. What goes up then goes with the view, as it goes on to the end after
    /// what came; what comes down is held there at once, as what stands under it grew less.
    pub under: u64,
    /// Drawn again where its room was not (a pane shown again): what it holds comes in as it is first drawn, where no more
    /// than [`FRESH`] of it is drawn, as the web's list around it has it.
    pub appear: bool,
}

/// Its lists' keys, list by list: what its items' places stand on.
pub type Version = Vec<(SharedString, Vec<SharedString>)>;

type Copy = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// How an item comes in, and since when.
type Coming = (Enter, Instant);

/// What the scene plays of an item's motion, drawn once where it goes, whole: nothing of the list is drawn again until it is
/// over, or it is pressed on its way ([`Window::paint_moving`]).
#[derive(Clone, Debug)]
struct Played {
    motion: LoopMotion,
    by: ByScene,
}

impl Played {
    /// Over `length` from `since`, `at` giving how it is drawn so long after.
    fn new(length: Duration, since: Instant, at: impl Fn(Duration) -> Transform + 'static) -> Self {
        let pose = move |share: f32| {
            let drawn = at(length.mul_f32(share));
            LoopPose {
                shift: point(drawn.dx, drawn.dy),
                scale: point(drawn.scale, drawn.scale),
                opacity: drawn.opacity.clamp(0., 1.),
                ..LoopPose::default()
            }
        };
        Played {
            motion: LoopMotion::once(length, since, pose),
            by: ByScene::once(),
        }
    }

    /// Whether the scene does play it: until it says it can't, or it is pressed.
    fn plays(&self) -> bool {
        #[cfg(test)]
        if tests::DRAWN_EACH.get() {
            return false;
        }
        self.by.moves() && !self.motion.is_settled()
    }

    /// How the window last showed it.
    fn shown(&self) -> Transform {
        let pose = self.motion.shown();
        Transform {
            dx: pose.shift.x,
            dy: pose.shift.y,
            scale: pose.scale.x,
            opacity: pose.opacity,
        }
    }
}

/// Where an item stood as it was last drawn: where it is laid out, and where it showed, a move of ours included. A box that
/// scrolls takes it on from there undrawn ([`Stood::now`]).
#[derive(Clone)]
struct Stood {
    laid: Bounds<Pixels>,
    shown: Bounds<Pixels>,
    /// How it was coming in there, where it hadn't yet come in whole, and since when.
    enter: Transform,
    coming: Option<Coming>,
    within: StandsIn,
    /// What the scene moved it from there by, and brought it in by.
    moved: Option<Played>,
    arrives: Option<Played>,
}

impl Stood {
    /// Where the last frame showed it.
    fn shown_now(&self) -> Bounds<Pixels> {
        let shown = match &self.moved {
            Some(moved) => {
                let by = moved.shown();
                self.laid + point(px(by.dx), px(by.dy))
            }
            None => self.shown,
        };
        shown + self.within.gone()
    }

    /// How it was coming in as the last frame showed it.
    fn enter_now(&self) -> Transform {
        (self.arrives.as_ref()).map_or(self.enter, Played::shown)
    }
}

#[derive(Clone, Debug)]
struct Journey {
    /// From where it stood to where it goes, at its start.
    by: Point<Pixels>,
    /// Where it is going.
    to: Bounds<Pixels>,
    since: Instant,
    /// Drawn above the page, between lists.
    travel: bool,
    /// How far it goes: the furthest of an update rides above the rest.
    far: f32,
    update: u64,
    played: Played,
    /// The same of what is painted under it between lists, which comes in as it goes.
    ground: Played,
}

/// How far from where it goes what set off `by` from there is, so long after.
fn left(by: Point<Pixels>, elapsed: Duration) -> Transform {
    let left = 1. - MOVE.progress(elapsed);
    Transform::by(f32::from(by.x) * left, f32::from(by.y) * left)
}

/// How much of what was behind an item is painted under it, so long after it set off for another list.
fn filled(elapsed: Duration) -> f32 {
    let filled = elapsed.as_secs_f32() / althar_tokens::FAST.as_secs_f32();
    althar_tokens::EASE.sample(filled.min(1.))
}

impl Journey {
    fn by_at(&self, now: Instant) -> Option<Point<Pixels>> {
        let elapsed = now.saturating_duration_since(self.since);
        (!MOVE.done(elapsed)).then(|| self.by * (1. - MOVE.progress(elapsed)))
    }
}

/// What goes: its copy, where it stood, how it went.
struct Gone {
    copy: Copy,
    at: Bounds<Pixels>,
    since: Instant,
    timing: Timing,
    from: Transform,
    /// How it was coming in, which goes on under its going as the web's animation of it does.
    coming: Option<Coming>,
    to: Transform,
    update: u64,
    played: Option<Played>,
}

impl Gone {
    /// One that stood at `stood`, from how it was drawn there: gone before it had come in whole, it is as small as it was.
    fn of(
        copy: Copy,
        stood: Stood,
        now: Instant,
        (reduced, pop): (bool, f32),
        update: u64,
    ) -> Gone {
        let enter = stood.enter_now();
        let from = Transform {
            opacity: 1.,
            ..enter
        };
        // Drawn smaller, the web lays it out at its size in whole px (`offsetWidth`), and as much smaller.
        let whole = stood.laid.size.map(|side| side.round());
        let (size, scale) = match from.scale < 0.98 && whole.width > px(0.) {
            true => {
                let scale = from.scale * (stood.laid.size.width / whole.width);
                let height = stood.laid.size.height * (from.scale / scale);
                (Size::new(whole.width, height), scale)
            }
            false => (stood.laid.size, from.scale),
        };
        let from = Transform { scale, ..from };
        let mut gone = Gone {
            copy,
            at: Bounds::new(stood.shown_now().origin, size),
            since: now,
            timing: if reduced { FADE } else { EXIT },
            from,
            coming: stood.coming.filter(|_| !enter.is_none()),
            to: Transform {
                opacity: 0.,
                scale: from.scale * if reduced { 1. } else { pop },
                ..from
            },
            update,
            played: None,
        };
        let drawn = gone.drawn(reduced, pop);
        gone.played = Some(Played::new(gone.timing.duration, now, drawn));
        gone
    }

    /// How it is drawn so long after it went.
    fn drawn(&self, reduced: bool, pop: f32) -> impl Fn(Duration) -> Transform + 'static {
        let (timing, from, to, since) = (self.timing, self.from, self.to, self.since);
        let coming = self.coming;
        move |elapsed| {
            let coming = coming.and_then(|(how, came)| {
                entering(
                    how,
                    reduced,
                    pop,
                    (since + elapsed).saturating_duration_since(came),
                )
            });
            let from = Transform {
                scale: coming.map_or(from.scale, |coming| coming.scale),
                ..from
            };
            from.mix(&to, timing.progress(elapsed))
        }
    }
}

/// What an update changed, read from its version, for its items to take as they prepaint.
#[derive(Default)]
struct Update {
    number: u64,
    /// Drawn in another list than before.
    travelled: HashSet<SharedString>,
    /// Drawn in the list they were in, after other items than before: they are to slide.
    pushed: HashSet<SharedString>,
    shifted: bool,
    /// Only what stands under them changed: what goes up stays with the view.
    down_only: bool,
}

#[derive(Default)]
struct State {
    version: Option<Version>,
    still: bool,
    steady: bool,
    reduced: bool,
    updates: u64,
    update: Option<Update>,
    room: Option<(Bounds<Pixels>, StandsIn)>,
    stood: HashMap<SharedString, Stood>,
    /// Where the item under a press now held stood as it went down, and what the press opens.
    pressed: Option<(Bounds<Pixels>, Opens)>,
    /// What hears it, as given to what the lists hold.
    held_press: Option<Rc<HeldPress>>,
    journeys: HashMap<SharedString, Journey>,
    furthest: Option<(SharedString, f32)>,
    entering: HashMap<SharedString, (Instant, u64)>,
    /// What the scene brings each of those in by.
    arrives: HashMap<SharedString, Played>,
    gone: Vec<Gone>,
    copies: HashMap<SharedString, Copy>,
    revision: u64,
    under: u64,
    /// How many frames the window had shown as a hand last turned the wheel, or moved while held.
    hand: Option<usize>,
    /// What it holds is coming in as it is first drawn, until it is counted.
    appearing: bool,
    lines: HashMap<SharedString, Line>,
    /// The items a line within holds still this frame.
    held: HashSet<SharedString>,
    /// The items drawn this frame: a list folded away holds what it did, and draws none of it.
    placed: HashSet<SharedString>,
    /// Emptied with `placed`, for the items of what is copied to be placed again.
    notes: Notes,
}

/// A line within, whose order is its own ([`Lists::line`]): as it last was, and whether a drag had it.
#[derive(Default)]
struct Line {
    order: Vec<SharedString>,
    still: bool,
}

fn moved_from(from: Bounds<Pixels>, to: Bounds<Pixels>) -> bool {
    (from.origin.x - to.origin.x).abs() >= px(0.5) || (from.origin.y - to.origin.y).abs() >= px(0.5)
}

fn resized(from: Bounds<Pixels>, to: Bounds<Pixels>) -> bool {
    (from.size.width - to.size.width).abs() >= px(1.)
}

fn changed(from: Bounds<Pixels>, to: Bounds<Pixels>) -> bool {
    moved_from(from, to) || resized(from, to) || (from.size.height - to.size.height).abs() >= px(1.)
}

fn offscreen(bounds: Bounds<Pixels>, viewport: Size<Pixels>) -> bool {
    bounds.bottom() < px(0.)
        || bounds.right() < px(0.)
        || bounds.top() > viewport.height
        || bounds.left() > viewport.width
}

/// How a new item shows `elapsed` after it came: risen 6px from `--scale-pop` or grown from 0.9, faded in on the enter
/// timing; with reduced motion, only faded in, on a straight line over `--exit`'s time.
pub fn entering(
    enter: Enter,
    reduced: bool,
    pop: f32,
    elapsed: std::time::Duration,
) -> Option<Transform> {
    let timing = if reduced { FADE } else { ENTER };
    if timing.done(elapsed) {
        return None;
    }
    let progress = timing.progress(elapsed);
    let from = match (reduced, enter) {
        (true, _) => Transform {
            opacity: 0.,
            ..Transform::NONE
        },
        (false, Enter::Rise) => Transform {
            dy: 6.,
            scale: pop,
            opacity: 0.,
            ..Transform::NONE
        },
        (false, Enter::Grow) => Transform {
            scale: 0.9,
            opacity: 0.,
            ..Transform::NONE
        },
    };
    Some(from.mix(&Transform::NONE, progress))
}

impl State {
    /// Takes this frame's version: what came, went and changed lists, where it is an update that may move.
    fn take(
        &mut self,
        lists: Version,
        options: Options,
        now: Instant,
        reduced: bool,
        frame: usize,
    ) {
        let still = self.still || options.still;
        if options.still && !self.still {
            // A drag took hold: what of ours moves its items stops where they are laid out.
            self.journeys.clear();
        }
        self.still = options.still;
        self.steady = options.steady;
        self.reduced = reduced;
        self.held.clear();
        self.placed.clear();
        self.notes.empty();
        let hand = self.hand.take() == Some(frame);
        let Some(was) = self.version.replace(lists) else {
            (self.revision, self.under) = (options.revision, options.under);
            if options.appear {
                self.appearing = true;
                let keys = self.version.iter().flatten().flat_map(|(_, keys)| keys);
                let number = self.updates;
                self.entering
                    .extend(keys.map(|key| (key.clone(), (now, number))));
            }
            return;
        };
        let revised = std::mem::replace(&mut self.revision, options.revision) != options.revision;
        let grown = std::mem::replace(&mut self.under, options.under) != options.under;
        let (revised, grown) = (revised && !hand, grown && !hand);
        let lists = self.version.as_ref().expect("just put");
        let down_only = *lists == was && !revised;
        if (down_only && !grown) || still {
            return;
        }
        let list_of = |version: &Version| -> HashMap<SharedString, SharedString> {
            let mut of = HashMap::new();
            for (list, keys) in version {
                for key in keys {
                    of.entry(key.clone()).or_insert_with(|| list.clone());
                }
            }
            of
        };
        let (before, after) = (list_of(&was), list_of(lists));
        let shown: HashSet<&SharedString> = lists.iter().map(|(list, _)| list).collect();
        self.updates += 1;
        let number = self.updates;
        let came: HashSet<SharedString> = after
            .keys()
            .filter(|key| !before.contains_key(*key))
            .cloned()
            .collect();
        let went: Vec<(&SharedString, &SharedString)> = before
            .iter()
            .filter(|(key, _)| !after.contains_key(*key))
            .collect();
        let travelled = after
            .iter()
            .filter(|(key, list)| before.get(*key).is_some_and(|was| was != *list))
            .map(|(key, _)| key.clone())
            .collect();
        let mut pushed = HashSet::new();
        for (list, keys) in lists {
            let Some((_, had)) = was.iter().find(|(was, _)| was == list) else {
                continue;
            };
            let same = keys.iter().zip(had).take_while(|(now, was)| now == was);
            let same = same.count();
            let after = keys.iter().skip(same).filter(|key| had.contains(key));
            pushed.extend(after.cloned());
        }
        if came.len() <= FRESH {
            for key in &came {
                self.entering.insert(key.clone(), (now, number));
            }
        }
        let pop = pop_of(self);
        for (key, _) in &went {
            self.journeys.remove(*key);
            self.entering.remove(*key);
        }
        if went.len() <= FRESH {
            for (key, list) in &went {
                let (Some(stood), Some(copy)) = (self.stood.get(*key), self.copies.get(*key))
                else {
                    continue;
                };
                if !shown.contains(list) {
                    continue;
                }
                let gone = Gone::of(copy.clone(), stood.clone(), now, (reduced, pop), number);
                self.gone.push(gone);
            }
        }
        for (key, _) in went {
            self.stood.remove(key);
            self.copies.remove(key);
        }
        self.furthest = None;
        self.update = Some(Update {
            number,
            travelled,
            pushed,
            shifted: false,
            down_only,
        });
    }

    /// A line within, in the order it draws now. See [`Lists::line`].
    fn line(&mut self, id: SharedString, order: &[SharedString], still: bool) {
        let first = !self.lines.contains_key(&id);
        let line = self.lines.entry(id).or_default();
        let was = std::mem::replace(&mut line.still, still);
        let held = still || was;
        let moved = line.order != order;
        if moved {
            line.order = order.to_vec();
        }
        if held {
            for key in order {
                self.journeys.remove(key);
                self.held.insert(key.clone());
            }
        } else if moved && !first && !self.still && self.update.is_none() {
            self.updates += 1;
            self.furthest = None;
            self.update = Some(Update {
                number: self.updates,
                ..Update::default()
            });
        }
    }

    /// The root as it prepaints: where its room is the page's and it moved or changed size in an update, its items went
    /// with it, and nothing of that update, nor what of ours moved them, moves.
    fn room(&mut self, bounds: Bounds<Pixels>, within: StandsIn) {
        let was = self.room.replace((bounds, within));
        let was = was.map(|(was, within)| was + within.gone());
        let Some(update) = self.update.as_mut() else {
            return;
        };
        if !self.steady || !was.is_some_and(|was| changed(was, bounds)) {
            return;
        }
        update.shifted = true;
        self.journeys.clear();
        let number = update.number;
        self.entering.retain(|_, (_, at)| *at != number);
        self.gone.retain(|gone| gone.update != number);
    }

    /// An item as it prepaints, laid out at `laid`: how far it is drawn from there, and whether it travels.
    fn place(
        &mut self,
        key: &SharedString,
        (laid, within): (Bounds<Pixels>, StandsIn),
        (enter, coming, arrives): (Transform, Option<Coming>, Option<Played>),
        seen: bool,
        copy: Option<Copy>,
        (viewport, now): (Size<Pixels>, Instant),
    ) -> Option<Journey> {
        if let Some(copy) = copy {
            self.copies.insert(key.clone(), copy);
        }
        self.placed.insert(key.clone());
        let mut journey = self.journeys.get(key).cloned();
        if let (Some(update), Some(was)) = (self.update.as_ref(), self.stood.get(key))
            && !update.shifted
            && !self.still
            && !self.held.contains(key)
        {
            // On its way to where it is laid out already: it carries on.
            let carries = (journey.as_ref()).is_some_and(|it| !moved_from(it.to, laid));
            if !carries {
                journey = None;
                let travel = update.travelled.contains(key);
                let from = was.shown_now();
                let goes = !(travel && seen)
                    && !self.reduced
                    && moved_from(from, laid)
                    && !(update.down_only && laid.origin.y < from.origin.y)
                    && !resized(from, laid)
                    && !(offscreen(from, viewport) && offscreen(laid, viewport));
                if goes {
                    // Against its size in whole px, as the web measures how large it is drawn (`offsetWidth`).
                    let whole = |by: Pixels, size: Pixels| match f32::from(size) {
                        size if size >= 1. => by * (size.round() / size),
                        _ => by,
                    };
                    let by = point(
                        whole(from.origin.x - laid.origin.x, laid.size.width),
                        whole(from.origin.y - laid.origin.y, laid.size.height),
                    );
                    let far = f32::from(by.x).hypot(f32::from(by.y));
                    if self
                        .furthest
                        .as_ref()
                        .is_none_or(|(_, furthest)| far > *furthest)
                    {
                        self.furthest = Some((key.clone(), far));
                    }
                    // A board's cards, which make way for it too.
                    if travel || self.steady {
                        undisturbed(now, MOVE.duration);
                    }
                    journey = Some(Journey {
                        by,
                        to: laid,
                        since: now,
                        travel,
                        far,
                        update: update.number,
                        played: Played::new(MOVE.duration, now, move |after| left(by, after)),
                        ground: Played::new(MOVE.duration, now, move |after| Transform {
                            opacity: filled(after),
                            ..left(by, after)
                        }),
                    });
                }
            }
        }
        let by = journey.as_ref().and_then(|it| it.by_at(now));
        match by {
            Some(_) => {
                self.journeys
                    .insert(key.clone(), journey.clone().expect("going"));
            }
            None => {
                self.journeys.remove(key);
                journey = None;
            }
        }
        let by = by.unwrap_or_default();
        self.stood.insert(
            key.clone(),
            Stood {
                laid,
                shown: Bounds::new(laid.origin + by, laid.size),
                enter,
                coming,
                within,
                moved: (journey.as_ref())
                    .map(|journey| journey.played.clone())
                    .filter(Played::plays),
                arrives,
            },
        );
        journey
    }

    /// Everything drawn: what the lists hold and no longer draw (its lane folded away, or nothing of it shown yet) is gone
    /// from where it stood, and fades there, as what they no longer hold does.
    fn drawn(&mut self, now: Instant) -> bool {
        // Much of it at once is a list drawn afresh: what was coming in is there.
        let afresh = std::mem::take(&mut self.appearing) && self.placed.len() > FRESH;
        if afresh {
            self.entering.clear();
        }
        let undrawn: Vec<SharedString> = (self.stood.keys())
            .filter(|key| !self.placed.contains(*key))
            .cloned()
            .collect();
        let fades = undrawn.len() <= FRESH
            && !self.still
            && self.update.as_ref().is_some_and(|update| !update.shifted);
        for key in undrawn {
            let (stood, copy) = (self.stood.remove(&key), self.copies.remove(&key));
            self.journeys.remove(&key);
            if let (true, Some(stood), Some(copy)) = (fades, stood, copy) {
                self.fade(copy, stood, now, self.updates);
            }
        }
        afresh
    }

    /// What goes fades where it stood.
    fn fade(&mut self, copy: Copy, stood: Stood, now: Instant, update: u64) {
        let gone = Gone::of(copy, stood, now, (self.reduced, pop_of(self)), update);
        self.gone.push(gone);
    }

    /// Whether `key` rides above the rest: the furthest going of the update under way.
    fn above(&self, key: &SharedString) -> bool {
        match (self.journeys.get(key), self.furthest.as_ref()) {
            (Some(journey), Some((furthest, far))) => {
                furthest == key && journey.far == *far && journey.update == self.updates
            }
            _ => false,
        }
    }
}

fn pop_of(state: &State) -> f32 {
    match state.reduced {
        true => 1.,
        false => althar_tokens::SCALE_POP,
    }
}

/// The lists, as a place draws them this frame: their root and their items. See the module.
#[derive(Clone)]
pub struct Lists {
    state: Entity<State>,
    enter: Enter,
    reduced: bool,
    pop: f32,
    now: Instant,
    entering: Rc<HashMap<SharedString, (Instant, Played)>>,
    held: Rc<HeldPress>,
}

/// Lists that move as a whole, keyed by `id` in the place that draws them, holding `lists` this frame.
pub fn list_motion(
    id: impl Into<ElementId>,
    lists: Version,
    options: Options,
    window: &mut Window,
    cx: &mut App,
) -> Lists {
    let now = cx.background_executor().now();
    let reduced = reduced_motion(cx);
    let pop = scale_pop(cx);
    let state = window.use_keyed_state(id.into(), cx, |_, _| State::default());
    let (itself, frame) = (state.downgrade(), window.frames_presented());
    let (entering, held) = state.update(cx, |state, _| {
        state.take(lists, options, now, reduced, frame);
        state
            .entering
            .retain(|_, (since, _)| entering(options.enter, reduced, pop, now - *since).is_some());
        let coming = &state.entering;
        (state.arrives).retain(|key, _| coming.contains_key(key));
        for (key, (since, _)) in coming {
            let how = options.enter;
            let length = if reduced { FADE } else { ENTER }.duration;
            (state.arrives.entry(key.clone())).or_insert_with(|| {
                Played::new(length, *since, move |after| {
                    entering(how, reduced, pop, after).unwrap_or(Transform::NONE)
                })
            });
        }
        let entering = (state.entering.iter())
            .map(|(key, (since, _))| (key.clone(), (*since, state.arrives[key].clone())))
            .collect::<HashMap<_, _>>();
        let held = (state.held_press).get_or_insert_with(|| Rc::new(HeldPress { state: itself }));
        (entering, held.clone())
    });
    if entering.values().any(|(_, played)| !played.plays()) {
        window.request_animation_frame();
    }
    Lists {
        state,
        enter: options.enter,
        reduced,
        pop,
        now,
        entering: Rc::new(entering),
        held,
    }
}

fn area(bounds: Bounds<Pixels>) -> f32 {
    f32::from(bounds.size.width) * f32::from(bounds.size.height)
}

/// The lists a part is drawn in, for a press on it that outlasts its place ([`HeldPress::press`]): what [`Lists::root`]
/// provides to all it holds, whoever keyed it. The same one for as long as the lists are: what a kept part is given is
/// part of what it is drawn from, and a new one at each draw would draw every card again.
pub struct HeldPress {
    state: WeakEntity<State>,
}

/// What a press opens.
type Opens = Rc<dyn Fn(&mut Window, &mut App)>;

impl HeldPress {
    /// The pointer went down at `at`, on an item that `opens`: where it stands is where the button may come up, though by then the
    /// item has gone to another list and is drawn there by another part, or slid from under it. Without it a card that set
    /// off between the two answered nothing.
    pub fn press(&self, at: Point<Pixels>, opens: Opens, cx: &mut App) {
        let _ = self.state.update(cx, |state, _| {
            let under = state.stood.values().map(Stood::shown_now);
            // The smallest, where one passes over another or holds it.
            let under = (under.filter(|shown| shown.contains(&at)))
                .min_by(|one, two| area(*one).total_cmp(&area(*two)));
            state.pressed = under.map(|stood| (stood, opens));
        });
    }

    /// The item heard its own press, or a control of its own did.
    pub fn heard(&self, cx: &mut App) {
        let _ = self.state.update(cx, |state, _| state.pressed = None);
    }
}

impl Lists {
    /// Whether these say of every item what `other` did, neither with anything on its way, coming or just told otherwise: an
    /// item drawn by either is then the same.
    pub(super) fn rest_as(&self, other: &Lists, cx: &App) -> bool {
        let state = self.state.read(cx);
        self.state == other.state
            && self.enter == other.enter
            && (self.reduced, self.pop) == (other.reduced, other.pop)
            && self.entering.is_empty()
            && other.entering.is_empty()
            && state.update.is_none()
            && state.journeys.is_empty()
    }

    /// Whether an item is on its way to its place in its list, or is to set off in this frame, as its lists were just
    /// told: what its CSS says of it as it slides.
    pub fn slides(&self, key: &SharedString, cx: &App) -> bool {
        let state = self.state.read(cx);
        let going = state.journeys.get(key).is_some_and(|it| {
            let by = it.by_at(super::now(cx));
            !it.travel && by.is_some()
        });
        going
            || !state.still
                && !state.reduced
                && (state.update.as_ref()).is_some_and(|update| update.pushed.contains(key))
    }

    /// A line within that keeps an order of its own (a row moved by a key, or dragged), said as it is drawn: its items slide
    /// as that changes, though these lists were told nothing, and are a drag's while `still`, as is the update that ends it.
    pub fn line(
        &self,
        id: impl Into<SharedString>,
        order: &[SharedString],
        still: bool,
        cx: &mut App,
    ) {
        (self.state).update(cx, |state, _| state.line(id.into(), order, still));
    }

    /// What holds every item of the lists: the room they move in, and where what goes is drawn from.
    pub fn root(&self, child: impl IntoElement) -> Root {
        Root {
            state: self.state.clone(),
            child: Provide::new(self.held.clone(), child).into_any_element(),
        }
    }

    /// An item, by its key, the same in whichever list it shows.
    pub fn item<E: IntoElement + Styled>(&self, key: impl Into<SharedString>, child: E) -> Item<E> {
        Item {
            lists: self.clone(),
            key: key.into(),
            child,
            seen: false,
            held: false,
            copy: None,
            backdrop: None,
        }
    }
}

/// An item of the lists. See [`Lists::item`].
pub struct Item<E> {
    lists: Lists,
    key: SharedString,
    child: E,
    seen: bool,
    held: bool,
    copy: Option<Copy>,
    backdrop: Option<Hsla>,
}

impl<E: IntoElement + Styled> Item<E> {
    /// It is someone else's to move just now (the web's inner `ListMotion` while `still`, a line's drag): an update
    /// leaves it where it is laid out, and stops what of ours was moving it.
    pub fn held(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    /// It has come to where it is drawn before (the web's `data-move-seen`): nothing travels it there or brings it in
    /// again.
    pub fn seen(mut self, seen: bool) -> Self {
        self.seen = seen;
        self
    }

    /// What is behind it, painted under it as it slides past the others: for an item with no background of its own.
    pub fn backdrop(mut self, backdrop: Hsla) -> Self {
        self.backdrop = Some(backdrop);
        self
    }

    /// Its still copy, drawn where it stood as it fades once it's gone: drawn with no handlers and nothing focusable,
    /// as the web's inert copy is.
    pub fn copy(mut self, copy: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.copy = Some(Rc::new(copy));
        self
    }
}

impl<E: IntoElement + Styled> IntoElement for Item<E> {
    type Element = ItemElement;

    fn into_element(self) -> ItemElement {
        let lists = self.lists;
        let coming =
            (lists.entering.get(&self.key)).filter(|(since, _)| !self.seen || *since != lists.now);
        let arrives = coming.map(|(_, played)| played.clone());
        let arrives = arrives.filter(Played::plays);
        let coming = coming.map(|(since, _)| (lists.enter, *since));
        let enter = (coming.filter(|_| arrives.is_none()))
            .and_then(|(how, since)| entering(how, lists.reduced, lists.pop, lists.now - since));
        let enter = enter.unwrap_or(Transform::NONE);
        let child = match enter.opacity {
            opacity if opacity < 1. => self.child.opacity(opacity.max(0.)).into_any_element(),
            _ => self.child.into_any_element(),
        };
        let standing = crate::observe::Standing::default();
        let rides = Rides::default();
        let child = Ridden {
            child: standing.of(child),
            rides: rides.clone(),
        };
        ItemElement {
            state: lists.state,
            key: self.key,
            child: Some(child.into_any_element()),
            rides,
            arrives,
            standing,
            enter,
            coming,
            seen: self.seen,
            held: self.held,
            copy: self.copy,
            backdrop: self.backdrop,
        }
    }
}

type Rides = Rc<std::cell::RefCell<Option<(Played, Option<Hsla>)>>>;

/// An item as it is drawn, and as the scene moves it with what is painted under it, wherever that is put.
struct Ridden {
    child: AnyElement,
    rides: Rides,
}

impl Element for Ridden {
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
        (self.child.request_layout(window, cx), ())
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
    ) {
        let child = &mut self.child;
        match &*self.rides.borrow() {
            Some((played, _)) => {
                window.prepaint_moving(&played.motion, bounds, bounds.center(), |window| {
                    child.prepaint(window, cx);
                });
            }
            None => _ = child.prepaint(window, cx),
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
        let child = &mut self.child;
        let Some((played, behind)) = &*self.rides.borrow() else {
            return child.paint(window, cx);
        };
        let moves = window.paint_moving(&played.motion, bounds, bounds.center(), |window| {
            if let Some(behind) = behind {
                window.paint_quad(gpui_kit::fill(bounds, *behind));
            }
            child.paint(window, cx)
        });
        if !moves {
            played.by.cant(window);
        }
    }
}

pub struct ItemElement {
    state: Entity<State>,
    key: SharedString,
    child: Option<AnyElement>,
    /// What the scene is to move it by, said once it is known where it goes.
    rides: Rides,
    arrives: Option<Played>,
    /// Where it stands, for when it is drawn above the page.
    standing: crate::observe::Standing,
    enter: Transform,
    coming: Option<Coming>,
    seen: bool,
    held: bool,
    copy: Option<Copy>,
    backdrop: Option<Hsla>,
}

pub struct Drawn {
    scale: f32,
    /// What of its move is less than a pixel, painted.
    rest: Point<Pixels>,
    origin: Point<Pixels>,
    above: bool,
    /// What is painted under it, and where, as it slides.
    behind: Option<(Bounds<Pixels>, Hsla)>,
}

impl Element for ItemElement {
    type RequestLayoutState = ();
    type PrepaintState = Drawn;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // Seen before as it came, it is simply there; one on its way in as it comes to be seen finishes.
        if self.seen {
            let now = cx.background_executor().now();
            self.state.update(cx, |state, _| {
                if (state.entering.get(&self.key)).is_some_and(|(since, _)| *since == now) {
                    state.entering.remove(&self.key);
                }
            });
        }
        let child = self.child.as_mut().expect("drawn once");
        (child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        // At rest: what comes in or is on its way is drawn as it is then.
        let rests = self.enter.is_none() && self.arrives.is_none() && self.rides.take().is_none();
        rests && self.child.as_mut().is_some_and(AnyElement::again)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Drawn {
        let now = cx.background_executor().now();
        // For a move made now, and nothing it draws goes by it later.
        let viewport = window.viewport_size_unasked();
        let (key, seen, held, copy) = (self.key.clone(), self.seen, self.held, self.copy.clone());
        let within = window.stands_in();
        let journey = self.state.update(cx, |state, _| {
            if held {
                // Forgotten where it stood: nothing moves it from there.
                state.stood.remove(&key);
                state.journeys.remove(&key);
            }
            state.place(
                &key,
                (bounds, within),
                (self.enter, self.coming, self.arrives.clone()),
                seen,
                copy,
                (viewport, now),
            )
        });
        // Where it stands is where it sets off from.
        window.stands_here();
        let notes = self.state.read(cx).notes.clone();
        window.note(&notes, {
            // Copied, it stands where it stood.
            let state = self.state.clone();
            move |cx| {
                state.update(cx, |state, _| {
                    state.placed.insert(key.clone());
                })
            }
        });
        // What comes in as it goes somewhere is drawn a frame at a time.
        let rides = match (&journey, &self.arrives) {
            (Some(journey), None) if self.enter.is_none() => Some(journey.played.clone()),
            (None, Some(arrives)) => Some(arrives.clone()),
            _ => None,
        };
        let rides = rides.filter(Played::plays);
        let by = (journey.as_ref()).and_then(|it| it.by_at(now));
        let by = by.filter(|_| rides.is_none()).unwrap_or_default();
        if (journey.is_some() || self.arrives.is_some()) && rides.is_none() || !self.enter.is_none()
        {
            window.request_animation_frame();
        }
        let offset = point(px(self.enter.dx), px(self.enter.dy)) + by;
        let (whole, rest) = Moved::whole(offset, window.scale_factor());
        let origin = bounds.center() + whole;
        let scale = self.enter.scale;
        let mut child = self.child.take().expect("drawn once");
        if let Some(journey) = journey.as_ref().filter(|it| it.travel) {
            // Above the page, which no list's edge cuts off; its place waits empty.
            // See-through, it is filled with what was behind it, as its own transition brings that in.
            let filled = match rides {
                Some(_) => 1.,
                None => filled(now.saturating_duration_since(journey.since)),
            };
            let behind = (self.backdrop).map(|behind| behind.opacity(filled));
            if let Some(behind) = behind {
                let ground = gpui_kit::div().size_full().bg(behind);
                let Played { motion, by } = journey.ground.clone();
                let mut ground = match rides {
                    Some(_) => MovedByScene::new(ground, motion, by).into_any_element(),
                    None => ground.into_any_element(),
                };
                ground.layout_as_root(bounds.size.map(AvailableSpace::Definite), window, cx);
                window.defer_draw(ground, bounds.origin + offset, 0, None);
            }
            self.standing.here(offset, behind);
            *self.rides.borrow_mut() = rides.map(|played| (played, None));
            window.defer_draw(child, window.element_offset() + offset, 0, None);
            return Drawn {
                scale,
                rest,
                origin,
                above: false,
                behind: None,
            };
        }
        let behind = (self.backdrop)
            .filter(|_| (journey.as_ref()).is_some_and(|it| it.by_at(now).is_some()));
        if let Some(played) = rides {
            *self.rides.borrow_mut() = Some((played, behind));
            child.prepaint(window, cx);
            self.child = Some(child);
            return Drawn {
                scale,
                rest,
                origin,
                above: false,
                behind: None,
            };
        }
        window.with_element_offset(whole, |window| {
            Moved::painted(scale, rest, origin, window, |window| {
                crate::observe::sliding(offset, scale, behind, || child.prepaint(window, cx))
            })
        });
        self.child = Some(child);
        Drawn {
            scale,
            rest,
            origin,
            above: false,
            behind: behind.map(|behind| (Bounds::new(bounds.origin + whole, bounds.size), behind)),
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        drawn: &mut Drawn,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(child) = self.child.as_mut() else {
            return;
        };
        // Read as it paints, once every item of the update has said how far it goes.
        drawn.above = self.state.read(cx).above(&self.key);
        let mut paint = |window: &mut Window, cx: &mut App| {
            Moved::painted(drawn.scale, drawn.rest, drawn.origin, window, |window| {
                if let Some((bounds, behind)) = drawn.behind {
                    window.paint_quad(gpui_kit::fill(bounds, behind));
                }
                child.paint(window, cx)
            })
        };
        // The one going furthest rides above the rest.
        match drawn.above {
            true => window.paint_layer(|window| paint(window, cx)),
            false => paint(window, cx),
        }
    }
}

/// What holds the lists. See [`Lists::root`].
pub struct Root {
    state: Entity<State>,
    child: AnyElement,
}

impl Element for Root {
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
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.state
            .update(cx, |state, _| state.room(bounds, window.stands_in()));
        self.child.prepaint(window, cx);
        let now = cx.background_executor().now();
        // What goes, as its own copy where it stood, above the page.
        type Going = (Copy, Bounds<Pixels>, Result<Played, Transform>);
        let going: Vec<Going> = self.state.update(cx, |state, _| {
            if state.drawn(now) {
                window.request_animation_frame();
            }
            state.update = None;
            let (reduced, pop) = (state.reduced, pop_of(state));
            state
                .gone
                .retain(|gone| !gone.timing.done(now.saturating_duration_since(gone.since)));
            let drawn = |gone: &Gone| match gone.played.clone().filter(Played::plays) {
                Some(played) => Ok(played),
                None => Err(gone.drawn(reduced, pop)(
                    now.saturating_duration_since(gone.since),
                )),
            };
            (state.gone.iter())
                .map(|gone| (gone.copy.clone(), gone.at, drawn(gone)))
                .collect()
        });
        if going.iter().any(|(.., drawn)| drawn.is_err()) {
            window.request_animation_frame();
        }
        for (copy, at, drawn) in going {
            let still = div()
                .w(at.size.width)
                .h(at.size.height)
                // Gone, it is read by nothing: an item put back while its copy fades would be there twice.
                .child(Unsaid::new(crate::observe::leaving_item(copy(window, cx))));
            let mut copy = match drawn {
                Ok(Played { motion, by }) => {
                    MovedByScene::new(still, motion, by).into_any_element()
                }
                Err(transform) => moved(still, transform).into_any_element(),
            };
            copy.layout_as_root(at.size.map(AvailableSpace::Definite), window, cx);
            // Where it stood, in the window's px, as items are told where they are laid out.
            window.defer_draw(copy, at.origin, 0, None);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // A hand that scrolls, by the wheel or a bar it drags.
        let state = self.state.clone();
        window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                let frame = window.frames_presented();
                state.update(cx, |state, _| state.hand = Some(frame));
            }
        });
        let state = self.state.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && event.pressed_button.is_some() {
                let frame = window.frames_presented();
                state.update(cx, |state, _| state.hand = Some(frame));
            }
        });
        // Before what the items hear, so that they hear a press going up first.
        let state = self.state.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            let pressed = state.update(cx, |state, _| state.pressed.take());
            if let Some((at, opens)) = pressed
                && at.contains(&event.position)
                && !cx.has_active_drag()
            {
                opens(window, cx);
            }
        });
        // A press that begins anywhere is not the last one's, wherever that ended.
        let state = self.state.clone();
        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                state.update(cx, |state, _| state.pressed = None);
            }
        });
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, time::Duration};

    use gpui_kit::{
        Context, InteractiveElement as _, Render, Role, StatefulInteractiveElement as _,
        TestAppContext, TestDispatcher, VisualTestContext, canvas, size,
    };

    use super::*;

    thread_local! {
        /// Whether each frame of a motion is drawn, as where the scene can't play it.
        pub(super) static DRAWN_EACH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    fn near(is: (f32, f32), at: (f32, f32)) {
        let same = (is.0 - at.0).abs() < 0.01 && (is.1 - at.1).abs() < 0.01;
        assert!(same, "{is:?}, not {at:?}");
    }

    /// Where each was drawn, and what the scene moves it with from there.
    type Seen = Rc<RefCell<HashMap<SharedString, (Bounds<Pixels>, Option<gpui_kit::Carrying>)>>>;

    /// Where the window shows it now.
    fn shown_of(seen: &Seen, key: &str) -> Option<Bounds<Pixels>> {
        let seen = seen.borrow();
        let (at, carried) = seen.get(&SharedString::from(key.to_string()))?;
        Some((carried.as_ref()).map_or(*at, |carried| carried.shows(*at)))
    }

    /// Lanes 100 wide side by side, each a column of rows 20 high, below `top` px.
    struct Board {
        lanes: Version,
        options: Options,
        top: f32,
        lane_width: f32,
        /// How tall `a` is drawn, where it isn't a row's 20.
        tall: f32,
        /// The items there already as they come (`Item::seen`).
        there: Vec<&'static str>,
        /// The items their list holds and doesn't draw.
        undrawn: Vec<&'static str>,
        /// The order a line within draws the first lane in, and whether it is a drag's.
        line: Option<(Vec<&'static str>, bool)>,
        seen: Seen,
        copies: Seen,
        renders: Option<Rc<std::cell::Cell<usize>>>,
    }

    impl Render for Board {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            if let Some(renders) = &self.renders {
                renders.set(renders.get() + 1);
            }
            let lists = list_motion("board", self.lanes.clone(), self.options, window, cx);
            self.seen.borrow_mut().clear();
            self.copies.borrow_mut().clear();
            let mut drawn = self.lanes.clone();
            if let Some((order, still)) = &self.line {
                let order: Vec<SharedString> = order.iter().map(|key| (*key).into()).collect();
                lists.line("line", &order, *still, cx);
                drawn[0].1 = order;
            }
            for (_, keys) in &mut drawn {
                keys.retain(|key| !self.undrawn.iter().any(|one| *one == key.as_ref()));
            }
            let lanes = drawn.iter().map(|(_, keys)| {
                div()
                    .w(px(self.lane_width))
                    .flex()
                    .flex_col()
                    .children(keys.iter().map(|key| {
                        let (seen, copies, key) =
                            (self.seen.clone(), self.copies.clone(), key.clone());
                        let (mine, copied) = (key.clone(), key.clone());
                        let there = self.there.iter().any(|one| *one == key.as_ref());
                        let tall = if key.as_ref() == "a" { self.tall } else { 20. };
                        let held = key.starts_with("held");
                        lists
                            .item(
                                key,
                                div().h(px(tall)).child(
                                    canvas(
                                        move |bounds, window, _| {
                                            seen.borrow_mut().insert(
                                                mine.clone(),
                                                (
                                                    window.paint_scale().map_bounds(bounds),
                                                    window.carrying(),
                                                ),
                                            )
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .size_full(),
                                ),
                            )
                            .seen(there)
                            .held(held)
                            .copy(move |_, _| {
                                let (copies, key) = (copies.clone(), copied.clone());
                                let named = format!("{key}, gone");
                                div()
                                    .id("copy")
                                    .role(Role::Image)
                                    .aria_label(named)
                                    .size_full()
                                    .child(
                                        canvas(
                                            move |bounds, window, _| {
                                                copies.borrow_mut().insert(
                                                    key.clone(),
                                                    (
                                                        window.paint_scale().map_bounds(bounds),
                                                        window.carrying(),
                                                    ),
                                                )
                                            },
                                            |_, _, _, _| {},
                                        )
                                        .size_full(),
                                    )
                                    .into_any_element()
                            })
                    }))
            });
            div()
                .pt(px(self.top))
                .child(lists.root(div().flex().flex_row().children(lanes)))
        }
    }

    fn lanes(lanes: &[&[&'static str]]) -> Version {
        lanes
            .iter()
            .enumerate()
            .map(|(at, keys)| {
                (
                    SharedString::from(format!("lane-{at}")),
                    keys.iter().map(|key| SharedString::from(*key)).collect(),
                )
            })
            .collect()
    }

    struct Drawn {
        view: Entity<Board>,
        cx: &'static mut VisualTestContext,
        seen: Seen,
        copies: Seen,
    }

    fn board(lanes: Version, reduced: bool) -> Drawn {
        board_with(lanes, reduced, Options::default())
    }

    fn board_with(lanes: Version, reduced: bool, options: Options) -> Drawn {
        let app = Box::leak(Box::new(TestAppContext::build(
            TestDispatcher::new(0),
            None,
        )));
        app.update(|cx| cx.set_reduce_motion(reduced));
        let (seen, copies): (Seen, Seen) = (Rc::default(), Rc::default());
        let (view, cx) = app.add_window_view(|_, _| Board {
            lanes,
            options,
            top: 0.,
            lane_width: 100.,
            tall: 20.,
            there: Vec::new(),
            undrawn: Vec::new(),
            line: None,
            seen: seen.clone(),
            copies: copies.clone(),
            renders: None,
        });
        cx.simulate_resize(size(px(800.), px(600.)));
        frame(cx);
        Drawn {
            view,
            cx,
            seen,
            copies,
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.advance_scene(cx);
        });
    }

    impl Drawn {
        fn set(&mut self, change: impl FnOnce(&mut Board)) {
            self.cx
                .update(|_, cx| self.view.update(cx, |it, _| change(it)));
            frame(self.cx);
        }

        fn after(&mut self, ms: u64) {
            self.cx.executor().advance_clock(Duration::from_millis(ms));
            frame(self.cx);
        }

        /// Where `key` is drawn: its left and top.
        fn at(&self, key: &str) -> (f32, f32) {
            let bounds = shown_of(&self.seen, key).expect("an item drawn");
            (bounds.origin.x.into(), bounds.origin.y.into())
        }

        fn copy(&self, key: &str) -> Option<(f32, f32)> {
            shown_of(&self.copies, key)
                .map(|bounds| (bounds.origin.x.into(), bounds.origin.y.into()))
        }
    }

    fn moved_by(ms: u64) -> f32 {
        1. - MOVE.progress(Duration::from_millis(ms))
    }

    /// Within what GPUI's snapping to device pixels moves a part drawn between them.
    const SNAP: f32 = 0.5;

    #[test]
    fn moves_nothing_the_first_time_a_list_is_drawn() {
        let drawn = board(lanes(&[&["a", "b"]]), false);
        assert_eq!((drawn.at("a"), drawn.at("b")), ((0., 0.), (0., 20.)));
    }

    #[test]
    fn slides_an_item_that_changed_places_from_where_it_stood_on_the_move_spring() {
        let mut drawn = board(lanes(&[&["a", "b"]]), false);
        drawn.set(|it| it.lanes = lanes(&[&["b", "a"]]));
        // Drawn where they stood the frame they change.
        assert_eq!((drawn.at("a"), drawn.at("b")), ((0., 0.), (0., 20.)));
        drawn.after(100);
        let (_, a) = drawn.at("a");
        assert!((a - (20. - 20. * moved_by(100))).abs() <= SNAP, "{a}");
        drawn.after(400);
        assert_eq!((drawn.at("a"), drawn.at("b")), ((0., 20.), (0., 0.)));
    }

    /// What stands above them grows, and the lists hold what they did: they slide, unless a hand scrolled meanwhile.
    #[test]
    fn slides_what_another_revision_moves_but_not_what_a_hand_scrolled() {
        let revised = Options {
            revision: 1,
            ..Options::default()
        };
        let mut drawn = board_with(lanes(&[&["a"]]), false, revised);
        drawn.set(|it| (it.top, it.options.revision) = (40., 2));
        assert_eq!(drawn.at("a"), (0., 0.), "from where it stood");
        drawn.after(500);
        assert_eq!(drawn.at("a"), (0., 40.));
        drawn.cx.simulate_event(ScrollEvent::default());
        drawn.set(|it| (it.top, it.options.revision) = (0., 3));
        assert_eq!(drawn.at("a"), (0., 0.), "there at once");
    }

    /// What comes under them in a thread has the view go on after it, which moves them up and is no move of theirs; what
    /// shrinks under them brings them down, and they slide.
    #[test]
    fn slides_only_what_goes_down_as_what_is_under_it_changes() {
        let under = Options {
            under: 1,
            ..Options::default()
        };
        let mut drawn = board_with(lanes(&[&["a"]]), false, under);
        drawn.set(|it| (it.top, it.options.under) = (40., 2));
        assert_eq!(drawn.at("a"), (0., 0.), "from where it stood, going down");
        drawn.after(500);
        drawn.set(|it| (it.top, it.options.under) = (0., 3));
        assert_eq!(drawn.at("a"), (0., 0.), "there at once, going up");
    }

    /// A pane shown again brings in what it holds, but not more than [`FRESH`] of it.
    #[test]
    fn brings_in_what_it_is_drawn_again_with_where_told_to() {
        let appear = Options {
            appear: true,
            ..Options::default()
        };
        let drawn = board_with(lanes(&[&["a", "b"]]), false, appear);
        assert!(drawn.at("b").1 > 21., "rising: {:?}", drawn.at("b"));
        let mut drawn = drawn;
        drawn.after(300);
        assert_eq!(drawn.at("b"), (0., 20.));
        let many = lanes(&[&["a", "b", "c", "d", "e", "f", "g"]]);
        let mut drawn = board_with(many, false, appear);
        drawn.after(0);
        assert_eq!(drawn.at("b"), (0., 20.), "drawn afresh");
    }

    #[test]
    fn leaves_an_item_held_by_another_where_it_is_laid_out() {
        let mut drawn = board(lanes(&[&["a", "held"]]), false);
        drawn.set(|it| it.lanes = lanes(&[&["held", "a"]]));
        assert_eq!((drawn.at("held"), drawn.at("a")), ((0., 0.), (0., 0.)));
        drawn.after(500);
        assert_eq!(drawn.at("a"), (0., 20.));
    }

    #[test]
    fn turns_a_move_sent_elsewhere_from_where_it_is() {
        let mut drawn = board(lanes(&[&["a", "b", "c"]]), false);
        drawn.set(|it| it.lanes = lanes(&[&["b", "c", "a"]]));
        drawn.after(100);
        let (_, was) = drawn.at("a");
        drawn.set(|it| it.lanes = lanes(&[&["a", "b", "c"]]));
        assert!((drawn.at("a").1 - was).abs() <= SNAP);
        drawn.after(500);
        assert_eq!(drawn.at("a"), (0., 0.));
    }

    #[test]
    fn carries_an_item_that_changed_lists_above_the_page() {
        let mut drawn = board(lanes(&[&["a", "b"], &["c"]]), false);
        drawn.set(|it| it.lanes = lanes(&[&["b"], &["c", "a"]]));
        // From where it stood in the first lane, to its place under c in the second.
        assert_eq!(drawn.at("a"), (0., 0.));
        drawn.after(100);
        let (x, y) = drawn.at("a");
        assert!((x - (100. - 100. * moved_by(100))).abs() <= SNAP, "{x}");
        assert!((y - (20. - 20. * moved_by(100))).abs() <= SNAP, "{y}");
        drawn.after(400);
        assert_eq!(drawn.at("a"), (100., 20.));
    }

    /// One gone before it had come in whole goes on from as small as it was, as the web's copy of it is laid there.
    #[test]
    fn what_goes_as_it_comes_in_fades_from_as_large_as_it_was_drawn() {
        let at = Bounds::new(point(px(10.), px(20.)), size(px(56.), px(56.)));
        let enter = Transform {
            scale: 0.9,
            opacity: 0.4,
            ..Transform::NONE
        };
        let stood = Stood {
            laid: at,
            shown: at,
            enter,
            coming: None,
            within: StandsIn::default(),
            moved: None,
            arrives: None,
        };
        let copy: Copy = Rc::new(|_, _| div().into_any_element());
        let gone = Gone::of(copy, stood, Instant::now(), (false, 0.96), 1);
        assert_eq!((gone.from.scale, gone.from.opacity), (0.9, 1.));
        assert_eq!((gone.to.scale, gone.to.opacity), (0.9 * 0.96, 0.));
    }

    #[test]
    fn brings_a_new_item_in_rising_and_fades_a_gone_one_where_it_stood() {
        let mut drawn = board(lanes(&[&["a", "b"]]), false);
        drawn.set(|it| it.lanes = lanes(&[&["a", "b", "c"]]));
        // Risen 6px below its place, as it comes, and 96% as large.
        near(drawn.at("c"), (2., 46.4));
        drawn.after(250);
        assert_eq!(drawn.at("c"), (0., 40.));
        drawn.set(|it| it.lanes = lanes(&[&["a", "c"]]));
        near(drawn.copy("b").expect("it fades"), (0., 20.));
        // Smaller, about its middle.
        drawn.after(100);
        let copy = drawn.copy("b").expect("it fades");
        assert!(
            copy.0 > 1. && copy.0 < 2. && copy.1 > 20.2 && copy.1 < 20.4,
            "{copy:?}"
        );
        drawn.after(50);
        assert_eq!(drawn.copy("b"), None);
    }

    #[test]
    fn reads_nothing_of_an_item_gone_though_it_goes_and_comes_and_goes_as_it_fades() {
        let mut drawn = board(lanes(&[&["a", "b"]]), false);
        for keys in [&["a"][..], &["a", "b"], &["a"]] {
            drawn.set(|it| it.lanes = lanes(&[keys]));
        }
        assert!(drawn.copy("b").is_some(), "it fades");
        let tree = (drawn.cx).update(|window, cx| window.read_accessibility_tree(cx));
        let read: Vec<_> = (tree.expect("a tree").nodes.iter())
            .filter_map(|(_, node)| node.label().map(str::to_owned))
            .collect();
        assert!(!read.iter().any(|name| name.ends_with("gone")), "{read:?}");
    }

    #[test]
    fn fades_an_item_gone_as_it_came_in_from_where_it_showed() {
        let mut drawn = board(lanes(&[&["a"]]), false);
        drawn.set(|it| it.lanes = lanes(&[&["a", "b"]]));
        near(drawn.at("b"), (2., 26.4));
        drawn.set(|it| it.lanes = lanes(&[&["a"]]));
        near(drawn.copy("b").expect("it fades"), (2., 26.4));
    }

    #[test]
    fn draws_a_list_changed_all_at_once_afresh() {
        let mut drawn = board(lanes(&[&["a"]]), false);
        drawn.set(|it| it.lanes = lanes(&[&["a", "b", "c", "d", "e", "f", "g", "h"]]));
        assert_eq!(drawn.at("h"), (0., 140.));
        drawn.set(|it| it.lanes = lanes(&[&["a"]]));
        assert_eq!(drawn.copy("b"), None);
    }

    #[test]
    fn leaves_an_item_still_where_its_width_changed() {
        let mut drawn = board(lanes(&[&["a", "b"]]), false);
        drawn.set(|it| {
            it.lanes = lanes(&[&["b", "a"]]);
            it.lane_width = 120.;
        });
        assert_eq!(drawn.at("a"), (0., 20.));
    }

    #[test]
    fn with_reduced_motion_moves_nothing() {
        let mut drawn = board(lanes(&[&["a", "b"]]), true);
        drawn.set(|it| it.lanes = lanes(&[&["b", "a", "c"]]));
        assert_eq!((drawn.at("a"), drawn.at("c")), ((0., 20.), (0., 40.)));
    }

    #[test]
    fn where_its_room_is_the_pages_moves_nothing_in_an_update_that_moved_it() {
        let mut drawn = board(lanes(&[&["a", "b"]]), false);
        drawn.set(|it| it.options.steady = true);
        drawn.set(|it| {
            it.lanes = lanes(&[&["b", "a"]]);
            it.top = 30.;
        });
        assert_eq!(drawn.at("a"), (0., 50.));
        // Where it is its items', they slide by as far as it moved.
        let mut drawn = board(lanes(&[&["a", "b"]]), false);
        drawn.set(|it| {
            it.lanes = lanes(&[&["b", "a"]]);
            it.top = 30.;
        });
        assert_eq!(drawn.at("a"), (0., 0.));
    }

    #[test]
    fn slides_what_is_under_one_that_grew_where_it_is_told_so() {
        let mut drawn = board(lanes(&[&["a", "b"]]), false);
        drawn.set(|it| it.tall = 40.);
        assert_eq!(drawn.at("b"), (0., 40.));
        drawn.set(|it| {
            it.tall = 60.;
            it.options.revision = 1;
        });
        assert_eq!(drawn.at("b"), (0., 40.));
        drawn.after(500);
        assert_eq!(drawn.at("b"), (0., 60.));
    }

    #[test]
    fn neither_moves_nor_brings_in_what_was_there_before_but_finishes_what_moves() {
        let mut drawn = board(lanes(&[&["a", "b"], &["c"]]), false);
        drawn.set(|it| {
            it.there = vec!["a", "d"];
            it.lanes = lanes(&[&["b"], &["c", "a", "d"]]);
        });
        assert_eq!((drawn.at("a"), drawn.at("d")), ((100., 20.), (100., 40.)));
        // One on its way as it comes to be known goes on, and one coming in comes in.
        let mut drawn = board(lanes(&[&["a", "b"], &["c"]]), false);
        drawn.set(|it| it.lanes = lanes(&[&["b"], &["c", "a", "d"]]));
        drawn.after(50);
        let (was, risen) = (drawn.at("a"), drawn.at("d"));
        drawn.set(|it| it.there = vec!["a", "d"]);
        assert_eq!((drawn.at("a"), drawn.at("d")), (was, risen));
        assert!(was.0 < 100. && risen.1 > 40.);
    }

    #[test]
    fn slides_a_line_within_as_its_own_order_changes_and_leaves_it_to_a_drag() {
        let mut drawn = board(lanes(&[&["a", "b"], &["c"]]), false);
        drawn.set(|it| it.line = Some((vec!["a", "b"], false)));
        drawn.set(|it| it.line = Some((vec!["b", "a"], false)));
        assert_eq!(drawn.at("a"), (0., 0.));
        drawn.after(500);
        assert_eq!(drawn.at("a"), (0., 20.));
        // Dragged, and let go, its rows are where they are laid out; the rest still move.
        drawn.set(|it| it.line = Some((vec!["a", "b"], true)));
        assert_eq!(drawn.at("a"), (0., 0.));
        drawn.set(|it| {
            it.line = Some((vec!["b", "a"], false));
            it.lanes = lanes(&[&["a", "b"], &["d", "c"]]);
        });
        assert_eq!((drawn.at("a"), drawn.at("c")), ((0., 20.), (100., 0.)));
    }

    #[test]
    fn fades_what_its_list_no_longer_draws_and_moves_it_from_nowhere_when_it_does_again() {
        let mut drawn = board(lanes(&[&["a", "b"], &["c"]]), false);
        drawn.set(|it| {
            it.lanes = lanes(&[&["a"], &["c", "b"]]);
            it.undrawn = vec!["b"];
        });
        assert_eq!(drawn.copy("b"), Some((0., 20.)));
        drawn.after(500);
        assert_eq!(drawn.copy("b"), None);
        drawn.set(|it| {
            it.undrawn = Vec::new();
            it.options.revision = 1;
        });
        assert_eq!(drawn.at("b"), (100., 20.));
    }

    #[test]
    fn leaves_a_list_to_a_drag_while_it_is_still() {
        let mut drawn = board(lanes(&[&["a", "b"]]), false);
        drawn.set(|it| it.lanes = lanes(&[&["b", "a"]]));
        drawn.set(|it| it.options.still = true);
        // What moved stops where it is laid out, and nothing moves until the drag lets go, nor as it does.
        assert_eq!(drawn.at("a"), (0., 20.));
        drawn.set(|it| it.lanes = lanes(&[&["a", "b"]]));
        assert_eq!(drawn.at("a"), (0., 0.));
        drawn.set(|it| {
            it.options.still = false;
            it.lanes = lanes(&[&["b", "a"]]);
        });
        assert_eq!(drawn.at("a"), (0., 20.));
    }

    /// An item in a part that is copied stands where it stood: it isn't taken for one that went.
    #[test]
    fn an_item_in_a_part_copied_is_there_still() {
        struct Lane {
            keys: Vec<&'static str>,
            state: Option<Entity<State>>,
        }
        impl Render for Lane {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let keys = self
                    .keys
                    .iter()
                    .map(|key| SharedString::from(*key))
                    .collect();
                let version = vec![("lane".into(), keys)];
                let lists = list_motion("lists", version, Options::default(), window, cx);
                self.state = Some(lists.state.clone());
                let item = lists.clone();
                let part = gpui_kit::kept("part", (), move |_, _| {
                    let copy = |_: &mut Window, _: &mut App| div().into_any_element();
                    let row = item.item("a", div().h(px(20.)).w(px(100.)));
                    div().child(row.copy(copy))
                });
                lists.root(div().child(part))
            }
        }
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        app.update(|cx| {
            gpui_kit::base::init(cx);
            crate::Theme::set(crate::Appearance::Light, cx);
        });
        let (lane, cx) = app.add_window_view(|_, _| Lane {
            keys: vec!["a"],
            state: None,
        });
        // "b" comes, and goes: an update each, in frames "a" is copied into.
        for keys in [vec!["a"], vec!["a", "b"], vec!["a"]] {
            lane.update(cx, |lane, cx| {
                lane.keys = keys;
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let state = lane.read_with(cx, |lane, _| lane.state.clone().expect("drawn"));
            let stands = state.read_with(cx, |state, _| {
                (state.stood.contains_key("a"), state.gone.len())
            });
            assert_eq!(stands, (true, 0));
        }
    }

    /// A lane of rows 20 high in a box 100 high that slides what it holds: the lists' root around that box, as a board's is, or
    /// in it, as a page's.
    struct Slid {
        keys: Vec<SharedString>,
        within: bool,
        drawn: Rc<std::cell::Cell<usize>>,
        seen: Seen,
        copies: Seen,
    }

    impl Render for Slid {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let version = vec![("lane".into(), self.keys.clone())];
            let lists = list_motion("lists", version, Options::default(), window, cx);
            let (keys, within, inner) = (self.keys.clone(), self.within, lists.clone());
            let (drawn, seen, copies) =
                (self.drawn.clone(), self.seen.clone(), self.copies.clone());
            let lane = crate::css::kept("lane", (keys.clone(), within), move |_, _| {
                drawn.set(drawn.get() + 1);
                let rows = keys.iter().map(|key| {
                    let (seen, copies) = (seen.clone(), copies.clone());
                    let (mine, copied) = (key.clone(), key.clone());
                    let row = canvas(
                        move |bounds, window, _| {
                            seen.borrow_mut().insert(
                                mine.clone(),
                                (window.paint_scale().map_bounds(bounds), window.carrying()),
                            );
                        },
                        |_, _, _, _| {},
                    );
                    let copy = move |_: &mut Window, _: &mut App| {
                        let (copies, copied) = (copies.clone(), copied.clone());
                        let still = canvas(
                            move |bounds, window, _| {
                                copies.borrow_mut().insert(
                                    copied.clone(),
                                    (window.paint_scale().map_bounds(bounds), window.carrying()),
                                );
                            },
                            |_, _, _, _| {},
                        );
                        still.size_full().into_any_element()
                    };
                    let row = div().flex_none().h(px(20.)).child(row.size_full());
                    inner.item(key.clone(), row).copy(copy)
                });
                let rows = div().flex().flex_col().children(rows);
                let rows = match within {
                    true => inner.root(rows).into_any_element(),
                    false => rows.into_any_element(),
                };
                let lane = div().id("scrolls").h(px(100.)).w(px(100.));
                lane.overflow_y_scroll().slides().child(rows)
            });
            match within {
                true => lane.into_any_element(),
                false => lists.root(lane).into_any_element(),
            }
        }
    }

    /// The lists change as what holds them is scrolled, before that has rested: what kept its place is there at once, and
    /// what went fades where it was last seen, not where it was drawn before the scroll.
    #[test]
    fn an_update_as_a_box_slides_finds_its_items_where_it_took_them() {
        for within in [false, true] {
            let app = Box::leak(Box::new(crate::harness::app()));
            let (seen, copies): (Seen, Seen) = (Rc::default(), Rc::default());
            let drawn = Rc::new(std::cell::Cell::new(0));
            let keys = |but: usize| -> Vec<SharedString> {
                (0..40)
                    .filter(|at| *at != but)
                    .map(|at| format!("row {at}").into())
                    .collect()
            };
            let (view, cx) = app.add_window_view(|_, _| Slid {
                keys: keys(usize::MAX),
                within,
                drawn: drawn.clone(),
                seen: seen.clone(),
                copies: copies.clone(),
            });
            cx.simulate_resize(size(px(300.), px(300.)));
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            drawn.set(0);
            for _ in 0..2 {
                cx.simulate_event(ScrollEvent {
                    position: point(px(50.), px(50.)),
                    delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-60.))),
                    ..Default::default()
                });
                cx.run_until_parked();
            }
            assert_eq!(drawn.get(), 0, "it slid");
            seen.borrow_mut().clear();
            view.update(cx, |it, cx| {
                it.keys = keys(8);
                cx.notify();
            });
            cx.run_until_parked();
            let at = |of: &Seen, at: usize| -> f32 {
                let bounds = shown_of(of, &format!("row {at}")).expect("a row");
                bounds.origin.y.into()
            };
            // Down 120 px: the seventh is 20 px down the box, and the eighth was 40 px down it.
            assert_eq!(at(&seen, 7), 20., "within: {within}");
            assert_eq!(at(&copies, 8), 40., "within: {within}");
            // Those after it slide up from 20 px further down.
            assert_eq!(at(&seen, 9), 60., "within: {within}");
        }
    }

    /// Whatever moves is at each moment where it would be drawn for that frame, though the scene plays it: a slide, a journey
    /// between lists, one turned back on its way, what comes and what goes. And the lists are drawn as each change begins and
    /// once it is over, not between.
    #[test]
    fn the_scene_plays_each_motion_as_it_would_be_drawn() {
        let play = |each: bool, reduced: bool| {
            DRAWN_EACH.set(each);
            let mut drawn = board(lanes(&[&["a", "b", "c"], &["d", "e"]]), reduced);
            let renders = Rc::new(std::cell::Cell::new(0));
            drawn.cx.update(|_, cx| {
                let counts = renders.clone();
                drawn.view.update(cx, |it, _| it.renders = Some(counts));
            });
            let changes: [&[&[&'static str]]; 4] = [
                &[&["b", "c", "a"], &["d", "e"]],
                // Before that is over: across, with one gone and one come.
                &[&["b", "a", "f"], &["c", "d"]],
                &[&["a", "b", "f"], &["d"]],
                &[&["a"], &["d", "b", "g"]],
            ];
            let mut seen = Vec::new();
            for change in changes {
                drawn.set(|it| it.lanes = lanes(change));
                renders.set(0);
                for _ in 0..14 {
                    let at = |of: &Seen| {
                        let keys = ["a", "b", "c", "d", "e", "f", "g"].iter();
                        keys.map(|key| shown_of(of, key)).collect::<Vec<_>>()
                    };
                    seen.push((at(&drawn.seen), at(&drawn.copies)));
                    drawn.cx.executor().advance_clock(Duration::from_millis(16));
                    drawn.cx.update(|window, cx| window.simulate_next_frame(cx));
                    drawn.cx.run_until_parked();
                    drawn.cx.update(|window, cx| window.advance_scene(cx));
                }
                // What goes is over first, and what comes, while the rest is still on its way.
                let most = if each { 15 } else { 3 };
                assert!(renders.get() <= most, "{} at {change:?}", renders.get());
                assert!(!each || reduced || renders.get() >= 13, "{}", renders.get());
            }
            DRAWN_EACH.set(false);
            seen
        };
        for reduced in [false, true] {
            let (each, played) = (play(true, reduced), play(false, reduced));
            for (at, (each, played)) in each.iter().zip(&played).enumerate() {
                for (each, played) in [(&each.0, &played.0), (&each.1, &played.1)] {
                    for (key, (each, played)) in each.iter().zip(played).enumerate() {
                        let (Some(each), Some(played)) = (each, played) else {
                            // One is let go of a frame after the other: it is seen through by then.
                            continue;
                        };
                        let apart = [
                            each.origin.x - played.origin.x,
                            each.origin.y - played.origin.y,
                            each.size.width - played.size.width,
                            each.size.height - played.size.height,
                        ];
                        let near = apart.iter().all(|by| by.abs() <= px(1.));
                        assert!(near, "frame {at}, {key}: {each:?}, played {played:?}");
                    }
                }
            }
        }
    }
}
