//! What floats on the composer's edge changing shape in place (`lib/motion/edgeMorph.ts`), as the merging pill opening
//! into its card and folding back: where everything there stood the frame before the change (as drawn, mid-flight
//! included), and where it is laid out after it; then each piece glides from where it was, on the move spring.
//!
//! - [`Edge::piece`]: words or a mark, the same thing in both shapes (#1168, its dot, "Merging"), the web's `data-m`.
//!   It moves and scales from where its match stood: by centres where it is a mark (`data-m-at="center"`), otherwise
//!   by its left edge and middle, as words do, scaled by the ratio of the text sizes they are drawn at.
//! - [`Edge::surface`]: a surface (`data-m-box`). It reshapes from its match's box to its own, at its true corner
//!   radius and shadow, never stretched: its own background, border and shadow are painted at the box between, while
//!   what it holds is laid out at its new size.
//! - [`Edge::fresh`]: what only one shape has (`data-m-in`). It fades in once what travels has all but landed (160 ms
//!   on), so a title never shows under a number still on its way; a piece or surface with no match fades in so too.
//!   What goes fades out at once, from the still copy its [`Edge::ghost`] gives (`data-m-ghost`), what moved on hidden
//!   in it (the copy is told which keys are still here).
//! - [`Edge::other`]: whatever else floats there and stays (the run chip, the goal) glides to where the change put it,
//!   rather than jumping. Where the edge is one place's and what changes shape on it another's, the place draws it
//!   through [`edge_held`] and gives itself to what it holds ([`Edge::held`]): a change of any [`edge_morph`] in it is
//!   then the edge's too.
//!
//! A change is a frame whose `shape` differs from the last ([`edge_morph`]): the web reads the edge as the change is
//! asked for and plays it once it is drawn, once a change however many pills on it change (`shootEdgeOnce`); here the
//! place that draws the edge names its shape, and every piece reads, as it prepaints, where it stood the frame before.
//! A change mid-way turns it back from where it is drawn. With reduced motion nothing travels; what comes and goes only
//! fades, at once.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AbsoluteLength, AnyElement, App, AvailableSpace, Bounds, BoxShadow, Corners, Element,
    ElementId, Entity, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Notes,
    ParentElement, Pixels, Point, Refineable, SharedString, Style, StyleRefinement, Styled, Window,
    div, point, px, size, transparent_black,
};

use crate::{
    dom::Unsaid,
    observe::gliding,
    primitives::{Provide, provided},
};

use super::{ENTER, EXIT, MOVE, Moved, Transform, mix, moved, reduced_motion};

/// How long what only one shape has waits before it fades in: what travels has all but landed by then.
pub const FRESH_AFTER: Duration = Duration::from_millis(160);

/// A still copy of what only the old shape had, given the keys still on the edge, to hide what moved on.
pub type Ghost = Rc<dyn Fn(&HashSet<SharedString>, &mut Window, &mut App) -> AnyElement>;

#[derive(Clone, Copy, Debug)]
struct PieceWas {
    shown: Bounds<Pixels>,
    /// The size of its text as drawn, a scale of ours included.
    font: f32,
    center: bool,
}

#[derive(Clone, Debug)]
struct SurfaceWas {
    shown: Bounds<Pixels>,
    radii: Corners<Pixels>,
    shadows: Vec<BoxShadow>,
}

/// Where everything on the edge stood: the web's `EdgeShot`.
#[derive(Clone, Default)]
struct Shot {
    pieces: HashMap<SharedString, PieceWas>,
    surfaces: HashMap<SharedString, SurfaceWas>,
    others: HashMap<SharedString, Bounds<Pixels>>,
    ghosts: Vec<(SharedString, Ghost, Bounds<Pixels>)>,
}

/// Where one thing on the edge stands.
#[derive(Clone)]
enum Stands {
    Piece(SharedString, PieceWas),
    Surface(SharedString, SurfaceWas),
    Other(SharedString, Bounds<Pixels>),
    Ghost(SharedString, Ghost, Bounds<Pixels>),
}

impl Shot {
    fn take(&mut self, stands: Stands) {
        match stands {
            Stands::Piece(key, was) => {
                self.pieces.insert(key, was);
            }
            Stands::Surface(key, was) => {
                self.surfaces.insert(key, was);
            }
            Stands::Other(key, bounds) => {
                self.others.insert(key, bounds);
            }
            Stands::Ghost(key, copy, bounds) => {
                let ghost = (key, copy, bounds);
                match self.ghosts.iter_mut().find(|one| one.0 == ghost.0) {
                    Some(one) => *one = ghost,
                    None => self.ghosts.push(ghost),
                }
            }
        }
    }
}

/// What `state`'s frame has of where it `stands`, which a copy of it into another says of that one's.
fn note(state: &Entity<State>, stands: Stands, window: &mut Window, cx: &App) {
    window.stands_here();
    let (state, notes) = (state.clone(), state.read(cx).notes.clone());
    window.note(&notes, move |cx| {
        state.update(cx, |state, _| state.now.take(stands.clone()))
    });
}

#[derive(Clone, Copy, Debug)]
struct Glide {
    by: Point<Pixels>,
    scale: f32,
    origin: Point<f32>,
    since: Instant,
}

impl Glide {
    fn at(&self, now: Instant) -> Option<(Point<Pixels>, f32)> {
        let elapsed = now.saturating_duration_since(self.since);
        if MOVE.done(elapsed) {
            return None;
        }
        let progress = MOVE.progress(elapsed);
        Some((self.by * (1. - progress), mix(self.scale, 1., progress)))
    }
}

#[derive(Clone)]
struct Reshape {
    from: SurfaceWas,
    since: Instant,
}

#[derive(Default)]
struct State {
    /// The frame that asked for the edge last: asked for again in it, as one laid out twice is, it is the same edge.
    asked: Option<usize>,
    shape: Option<SharedString>,
    reduced: bool,
    /// The shot of the frame before, while a change is under way this frame.
    change: Option<Shot>,
    /// The shot of the frame before, for a change told by something it holds ([`edge_held`]).
    before: Shot,
    /// Where everything stands as this frame draws it, the shot of the next change.
    now: Shot,
    /// Emptied with `now`, for what is copied to say again where it stands.
    notes: Notes,
    glides: HashMap<SharedString, Glide>,
    reshapes: HashMap<SharedString, Reshape>,
    fading_in: Rc<RefCell<HashMap<SharedString, Instant>>>,
    fading_out: Vec<(Ghost, Bounds<Pixels>, HashSet<SharedString>, Instant)>,
}

impl State {
    /// A change from where `shot` saw everything: turned back mid-way, from where it is drawn; the copies laid down
    /// cleared.
    fn change(&mut self, shot: Shot) {
        self.glides.clear();
        self.reshapes.clear();
        self.fading_out.clear();
        self.change = Some(shot);
    }

    /// Puts away what has faded in.
    fn settle(&mut self, now: Instant) {
        let delay = if self.reduced {
            Duration::ZERO
        } else {
            FRESH_AFTER
        };
        self.fading_in.borrow_mut().retain(|_, since| {
            !ENTER.done(now.saturating_duration_since(*since).saturating_sub(delay))
        });
    }
}

/// The edge what is being made stands on, and which of what floats there it is ([`Edge::held`]).
struct Holding {
    state: Entity<State>,
    key: SharedString,
}

/// An edge whose shape is that of what it holds: it changes in the frame an [`edge_morph`] in it does.
pub fn edge_held(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Edge {
    let state = window.use_keyed_state(id.into(), cx, |_, _| State::default());
    let reduced = reduced_motion(cx);
    let now = cx.background_executor().now();
    let frame = window.drawing_frame();
    state.update(cx, |state, _| {
        if state.asked.replace(frame) == Some(frame) {
            return;
        }
        state.reduced = reduced;
        state.before = std::mem::take(&mut state.now);
        state.notes.empty();
        state.change = None;
        state.settle(now);
    });
    Edge::of(state, now, cx)
}

/// The edge that holds what is being made, if one does: what only its shape now has fades in through it, and what goes
/// leaves its copy to it.
pub fn edge_around(cx: &mut App) -> Option<Edge> {
    let holding = provided::<Holding>()?;
    let now = cx.background_executor().now();
    Some(Edge::of(holding.state.clone(), now, cx))
}

/// Tells the edge that holds what is being made that it changed shape this frame. What changed is another thing than
/// it was, as the web's pill and card are: it doesn't glide itself.
fn tell_around(cx: &mut App) {
    let Some(holding) = provided::<Holding>() else {
        return;
    };
    holding.state.update(cx, |state, _| {
        if state.change.is_none() {
            let before = std::mem::take(&mut state.before);
            state.change(before);
        }
        if let Some(shot) = &mut state.change {
            shot.others.remove(&holding.key);
        }
    });
}

/// The edge as a place draws it this frame. See the module.
#[derive(Clone)]
pub struct Edge {
    state: Entity<State>,
    /// What had no match in the shape before, while a change is under way.
    shot: Option<Rc<(HashSet<SharedString>, HashSet<SharedString>)>>,
    fading_in: Rc<RefCell<HashMap<SharedString, Instant>>>,
    reduced: bool,
    now: Instant,
}

/// The edge, keyed by `id` in the place that draws it, showing `shape` this frame.
pub fn edge_morph(
    id: impl Into<ElementId>,
    shape: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Edge {
    let now = cx.background_executor().now();
    let reduced = reduced_motion(cx);
    let shape = shape.into();
    let state = window.use_keyed_state(id.into(), cx, |_, _| State::default());
    let frame = window.drawing_frame();
    let changed = state.update(cx, |state, _| {
        let was = state.shape.replace(shape.clone());
        if state.asked.replace(frame) == Some(frame) && was.as_ref() == Some(&shape) {
            return state.change.is_some();
        }
        state.reduced = reduced;
        let shot = std::mem::take(&mut state.now);
        state.notes.empty();
        state.change = None;
        if was.is_some_and(|was| was != shape) {
            state.change(shot);
        }
        state.settle(now);
        state.change.is_some()
    });
    if changed {
        tell_around(cx);
    }
    Edge::of(state, now, cx)
}

impl Edge {
    fn of(state: Entity<State>, now: Instant, cx: &App) -> Edge {
        let read = state.read(cx);
        Edge {
            shot: read.change.as_ref().map(|shot| {
                Rc::new((
                    shot.pieces.keys().cloned().collect(),
                    shot.surfaces.keys().cloned().collect(),
                ))
            }),
            fading_in: read.fading_in.clone(),
            reduced: read.reduced,
            state,
            now,
        }
    }

    /// One of what floats on an edge that changes as what it holds does ([`edge_held`]): it glides to where a change
    /// of another put it, and a change of its own is the edge's.
    pub fn held(&self, key: impl Into<SharedString>, child: impl IntoElement) -> Glider {
        let key = key.into();
        let holding = Rc::new(Holding {
            state: self.state.clone(),
            key: key.clone(),
        });
        self.other(key, Provide::new(holding, child))
    }

    /// Its opacity, for what fades in: what has no match, as the change is drawn, and what is fading in already.
    fn fade(&self, key: &SharedString, comes: bool) -> f32 {
        let mut fading = self.fading_in.borrow_mut();
        if comes {
            fading.insert(key.clone(), self.now);
        }
        let Some(since) = fading.get(key) else {
            return 1.;
        };
        let delay = if self.reduced {
            Duration::ZERO
        } else {
            FRESH_AFTER
        };
        ENTER.after(delay, self.now.saturating_duration_since(*since))
    }

    /// Words or a mark, the same thing in both shapes, drawn with text `font` px high; `center` for a mark, which
    /// meets its match by centres.
    pub fn piece<E: IntoElement + Styled>(
        &self,
        key: impl Into<SharedString>,
        center: bool,
        font: Pixels,
        child: E,
    ) -> Glider {
        let key: SharedString = key.into();
        let comes = self
            .shot
            .as_ref()
            .is_some_and(|shot| !shot.0.contains(&key));
        let opacity = self.fade(&key, comes);
        Glider {
            state: self.state.clone(),
            key,
            kind: Kind::Piece {
                center,
                font: font.into(),
            },
            child: Some(faded(child, opacity)),
            fading: opacity < 1.,
            read: 1.,
        }
    }

    /// Whatever else floats there and stays: it glides to where the change put it.
    pub fn other<E: IntoElement>(&self, key: impl Into<SharedString>, child: E) -> Glider {
        Glider {
            state: self.state.clone(),
            key: key.into(),
            kind: Kind::Other,
            child: Some(child.into_any_element()),
            fading: false,
            read: 1.,
        }
    }

    /// What only one shape has: it fades in once what travels has all but landed.
    pub fn fresh<E: IntoElement + Styled>(
        &self,
        key: impl Into<SharedString>,
        child: E,
    ) -> AnyElement {
        let key: SharedString = key.into();
        faded(child, self.fade(&key, self.shot.is_some()))
    }

    /// A surface: it reshapes from its match's box to its own, at its own corners and shadow.
    pub fn surface(&self, key: impl Into<SharedString>) -> Surface {
        let key: SharedString = key.into();
        let comes = self
            .shot
            .as_ref()
            .is_some_and(|shot| !shot.1.contains(&key));
        let opacity = self.fade(&key, comes);
        Surface {
            state: self.state.clone(),
            key,
            style: StyleRefinement::default(),
            children: Vec::new(),
            opacity,
        }
    }

    /// What only the old shape has, drawn as `child` and known by `key`: once it goes, `copy` fades out where it was.
    pub fn ghost<E: IntoElement>(
        &self,
        key: impl Into<SharedString>,
        copy: impl Fn(&HashSet<SharedString>, &mut Window, &mut App) -> AnyElement + 'static,
        child: E,
    ) -> Glider {
        Glider {
            state: self.state.clone(),
            key: key.into(),
            kind: Kind::Ghost(Rc::new(copy)),
            child: Some(child.into_any_element()),
            fading: false,
            read: 1.,
        }
    }

    /// What holds the edge: where what goes fades out from, above the page.
    pub fn scope(&self, child: impl IntoElement) -> Scope {
        Scope {
            state: self.state.clone(),
            child: child.into_any_element(),
        }
    }
}

/// The opacity of what only the new shape has, `elapsed` after the change: nothing until what travels has all but
/// landed, then in on the enter timing; with reduced motion, in at once.
pub fn fading_in(elapsed: Duration, reduced: bool) -> f32 {
    let delay = if reduced { Duration::ZERO } else { FRESH_AFTER };
    ENTER.after(delay, elapsed)
}

fn faded<E: IntoElement + Styled>(child: E, opacity: f32) -> AnyElement {
    match opacity {
        opacity if opacity < 1. => child.opacity(opacity.max(0.)).into_any_element(),
        _ => child.into_any_element(),
    }
}

/// How a piece glides from where its match stood: by how far, from what scale, about which point of it. None where it
/// stands where it stood.
pub fn piece_glide(
    was: Bounds<Pixels>,
    was_font: f32,
    was_center: bool,
    now: Bounds<Pixels>,
    font: f32,
    center: bool,
) -> Option<(Point<Pixels>, f32, Point<f32>)> {
    let scale = was_font / font;
    let center = was_center || center;
    let x = match center {
        true => was.center().x - now.center().x,
        false => was.left() - now.left(),
    };
    let y = was.center().y - now.center().y;
    if x.abs() < px(0.5) && y.abs() < px(0.5) && (scale - 1.).abs() < 0.01 {
        return None;
    }
    let origin = match center {
        true => point(0.5, 0.5),
        false => point(0., 0.5),
    };
    Some((point(x, y), scale, origin))
}

/// Bounds as a part moved by `by` and scaled by `scale` about `origin` (fractions of it) is drawn.
fn drawn(
    laid: Bounds<Pixels>,
    by: Point<Pixels>,
    scale: f32,
    origin: Point<f32>,
) -> Bounds<Pixels> {
    let about = laid.origin + by + point(laid.size.width * origin.x, laid.size.height * origin.y);
    Bounds::new(
        about + (laid.origin + by - about) * scale,
        laid.size.map(|length| length * scale),
    )
}

enum Kind {
    Piece { center: bool, font: f32 },
    Other,
    Ghost(Ghost),
}

/// A piece, or what else floats on the edge, gliding. See [`Edge::piece`].
pub struct Glider {
    state: Entity<State>,
    key: SharedString,
    kind: Kind,
    child: Option<AnyElement>,
    fading: bool,
    /// At what share of the size it is drawn its text is read at the next change ([`Glider::read_at`]).
    read: f32,
}

impl Glider {
    /// Its text is read at `share` of the size it is drawn at, as the web reads words: by the height of their line over
    /// that height in whole pixels.
    pub fn read_at(mut self, share: f32) -> Glider {
        self.read = share;
        self
    }
}

pub struct Glided {
    scale: f32,
    /// What of its move is less than a pixel, painted.
    rest: Point<Pixels>,
    origin: Point<Pixels>,
}

impl Element for Glider {
    type RequestLayoutState = ();
    type PrepaintState = Glided;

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
        let child = self.child.as_mut().expect("drawn once");
        (child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Glided {
        let now = cx.background_executor().now();
        let key = self.key.clone();
        let (by, scale, origin, stands) = self.state.update(cx, |state, _| {
            let travel = !state.reduced;
            match &self.kind {
                Kind::Ghost(copy) => {
                    let stands = Stands::Ghost(key.clone(), copy.clone(), bounds);
                    (Point::default(), 1., point(0., 0.), stands)
                }
                Kind::Other => {
                    if let Some(was) = state.change.as_ref().and_then(|shot| shot.others.get(&key))
                        && travel
                        && !was.is_empty()
                        && !bounds.is_empty()
                    {
                        let by = was.origin - bounds.origin;
                        if by.x.abs() >= px(0.5) || by.y.abs() >= px(0.5) {
                            state.glides.insert(
                                key.clone(),
                                Glide {
                                    by,
                                    scale: 1.,
                                    origin: point(0., 0.),
                                    since: now,
                                },
                            );
                        }
                    }
                    let (by, _) = glide_of(state, &key, now);
                    let stands = Stands::Other(key.clone(), bounds + by);
                    (by, 1., point(0., 0.), stands)
                }
                Kind::Piece { center, font } => {
                    if let Some(was) = state.change.as_ref().and_then(|shot| shot.pieces.get(&key))
                        && travel
                        && let Some((by, scale, origin)) =
                            piece_glide(was.shown, was.font, was.center, bounds, *font, *center)
                    {
                        state.glides.insert(
                            key.clone(),
                            Glide {
                                by,
                                scale,
                                origin,
                                since: now,
                            },
                        );
                    }
                    let origin = state.glides.get(&key).map_or(
                        match center {
                            true => point(0.5, 0.5),
                            false => point(0., 0.5),
                        },
                        |glide| glide.origin,
                    );
                    let (by, scale) = glide_of(state, &key, now);
                    let was = PieceWas {
                        shown: drawn(bounds, by, scale, origin),
                        font: font * scale * self.read,
                        center: *center,
                    };
                    (by, scale, origin, Stands::Piece(key.clone(), was))
                }
            }
        });
        (self.state).update(cx, |state, _| state.now.take(stands.clone()));
        note(&self.state, stands, window, cx);
        if by != Point::default() || scale != 1. || self.fading {
            window.request_animation_frame();
        }
        // Laid out by the whole pixels of its move, and painted by the rest, as [`super::Moved`] is.
        let (whole, rest) = Moved::whole(by, window.scale_factor());
        let about = bounds.origin
            + whole
            + point(bounds.size.width * origin.x, bounds.size.height * origin.y);
        let child = self.child.as_mut().expect("drawn once");
        window.with_element_offset(whole, |window| {
            Moved::painted(scale, rest, about, window, |window| {
                gliding(by, scale, None, || child.prepaint(window, cx))
            })
        });
        Glided {
            scale,
            rest,
            origin: about,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        glided: &mut Glided,
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = self.child.as_mut().expect("drawn once");
        Moved::painted(glided.scale, glided.rest, glided.origin, window, |window| {
            child.paint(window, cx)
        });
    }
}

/// How far `key` is drawn from where it is laid out, and at what scale, now; a glide that has landed is put away.
fn glide_of(state: &mut State, key: &SharedString, now: Instant) -> (Point<Pixels>, f32) {
    match state.glides.get(key).and_then(|glide| glide.at(now)) {
        Some(at) => at,
        None => {
            state.glides.remove(key);
            (Point::default(), 1.)
        }
    }
}

/// A surface reshaping. See [`Edge::surface`].
pub struct Surface {
    state: Entity<State>,
    key: SharedString,
    style: StyleRefinement,
    children: Vec<AnyElement>,
    opacity: f32,
}

/// The two shadows' lists as long as each other, what one lacks a clear shadow of none, as CSS interpolates them.
fn shadows_between(from: &[BoxShadow], to: &[BoxShadow], progress: f32) -> Vec<BoxShadow> {
    let none = |like: &BoxShadow| BoxShadow {
        color: transparent_black(),
        offset: Point::default(),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: like.inset,
    };
    (0..from.len().max(to.len()))
        .map(|at| {
            let (one, other) = match (from.get(at), to.get(at)) {
                (Some(one), Some(other)) => (one.clone(), other.clone()),
                (Some(one), None) => (one.clone(), none(one)),
                (None, Some(other)) => (none(other), other.clone()),
                (None, None) => unreachable!(),
            };
            BoxShadow {
                color: one.color.mix_toward(other.color, progress),
                offset: one.offset + (other.offset - one.offset) * progress,
                blur_radius: one.blur_radius + (other.blur_radius - one.blur_radius) * progress,
                spread_radius: one.spread_radius
                    + (other.spread_radius - one.spread_radius) * progress,
                inset: other.inset,
            }
        })
        .collect()
}

trait MixToward {
    fn mix_toward(self, to: Self, progress: f32) -> Self;
}

impl MixToward for gpui_kit::Hsla {
    fn mix_toward(self, to: Self, progress: f32) -> Self {
        // A clear end takes the other's colour, as `transparent` does in premultiplied interpolation.
        let (from, to) = match (self.a == 0., to.a == 0.) {
            (true, false) => (gpui_kit::Hsla { a: 0., ..to }, to),
            (false, true) => (self, gpui_kit::Hsla { a: 0., ..self }),
            _ => (self, to),
        };
        let rgb = |one: gpui_kit::Rgba, other: gpui_kit::Rgba| gpui_kit::Rgba {
            r: mix(one.r, other.r, progress),
            g: mix(one.g, other.g, progress),
            b: mix(one.b, other.b, progress),
            a: mix(one.a, other.a, progress),
        };
        rgb(from.to_rgb(), to.to_rgb()).into()
    }
}

fn mix_bounds(from: Bounds<Pixels>, to: Bounds<Pixels>, progress: f32) -> Bounds<Pixels> {
    Bounds::new(
        from.origin + (to.origin - from.origin) * progress,
        size(
            from.size.width + (to.size.width - from.size.width) * progress,
            from.size.height + (to.size.height - from.size.height) * progress,
        ),
    )
}

fn mix_corners(from: Corners<Pixels>, to: Corners<Pixels>, progress: f32) -> Corners<Pixels> {
    let one = |from: Pixels, to: Pixels| from + (to - from) * progress;
    Corners {
        top_left: one(from.top_left, to.top_left),
        top_right: one(from.top_right, to.top_right),
        bottom_right: one(from.bottom_right, to.bottom_right),
        bottom_left: one(from.bottom_left, to.bottom_left),
    }
}

pub struct Shaped {
    style: Style,
}

impl Element for Surface {
    type RequestLayoutState = Shaped;
    type PrepaintState = Bounds<Pixels>;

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
    ) -> (LayoutId, Shaped) {
        let mut style = Style::default();
        style.refine(&self.style);
        if self.opacity < 1. {
            style.opacity = Some(style.opacity.unwrap_or(1.) * self.opacity.max(0.));
        }
        let children = self
            .children
            .iter_mut()
            .map(|child| child.request_layout(window, cx))
            .collect::<Vec<_>>();
        let layout = window.request_layout(style.clone(), children, cx);
        (layout, Shaped { style })
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        shaped: &mut Shaped,
        window: &mut Window,
        cx: &mut App,
    ) -> Bounds<Pixels> {
        let now = cx.background_executor().now();
        let radii = shaped.style.corner_radii.to_pixels(window.rem_size());
        let shadows = shaped.style.box_shadow.clone();
        let key = self.key.clone();
        let (box_, radii, shadows, going) = self.state.update(cx, |state, _| {
            if let Some(was) = state
                .change
                .as_ref()
                .and_then(|shot| shot.surfaces.get(&key))
                && !state.reduced
            {
                state.reshapes.insert(
                    key.clone(),
                    Reshape {
                        from: was.clone(),
                        since: now,
                    },
                );
            }
            let at = state.reshapes.get(&key).and_then(|reshape| {
                let elapsed = now.saturating_duration_since(reshape.since);
                (!MOVE.done(elapsed)).then(|| {
                    let progress = MOVE.progress(elapsed);
                    (
                        mix_bounds(reshape.from.shown, bounds, progress),
                        mix_corners(reshape.from.radii, radii, progress),
                        shadows_between(&reshape.from.shadows, &shadows, progress),
                    )
                })
            });
            let going = at.is_some();
            if !going {
                state.reshapes.remove(&key);
            }
            let (box_, radii, shadows) = at.unwrap_or((bounds, radii, shadows.clone()));
            (box_, radii, shadows, going)
        });
        let was = SurfaceWas {
            shown: box_,
            radii,
            shadows: shadows.clone(),
        };
        let stands = Stands::Surface(self.key.clone(), was);
        (self.state).update(cx, |state, _| state.now.take(stands.clone()));
        note(&self.state, stands, window, cx);
        if going || self.opacity < 1. {
            window.request_animation_frame();
        }
        shaped.style.corner_radii = radii.map(|radius| AbsoluteLength::Pixels(*radius));
        shaped.style.box_shadow = shadows;
        for child in &mut self.children {
            child.prepaint(window, cx);
        }
        box_
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        shaped: &mut Shaped,
        box_: &mut Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let children = &mut self.children;
        shaped.style.paint(*box_, window, cx, |window, cx| {
            for child in children {
                child.paint(window, cx);
            }
        });
    }
}

impl ParentElement for Surface {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Surface {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What holds the edge. See [`Edge::scope`].
pub struct Scope {
    state: Entity<State>,
    child: AnyElement,
}

impl Element for Scope {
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

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
        let now = cx.background_executor().now();
        let going = self.state.update(cx, |state, _| {
            if let Some(shot) = state.change.take() {
                // What only the shape before had goes from its still copy, what moved on hidden in it.
                let here: HashSet<SharedString> = state
                    .now
                    .pieces
                    .keys()
                    .cloned()
                    .chain(state.now.surfaces.keys().cloned())
                    .collect();
                state.fading_out = shot
                    .ghosts
                    .into_iter()
                    .map(|(_, copy, at)| (copy, at, here.clone(), now))
                    .collect();
            }
            state
                .fading_out
                .retain(|(_, _, _, since)| !EXIT.done(now.saturating_duration_since(*since)));
            let fading = !state.fading_in.borrow().is_empty();
            let going = state
                .fading_out
                .iter()
                .map(|(copy, at, here, since)| {
                    let opacity = 1. - EXIT.progress(now.saturating_duration_since(*since));
                    (copy.clone(), *at, here.clone(), opacity)
                })
                .collect::<Vec<_>>();
            (going, fading)
        });
        let (going, fading) = going;
        if !going.is_empty() || fading {
            window.request_animation_frame();
        }
        for (copy, at, here, opacity) in going {
            let still = div()
                .w(at.size.width)
                .h(at.size.height)
                .child(Unsaid::new(copy(&here, window, cx)));
            let transform = Transform {
                opacity,
                ..Transform::NONE
            };
            let mut copy = moved(still, transform).into_any_element();
            copy.layout_as_root(at.size.map(AvailableSpace::Definite), window, cx);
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
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{
        AppContext as _, Context, Entity, Render, TestAppContext, TestDispatcher,
        VisualTestContext, canvas, size,
    };

    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn glides_words_by_their_left_and_middle_at_their_old_size_and_marks_by_their_centres() {
        // "Merging" in the pill, then in the card.
        let (by, scale, origin) = piece_glide(
            rect(156., 64., 50., 18.),
            11.5,
            false,
            rect(10., 8., 56., 18.),
            12.5,
            false,
        )
        .unwrap();
        assert_eq!((by, origin), (point(px(146.), px(56.)), point(0., 0.5)));
        assert!((scale - 11.5 / 12.5).abs() < 1e-6);
        // Its mark, by centres.
        let (by, _, origin) = piece_glide(
            rect(216., 66., 11., 14.),
            11.5,
            true,
            rect(12., 38., 14., 18.),
            12.5,
            false,
        )
        .unwrap();
        assert_eq!((by, origin), (point(px(202.5), px(26.)), point(0.5, 0.5)));
        // One that stands where it stood stays still.
        assert_eq!(
            piece_glide(
                rect(10., 8., 56., 18.),
                12.5,
                false,
                rect(10.2, 8., 56., 18.),
                12.5,
                false
            ),
            None
        );
    }

    #[test]
    fn reshapes_a_shadow_from_none() {
        let shadow = BoxShadow {
            color: gpui_kit::black(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(2.),
            spread_radius: px(0.),
            inset: false,
        };
        let half = shadows_between(&[], std::slice::from_ref(&shadow), 0.5);
        assert_eq!(half.len(), 1);
        assert_eq!((half[0].offset.y, half[0].blur_radius), (px(0.5), px(1.)));
        assert!((half[0].color.a - 0.5).abs() < 1e-3);
    }

    type Seen = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

    struct Composer {
        open: bool,
        seen: Seen,
        ghosts: Seen,
    }

    fn noted(seen: &Seen, key: &'static str) -> impl IntoElement + Styled {
        let seen = seen.clone();
        div().size_full().child(
            canvas(
                move |bounds, _, _| seen.borrow_mut().insert(key, bounds),
                |_, _, _, _| {},
            )
            .size_full(),
        )
    }

    impl Render for Composer {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let shape = if self.open { "card" } else { "pill" };
            let edge = edge_morph("edge", shape, window, cx);
            self.seen.borrow_mut().clear();
            let ghosts = self.ghosts.clone();
            let shown = if self.open {
                div()
                    .relative()
                    .w(px(600.))
                    .h(px(54.))
                    .child(
                        div()
                            .absolute()
                            .left(px(10.))
                            .top(px(8.))
                            .w(px(56.))
                            .h(px(18.))
                            .child(edge.piece("name", false, px(12.5), noted(&self.seen, "name"))),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(86.))
                            .top(px(38.))
                            .w(px(300.))
                            .h(px(18.))
                            .child(edge.fresh("title", noted(&self.seen, "title"))),
                    )
            } else {
                div().relative().w(px(600.)).h(px(54.)).child(
                    div()
                        .absolute()
                        .left(px(146.))
                        .top(px(30.))
                        .w(px(200.))
                        .h(px(26.))
                        .child(
                            edge.ghost(
                                "pill",
                                move |here, _, _| {
                                    assert!(
                                        here.contains("name"),
                                        "what moved on is hidden in the copy"
                                    );
                                    let ghosts = ghosts.clone();
                                    canvas(
                                        move |bounds, _, _| {
                                            ghosts.borrow_mut().insert("pill", bounds)
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .size_full()
                                    .into_any_element()
                                },
                                div().size_full().child(
                                    div()
                                        .absolute()
                                        .left(px(10.))
                                        .top(px(4.))
                                        .w(px(50.))
                                        .h(px(18.))
                                        .child(edge.piece(
                                            "name",
                                            false,
                                            px(11.5),
                                            noted(&self.seen, "name"),
                                        )),
                                ),
                            ),
                        ),
                )
            };
            edge.scope(shown)
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn composer() -> (Entity<Composer>, &'static mut VisualTestContext, Seen, Seen) {
        let app = Box::leak(Box::new(TestAppContext::build(
            TestDispatcher::new(0),
            None,
        )));
        let (seen, ghosts): (Seen, Seen) = (Rc::default(), Rc::default());
        let (view, cx) = app.add_window_view(|_, _| Composer {
            open: false,
            seen: seen.clone(),
            ghosts: ghosts.clone(),
        });
        cx.simulate_resize(size(px(800.), px(600.)));
        frame(cx);
        (view, cx, seen, ghosts)
    }

    #[test]
    fn glides_each_piece_from_where_it_stood_fades_in_what_is_new_late_and_out_what_went() {
        let (view, cx, seen, ghosts) = composer();
        let pill = seen.borrow()["name"];
        cx.update(|_, cx| view.update(cx, |it, _| it.open = true));
        frame(cx);
        // Drawn where it stood, by its left edge.
        let name = seen.borrow()["name"];
        assert!(
            (name.left() - pill.left()).abs() < px(0.01),
            "{name:?} against {pill:?}"
        );
        // What only the pill had fades from its copy, where it stood.
        assert_eq!(
            ghosts.borrow().get("pill").map(|it| it.origin),
            Some(point(px(146.), px(30.)))
        );
        cx.executor().advance_clock(Duration::from_millis(500));
        frame(cx);
        assert_eq!(seen.borrow()["name"].origin, point(px(10.), px(8.)));
        ghosts.borrow_mut().clear();
        frame(cx);
        assert!(ghosts.borrow().is_empty());
    }

    #[test]
    fn fades_in_what_only_the_card_has_once_what_travels_has_all_but_landed() {
        let at = |ms: u64, reduced: bool| fading_in(Duration::from_millis(ms), reduced);
        assert_eq!((at(0, false), at(150, false)), (0., 0.));
        assert!(at(260, false) > 0. && at(260, false) < 1.);
        assert_eq!(at(360, false), 1.);
        // With reduced motion, at once.
        assert!(at(100, true) > 0.);
        assert_eq!(at(200, true), 1.);
    }

    /// A chip on an edge of a place's own, over one that opens on an edge of its own inside it.
    struct Floats {
        open: bool,
        seen: Seen,
    }

    #[derive(gpui_kit::IntoElement)]
    struct Pill(bool, Seen);

    impl gpui_kit::RenderOnce for Pill {
        fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
            let edge = edge_morph("pill", if self.0 { "card" } else { "pill" }, window, cx);
            assert!(edge_around(cx).is_some());
            edge.scope(
                div()
                    .w(px(100.))
                    .h(px(if self.0 { 90. } else { 30. }))
                    .child(noted(&self.1, "pill")),
            )
        }
    }

    impl Render for Floats {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let edge = edge_held("floats", window, cx);
            let chip = div()
                .w(px(100.))
                .h(px(30.))
                .child(noted(&self.seen, "chip"));
            edge.scope(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .child(edge.held("chip", chip))
                    .child(edge.held("pill", Pill(self.open, self.seen.clone()))),
            )
        }
    }

    #[test]
    fn what_else_floats_there_glides_as_one_of_them_opens_and_that_one_does_not() {
        let app = Box::leak(Box::new(TestAppContext::build(
            TestDispatcher::new(0),
            None,
        )));
        let seen: Seen = Rc::default();
        let (view, cx) = app.add_window_view(|_, _| Floats {
            open: false,
            seen: seen.clone(),
        });
        cx.simulate_resize(size(px(800.), px(600.)));
        frame(cx);
        let top = |key: &'static str| seen.borrow()[key].top();
        assert_eq!((top("chip"), top("pill")), (px(540.), px(570.)));
        cx.update(|_, cx| view.update(cx, |it, _| it.open = true));
        frame(cx);
        assert_eq!((top("chip"), top("pill")), (px(540.), px(510.)));
        cx.executor().advance_clock(Duration::from_millis(100));
        frame(cx);
        assert!(top("chip") < px(540.) && top("chip") > px(480.));
        cx.executor().advance_clock(Duration::from_millis(500));
        frame(cx);
        assert_eq!((top("chip"), top("pill")), (px(480.), px(510.)));
    }

    /// What stands on an edge in a part that is copied is in the shot of the frame: a change glides it from there.
    #[test]
    fn what_stands_in_a_part_copied_is_in_the_shot() {
        struct Pill(Option<Entity<State>>, Entity<f32>);
        impl Render for Pill {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let edge = edge_morph("edge", "pill", window, cx);
                self.0 = Some(edge.state.clone());
                let wide = self.1.clone();
                let part = gpui_kit::kept("part", (), move |_, cx| {
                    let wide = *wide.read(cx);
                    let box_ = || div().h(px(20.)).w(px(wide));
                    let copy = |_: &HashSet<SharedString>, _: &mut Window, _: &mut App| {
                        div().into_any_element()
                    };
                    div().child(edge.other("other", box_())).child(edge.ghost(
                        "ghost",
                        copy,
                        box_(),
                    ))
                });
                div().child(part)
            }
        }
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        app.update(|cx| {
            gpui_kit::base::init(cx);
            crate::Theme::set(crate::Appearance::Light, cx);
        });
        struct Around(Entity<Pill>);
        impl Render for Around {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().child(self.0.clone().kept())
            }
        }
        let (around, cx) = app.add_window_view(|_, cx| {
            let wide = cx.new(|_| 100.);
            Around(cx.new(|_| Pill(None, wide)))
        });
        let pill = around.read_with(cx, |around, _| around.0.clone());
        for at in 0..5 {
            // Drawn around the part copied; and then the part alone in the edge copied.
            match at < 3 {
                true => pill.update(cx, |_, cx| cx.notify()),
                false => {
                    let wide = pill.read_with(cx, |pill, _| pill.1.clone());
                    wide.update(cx, |wide, cx| {
                        *wide += 10.;
                        cx.notify();
                    });
                }
            }
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let state = pill.read_with(cx, |pill, _| pill.0.clone().expect("drawn"));
            let shot = state.read_with(cx, |state, _| {
                (state.now.others.len(), state.now.ghosts.len())
            });
            assert_eq!(shot, (1, 1));
        }
    }
    /// An edge asked for twice in one frame, as a part laid out alone and then with what holds it, changes shape once.
    #[test]
    fn an_edge_asked_for_twice_in_a_frame_still_glides() {
        struct Twice(&'static str, Option<Entity<State>>);
        impl Render for Twice {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let _ = edge_morph("edge", self.0, window, cx);
                let edge = edge_morph("edge", self.0, window, cx);
                self.1 = Some(edge.state.clone());
                let left = if self.0 == "card" { px(200.) } else { px(0.) };
                div()
                    .pl(left)
                    .child(edge.other("other", div().size(px(20.))))
            }
        }
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        app.update(|cx| {
            gpui_kit::base::init(cx);
            crate::Theme::set(crate::Appearance::Light, cx);
        });
        let (view, cx) = app.add_window_view(|_, _| Twice("pill", None));
        view.update(cx, |it, cx| {
            it.0 = "card";
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let state = view.read_with(cx, |it, _| it.1.clone().expect("drawn"));
        assert!(state.read_with(cx, |state, _| state.glides.contains_key("other")));
    }
}
