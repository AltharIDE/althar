//! The finder's morphs, on the kit's motion (the renderer's `features/finder/morph.ts`): what is chosen keeps its
//! identity as it goes somewhere else. A row's name lifts into the field as a chip, and drops back into its row; the Tab
//! hint slides over to become the field's chip; Enter carries the row's name into the page it opens. Each only moves,
//! scales and fades, and with reduced motion only fades. Nothing real is ever hidden for a morph: the copies that fly
//! are decorative, and what they fly to is legible throughout.
//!
//! The web measures where things stand before a change and after it, then animates. Here what the box draws says where it
//! is as it is laid out ([`Places`]); a change is heard as the next frame draws ([`Morph::step`]), when they still say
//! where things stood, and a copy in flight ([`Flying`]) reads where it goes as it is laid out itself, last, in that same
//! frame.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use althar_kit::motion::named::named_at;
use althar_kit::motion::{ENTER, EXIT, MOVE, Moved, SLIDE, Timing, mix, now};
use althar_kit::primitives::Reveal;
use althar_kit::theme::{ActiveTheme as _, colour};
use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Position, Style, Styled as _, Window, canvas, fill, point, px, size,
};

use super::finder::{Chip, ChipFrom, Shown};

/// The words' size in a chip and in the hint, and in a row and the first of them (`one.module.css`).
const SMALL: f32 = 12.5;
const ROW: f32 = 13.5;
const TOP: f32 = 14.;
/// What a chip that comes from nothing grows from, and one that goes nowhere shrinks to.
const GROWS_FROM: f32 = 0.86;
/// How long the page has to draw its name for the words to be carried there.
const NAMED_WITHIN: Duration = Duration::from_millis(500);

type Place = Cell<Option<Bounds<Pixels>>>;

/// Where some words stand, and how big they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Words {
    bounds: Bounds<Pixels>,
    size: f32,
}

/// Where the box's parts were last laid out.
#[derive(Default)]
pub struct Places {
    chip: Place,
    chip_text: Place,
    hint: Place,
    /// The rows' names, by the rows' keys.
    rows: RefCell<HashMap<String, Words>>,
    /// The row the keys are on.
    selected: Place,
}

impl Places {
    fn words(&self, from: &ChipFrom) -> Option<Words> {
        match from {
            ChipFrom::Typed => None,
            ChipFrom::Hint => (self.hint.get()).map(|bounds| Words {
                bounds,
                size: SMALL,
            }),
            ChipFrom::Row(key) => self.rows.borrow().get(key).copied(),
        }
    }

    fn chip(&self) -> Option<Stood> {
        Some(Stood {
            chip: self.chip.get()?,
            text: self.chip_text.get()?,
        })
    }

    /// The box is drawn anew: what isn't in it any more is nowhere.
    fn clear(&self) {
        for place in [&self.chip, &self.chip_text, &self.hint, &self.selected] {
            place.set(None);
        }
        self.rows.borrow_mut().clear();
    }
}

/// Which of the box's parts says where it is.
#[derive(Clone, Debug)]
pub enum Part {
    Chip,
    ChipText,
    Hint,
    /// A row's name, by its key; the first of them is bigger.
    Row(String, bool),
    Selected,
}

/// Put in a part, says where it is laid out. It takes no room.
pub fn placed(places: &Rc<Places>, part: Part) -> impl IntoElement {
    let places = places.clone();
    canvas(
        move |bounds, _, _| match part {
            Part::Chip => places.chip.set(Some(bounds)),
            Part::ChipText => places.chip_text.set(Some(bounds)),
            Part::Hint => places.hint.set(Some(bounds)),
            Part::Selected => places.selected.set(Some(bounds)),
            Part::Row(key, top) => {
                let size = if top { TOP } else { ROW };
                (places.rows.borrow_mut()).insert(key, Words { bounds, size });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A chip as it stood: where it was, and its words within it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stood {
    chip: Bounds<Pixels>,
    text: Bounds<Pixels>,
}

impl Stood {
    /// The chip, moved and scaled about its corner so its words sit where `words` stand, at their size.
    fn over(&self, words: &Words) -> (Point<Pixels>, f32) {
        let scale = words.size / SMALL;
        let within = self.text.origin - self.chip.origin;
        let middle = (words.bounds.size.height - self.text.size.height * scale) / 2.;
        let at = point(
            words.bounds.left() - self.chip.left() - within.x * scale,
            words.bounds.top() + middle - self.chip.top() - within.y * scale,
        );
        (at, scale)
    }
}

/// A copy of the chip on its way, over the box.
#[derive(Clone, Debug, PartialEq)]
enum Way {
    /// From where some words stood, to the chip they became.
    Lift { from: Words },
    /// From where the chip stood, back into the words it came from.
    Drop { stood: Stood },
    /// It goes where it stood: it has nowhere to go back to.
    Leave { stood: Stood },
}

#[derive(Clone, Debug, PartialEq)]
struct Flight {
    chip: Chip,
    way: Way,
    since: Instant,
}

/// The words being carried into the page opened.
#[derive(Clone)]
struct Carried {
    title: String,
    from: Words,
    closed: Instant,
    /// Where the page names them, and since when they go there.
    to: Option<(Point<Pixels>, Instant)>,
}

/// How the field stands beside a chip that came or went, rather than jumping by the chip's width.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Beside {
    /// It glides from where it was laid out.
    From(Pixels, Timing),
    /// It keeps to the edge of the chip as that grows.
    Grows,
}

/// Where the highlight is on its way from, in the list, and since when.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Lit {
    from: Option<(f32, f32)>,
    to: (f32, f32),
    since: Option<Instant>,
    /// Since when no row is chosen.
    out: Option<Instant>,
    on: bool,
}

/// How many places of what is left of a curve are looked at.
const LOOKS: u32 = 24;

impl Lit {
    /// Its top and its height now.
    fn at(&self, now: Instant) -> (f32, f32) {
        let (Some(from), Some(since)) = (self.from, self.since) else {
            return self.to;
        };
        if !self.going(now) {
            return self.to;
        }
        let progress = SLIDE.progress(now.saturating_duration_since(since));
        (
            mix(from.0, self.to.0, progress),
            mix(from.1, self.to.1, progress),
        )
    }

    /// Whether what is left of the way still moves it by a quarter of a pixel: the spring is at its end to the eye long
    /// before its time is over, later the further it goes.
    fn going(&self, now: Instant) -> bool {
        let (Some(from), Some(since)) = (self.from, self.since) else {
            return false;
        };
        let elapsed = now.saturating_duration_since(since);
        if SLIDE.done(elapsed) {
            return false;
        }
        let far = (self.to.0 - from.0).abs().max((self.to.1 - from.1).abs());
        let left = SLIDE.duration - elapsed;
        (0..LOOKS).any(|look| {
            let ahead = SLIDE.progress(elapsed + left * look / LOOKS);
            (1. - ahead).abs() * far >= 0.25
        })
    }

    /// The row chosen is at `row` now, or none is.
    fn sees(&mut self, row: Option<(f32, f32)>, reduced: bool, now: Instant) {
        let Some(row) = row else {
            if std::mem::take(&mut self.on) {
                self.to = self.at(now);
                (self.from, self.since) = (None, None);
                self.out = (!reduced).then_some(now);
            }
            return;
        };
        if !std::mem::replace(&mut self.on, true) || reduced {
            // Placed where it starts, then free to slide from there.
            (self.from, self.since, self.to) = (None, None, row);
        } else if self.to != row {
            self.from = Some(self.at(now));
            (self.to, self.since) = (row, Some(now));
        }
        self.out = None;
    }

    fn opacity(&self, now: Instant) -> f32 {
        match (self.on, self.out) {
            (true, _) => 1.,
            (false, None) => 0.,
            (false, Some(out)) => 1. - FADES.progress(now.saturating_duration_since(out)),
        }
    }
}

/// `opacity var(--fast) var(--ease)`.
const FADES: Timing = Timing {
    duration: tokens::FAST,
    easing: tokens::EASE,
};

/// What the box last drew: the step it was on.
#[derive(Clone, Debug, PartialEq)]
struct Drew {
    chip: Option<Chip>,
    acting: bool,
}

/// The box's motion, from one frame to the next.
#[derive(Default)]
pub struct Morph {
    /// Brings the row the keys moved to into sight.
    pub reveal: Reveal,
    /// Where the field's caret is, for →.
    pub ended: super::view::Ended,
    pub places: Rc<Places>,
    drew: Option<Drew>,
    flight: Option<Flight>,
    /// Since when the chip arrives of itself, and whether the field keeps to its edge.
    arrives: Option<Instant>,
    beside: Option<(Beside, Instant)>,
    /// What was just landed on is seen landing: the chip, or the words a chip went back to.
    lands: Option<(ChipFrom, bool, Instant)>,
    /// Where the field was last laid out.
    field: Rc<Cell<Option<Pixels>>>,
    lit: Rc<Cell<Lit>>,
    carried: Option<Carried>,
}

/// How far along `timing` is since `since`, while it isn't over.
fn along(since: Instant, timing: Timing, now: Instant) -> Option<f32> {
    let elapsed = now.saturating_duration_since(since);
    (!timing.done(elapsed)).then(|| timing.progress(elapsed))
}

impl Morph {
    /// Hears what the box shows now, before it is laid out: a step in or out starts what it is seen by.
    pub fn step(&mut self, shown: &Shown, window: &Window, cx: &App) {
        let (now, reduced) = (now(cx), cx.reduce_motion());
        if shown.closed {
            self.closes(shown, now, reduced, window, cx);
            return;
        }
        self.carried = None;
        let drew = Drew {
            chip: shown.chip.clone(),
            acting: shown.acting,
        };
        if let Some(was) = self.drew.replace(drew) {
            self.stepped(&was, shown, now, reduced);
        }
        self.places.clear();
    }

    fn stepped(&mut self, was: &Drew, shown: &Shown, now: Instant, reduced: bool) {
        // One whose words alone changed is the same chip.
        let origin = |chip: &Option<Chip>| chip.as_ref().map(|one| (one.from.clone(), one.asking));
        if (origin(&was.chip), was.acting) == (origin(&shown.chip), shown.acting) {
            return;
        }
        let slides = |timing| {
            let field = self.field.get().filter(|_| !reduced)?;
            Some((Beside::From(field, timing), now))
        };
        let back = was.acting && !shown.acting || shown.chip.is_none();
        (self.flight, self.arrives) = (None, None);
        match (&was.chip, &shown.chip) {
            (Some(chip), _) if back => {
                let Some(stood) = self.places.chip() else {
                    return;
                };
                let typed = chip.from == ChipFrom::Typed;
                self.beside = slides(if typed { EXIT } else { MOVE });
                self.flight = Some(Flight {
                    chip: chip.clone(),
                    way: match typed || reduced {
                        true => Way::Leave { stood },
                        false => Way::Drop { stood },
                    },
                    since: now,
                });
                self.lands = (!typed && !reduced).then(|| (chip.from.clone(), false, now));
            }
            (_, Some(chip)) => {
                let from = self.places.words(&chip.from).filter(|_| !reduced);
                self.beside = match chip.from {
                    ChipFrom::Typed => (!reduced).then_some((Beside::Grows, now)),
                    _ => slides(MOVE),
                };
                match from {
                    None => self.arrives = Some(now),
                    Some(from) => {
                        self.flight = Some(Flight {
                            chip: chip.clone(),
                            way: Way::Lift { from },
                            since: now,
                        });
                        self.lands = Some((chip.from.clone(), true, now));
                    }
                }
            }
            _ => {}
        }
    }

    /// The box closed: what flew in it is gone with it, and what was chosen is carried into the page that names it.
    fn closes(&mut self, shown: &Shown, now: Instant, reduced: bool, window: &Window, cx: &App) {
        if self.drew.take().is_some() {
            let went = shown.went.as_ref().filter(|_| !reduced);
            self.carried = went.and_then(|went| {
                let from = match &went.row {
                    Some(key) => self.places.words(&ChipFrom::Row(key.clone())),
                    None => (self.places.chip_text.get()).map(|bounds| Words {
                        bounds,
                        size: SMALL,
                    }),
                }?;
                Some(Carried {
                    title: went.title.clone(),
                    from,
                    closed: now,
                    to: None,
                })
            });
            let places = self.places.clone();
            places.clear();
            *self = Morph {
                places,
                carried: self.carried.take(),
                ..Morph::default()
            };
        }
        let Some(carried) = &mut self.carried else {
            return;
        };
        if carried.to.is_none()
            && let Some(at) = named_at(&carried.title, carried.closed, window, cx)
        {
            carried.to = Some((at.origin, now));
        }
        let over = match carried.to {
            Some((_, since)) => carried_opacity(since, now) == 0.,
            None => now.saturating_duration_since(carried.closed) > NAMED_WITHIN,
        };
        if over {
            self.carried = None;
        }
    }

    /// Whether anything moves, so the next frame is drawn too.
    pub fn moves(&self, cx: &App) -> bool {
        let now = now(cx);
        self.carried.is_some()
            || (self.flight.as_ref()).is_some_and(|flight| along(flight.since, MOVE, now).is_some())
            || (self.arrives).is_some_and(|since| along(since, ENTER, now).is_some())
            || (self.beside).is_some_and(|(_, since)| along(since, MOVE, now).is_some())
            || (self.lands.as_ref()).is_some_and(|(.., since)| along(*since, EXIT, now).is_some())
    }

    /// How the chip shows: its opacity, and its size about its start.
    pub fn chip(&self, cx: &App) -> (f32, f32) {
        let now = now(cx);
        if let Some(p) = self.arrives.and_then(|since| along(since, ENTER, now)) {
            let from = if cx.reduce_motion() { 1. } else { GROWS_FROM };
            return (p, mix(from, 1., p));
        }
        match &self.lands {
            Some((_, true, since)) => (landing(*since, now), 1.),
            _ => (1., 1.),
        }
    }

    /// How what a chip goes back to shows: a row's name by its key, or the hint.
    pub fn landed(&self, on: &ChipFrom, cx: &App) -> f32 {
        match &self.lands {
            Some((one, false, since)) if one == on => landing(*since, now(cx)),
            _ => 1.,
        }
    }

    /// The field, which glides to its new place beside a chip that came or went.
    pub fn beside(&self, field: impl IntoElement) -> Slid {
        Slid {
            child: field.into_any_element(),
            beside: self.beside,
            at: self.field.clone(),
            places: self.places.clone(),
        }
    }

    /// The one highlight, under the row chosen, sliding to each next one rather than a row lighting up.
    pub fn glide(&self) -> Glide {
        Glide {
            lit: self.lit.clone(),
            places: self.places.clone(),
        }
    }

    /// The copy of a chip in flight, drawn by `chip` with how much of its pill shows; none where none flies.
    pub fn flying(&self, chip: impl FnOnce(&Chip, f32) -> AnyElement, cx: &App) -> Option<Flying> {
        let flight = self.flight.as_ref()?;
        let elapsed = now(cx).saturating_duration_since(flight.since);
        let timing = match flight.way {
            Way::Leave { .. } => EXIT,
            _ => MOVE,
        };
        if timing.done(elapsed) {
            return None;
        }
        let progress = timing.progress(elapsed);
        // The pill grows as the words lift, and fades sooner as they land: over a share of the flight.
        let share = |of: f32| Timing {
            duration: MOVE.duration.mul_f32(of),
            ..MOVE
        };
        let (opacity, pill) = match flight.way {
            Way::Lift { .. } => (1. - progress, share(0.6).progress(elapsed)),
            Way::Drop { .. } => (1. - progress, 1. - share(0.5).progress(elapsed)),
            Way::Leave { .. } => (1. - progress, 1.),
        };
        let copy = chip(&flight.chip, pill.clamp(0., 1.));
        let child = gpui_kit::div().opacity(opacity.clamp(0., 1.));
        Some(Flying {
            child: gpui_kit::ParentElement::child(child, copy).into_any_element(),
            goes: Goes::Chip(flight.way.clone(), flight.chip.from.clone()),
            progress,
            shrinks: !cx.reduce_motion(),
            places: self.places.clone(),
            drawn: None,
        })
    }

    /// The words on their way into the page, drawn by `words` at the size they were; none until the page names them.
    pub fn carrying(
        &self,
        words: impl FnOnce(&str, f32) -> AnyElement,
        cx: &App,
    ) -> Option<Flying> {
        let carried = self.carried.as_ref()?;
        let (to, since) = carried.to?;
        let progress = along(since, SLIDE, now(cx))?;
        let copy = words(&carried.title, carried.from.size);
        let child = gpui_kit::div()
            .w(carried.from.bounds.size.width)
            .opacity(carried_opacity(since, now(cx)));
        Some(Flying {
            child: gpui_kit::ParentElement::child(child, copy).into_any_element(),
            goes: Goes::Words(carried.from.bounds.origin, to),
            progress,
            shrinks: !cx.reduce_motion(),
            places: self.places.clone(),
            drawn: None,
        })
    }
}

/// How the words carried into the page show: they fade along a spring, which comes to its end and past it well before it rests.
/// From then on there is nothing of them to draw.
fn carried_opacity(since: Instant, now: Instant) -> f32 {
    let progress = SLIDE.progress(now.saturating_duration_since(since));
    mix(0.7, 0., progress).clamp(0., 1.)
}

/// How what a copy flew to is seen landing on: never less than half there.
fn landing(since: Instant, now: Instant) -> f32 {
    along(since, EXIT, now).map_or(1., |p| mix(0.5, 1., p))
}

enum Goes {
    Chip(Way, ChipFrom),
    Words(Point<Pixels>, Point<Pixels>),
}

/// A copy drawn over the window, on its way from one of the box's parts to another. It answers nothing.
pub struct Flying {
    child: AnyElement,
    goes: Goes,
    progress: f32,
    /// It shrinks as it goes nowhere.
    shrinks: bool,
    places: Rc<Places>,
    /// Where it is drawn, moved and scaled about its corner.
    drawn: Option<(Point<Pixels>, Point<Pixels>, f32)>,
}

impl Flying {
    /// Where it stands of itself, how far it is from there now, and its size; nowhere where what it goes by isn't drawn.
    fn way(&self) -> Option<(Point<Pixels>, Point<Pixels>, f32)> {
        let part = |(at, scale): (Point<Pixels>, f32), of: f32| (at * of, mix(1., scale, of));
        let shrinks = |stood: &Stood| {
            let to = if self.shrinks { GROWS_FROM } else { 1. };
            let scale = mix(1., to, self.progress);
            // About the middle of its start.
            let down = stood.chip.size.height * (1. - scale) / 2.;
            (stood.chip.origin, point(px(0.), down), scale)
        };
        let (at, (by, scale)) = match &self.goes {
            Goes::Words(from, to) => (*from, ((*to - *from) * self.progress, 1.)),
            Goes::Chip(Way::Leave { stood }, _) => return Some(shrinks(stood)),
            Goes::Chip(Way::Lift { from }, _) => {
                let stood = self.places.chip()?;
                (
                    stood.chip.origin,
                    part(stood.over(from), 1. - self.progress),
                )
            }
            Goes::Chip(Way::Drop { stood }, from) => match self.places.words(from) {
                Some(words) => (stood.chip.origin, part(stood.over(&words), self.progress)),
                // The row isn't among the results any more: it goes where it stood.
                None => return Some(shrinks(stood)),
            },
        };
        Some((at, by, scale))
    }
}

/// `child`, taking no room where it is laid out: at the start of what holds it, at its own size.
fn roomless(child: LayoutId, window: &mut Window, cx: &mut App) -> LayoutId {
    let style = Style {
        position: Position::Absolute,
        inset: gpui_kit::Edges {
            top: px(0.).into(),
            left: px(0.).into(),
            ..Style::default().inset
        },
        ..Style::default()
    };
    window.request_layout(style, [child], cx)
}

impl Element for Flying {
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
        let child = self.child.request_layout(window, cx);
        (roomless(child, window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        laid: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some((at, by, scale)) = self.way() else {
            return;
        };
        let (whole, rest) = Moved::whole(by, window.scale_factor());
        let at = at + whole;
        self.drawn = Some((at, rest, scale));
        let child = &mut self.child;
        window.with_element_offset(at - laid.origin, |window| {
            Moved::painted(scale, rest, at, window, |window| child.prepaint(window, cx))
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
        let Some((at, rest, scale)) = self.drawn else {
            return;
        };
        let child = &mut self.child;
        Moved::painted(scale, rest, at, window, |window| child.paint(window, cx));
    }
}

/// The field, drawn on its way to where it is laid out.
pub struct Slid {
    child: AnyElement,
    beside: Option<(Beside, Instant)>,
    at: Rc<Cell<Option<Pixels>>>,
    places: Rc<Places>,
}

impl Slid {
    fn by(&self, to: Pixels, now: Instant) -> Pixels {
        let Some((beside, since)) = self.beside else {
            return px(0.);
        };
        let (off, timing) = match beside {
            Beside::From(from, timing) => (from - to, timing),
            Beside::Grows => {
                let chip = self.places.chip.get().map(|chip| chip.size.width);
                (-chip.unwrap_or_default() * (1. - GROWS_FROM), ENTER)
            }
        };
        match along(since, timing, now) {
            Some(progress) if off.abs() >= px(0.5) => off * (1. - progress),
            _ => px(0.),
        }
    }
}

impl Element for Slid {
    type RequestLayoutState = ();
    type PrepaintState = Point<Pixels>;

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

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Point<Pixels> {
        self.at.set(Some(bounds.left()));
        let by = point(self.by(bounds.left(), now(cx)), px(0.));
        let (whole, rest) = Moved::whole(by, window.scale_factor());
        let child = &mut self.child;
        window.with_element_offset(whole, |window| {
            Moved::painted(1., rest, bounds.origin, window, |window| {
                child.prepaint(window, cx)
            })
        });
        rest
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        rest: &mut Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        Moved::painted(1., *rest, bounds.origin, window, |window| {
            child.paint(window, cx)
        });
    }
}

/// The highlight: first in the list, so it is painted under the rows, once they have said where they are.
pub struct Glide {
    lit: Rc<Cell<Lit>>,
    places: Rc<Places>,
}

impl Element for Glide {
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
            inset: gpui_kit::Edges {
                top: px(0.).into(),
                left: px(0.).into(),
                right: px(0.).into(),
                ..Style::default().inset
            },
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        list: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let now = now(cx);
        let row = self.places.selected.get().map(|row| {
            let top = f32::from(row.top() - list.top());
            (top, f32::from(row.size.height))
        });
        let mut lit = self.lit.get();
        lit.sees(row, cx.reduce_motion(), now);
        self.lit.set(lit);
        let opacity = lit.opacity(now);
        if opacity > 0. {
            let (top, height) = lit.at(now);
            let at = Bounds::new(
                point(list.left(), list.top() + px(top)),
                size(list.size.width, px(height)),
            );
            let ground = colour(cx.theme().tokens.hover_paper).opacity(opacity);
            window.paint_quad(fill(at, ground).corner_radii(px(8.)));
        }
        if lit.going(now) || (!lit.on && opacity > 0.) {
            window.request_animation_frame();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn a_chip_over_a_rows_name_has_its_words_where_the_name_stands_at_its_size() {
        let stood = Stood {
            chip: bounds(100., 50., 120., 24.),
            text: bounds(125., 55., 87., 14.),
        };
        let words = Words {
            bounds: bounds(140., 200., 100., 18.),
            size: ROW,
        };
        let (by, scale) = stood.over(&words);
        assert_eq!(scale, ROW / SMALL);
        // Its words, scaled about the chip's corner and moved: at the name's start, and in the middle of its line.
        let left = f32::from(stood.chip.left() + by.x) + 25. * scale;
        let middle = f32::from(stood.chip.top() + by.y) + (5. + 7.) * scale;
        assert!((left - 140.).abs() < 0.01, "{left}");
        assert!((middle - 209.).abs() < 0.01, "{middle}");
    }

    #[test]
    fn the_highlight_slides_from_where_it_is_and_with_less_motion_is_there_at_once() {
        let start = Instant::now();
        let mut lit = Lit::default();
        lit.sees(Some((0., 44.)), false, start);
        assert_eq!((lit.at(start), lit.going(start)), ((0., 44.), false));
        lit.sees(Some((60., 38.)), false, start);
        assert_eq!(lit.at(start), (0., 44.));
        let midway = start + SLIDE.duration / 5;
        let (top, _) = lit.at(midway);
        assert!(top > 0. && top < 60., "{top}");
        // Another chosen on its way: from there.
        lit.sees(Some((98., 38.)), false, midway);
        assert_eq!(lit.at(midway).0, top);
        assert_eq!(lit.at(midway + SLIDE.duration), (98., 38.));
        // It rests once nothing of its way shows, sooner the shorter it is, and where it rests is its row's place.
        let rests = |by: f32| {
            let mut lit = Lit::default();
            lit.sees(Some((0., 38.)), false, start);
            lit.sees(Some((by, 38.)), false, start);
            let after = (0..=SLIDE.duration.as_millis() as u64)
                .find(|ms| !lit.going(start + Duration::from_millis(*ms)));
            let after = Duration::from_millis(after.expect("it rests"));
            assert_eq!(lit.at(start + after), (by, 38.));
            let before = lit.at(start + after - Duration::from_millis(1)).0;
            assert!((before - by).abs() < 1., "{before} is not yet {by}");
            after
        };
        assert!(rests(38.) < rests(600.) && rests(38.) < SLIDE.duration * 9 / 10);
        lit.sees(Some((0., 44.)), true, midway);
        assert_eq!((lit.at(midway), lit.going(midway)), ((0., 44.), false));
        // None chosen: it fades where it stands, and the next is lit in its place at once.
        lit.sees(None, false, midway);
        assert_eq!(lit.opacity(midway + tokens::FAST), 0.);
        lit.sees(Some((60., 38.)), false, midway);
        assert_eq!((lit.at(midway), lit.opacity(midway)), ((60., 38.), 1.));
    }

    /// The words carried into the page are let go of as they are gone, and not as their spring rests: every frame between
    /// would show nothing new.
    #[test]
    fn the_words_carried_into_the_page_are_gone_before_their_spring_rests() {
        let since = Instant::now();
        let shows = |ms| carried_opacity(since, since + Duration::from_millis(ms));
        assert_eq!(shows(0), 0.7);
        let gone = (0..).find(|ms| shows(*ms) == 0.).expect("they go");
        assert!((0..gone).all(|ms| shows(ms) > 0.));
        assert!(
            u128::from(gone) < SLIDE.duration.as_millis() * 6 / 10,
            "{gone} ms"
        );
        // Nor do they come back.
        assert!((gone..400).all(|ms| shows(ms) == 0.));
    }
}
