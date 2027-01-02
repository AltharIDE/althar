//! What moves for ever, by the scene alone: painted once as it rests, and written where it has moved to right before
//! each frame shows ([`Window::paint_looped`]). Nothing round it is laid out or painted again, as Chromium's compositor
//! moves an element whose animation touches only its `transform` and `opacity`. What the scene can't move so (a path, a
//! box turned) says so once, and is then drawn anew for each frame as any other motion is ([`super::loops::ask`]).

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, LoopMotion, LoopPose, Pixels, Point, Style, Window, point, relative,
};

use super::picture::Picture;

/// Whether the scene moves it: until it says it can't.
#[derive(Clone, Debug)]
pub struct ByScene(Rc<Cell<bool>>);

impl PartialEq for ByScene {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl ByScene {
    /// The loop `id`'s; `None` where the scene moves nothing: while the gallery holds or samples loops, with less motion,
    /// or once the scene said it can't.
    pub fn of(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Option<Self> {
        if super::loops::held() || super::loops::sampled() || cx.reduce_motion() {
            return None;
        }
        let kept = window.use_keyed_state((id.into(), "by-scene"), cx, |_, _| {
            ByScene(Rc::new(Cell::new(true)))
        });
        let kept = kept.read(cx).clone();
        kept.0.get().then_some(kept)
    }

    /// What moves once and ends, which with less motion only fades: moved by the scene but where the gallery draws each
    /// frame itself.
    pub(crate) fn once() -> Self {
        ByScene(Rc::new(Cell::new(true)))
    }

    pub(crate) fn moves(&self) -> bool {
        self.0.get() && moves_what_ends()
    }

    /// The scene said it can't move it: it is drawn anew for each frame from the next on.
    pub(crate) fn cant(&self, window: &mut Window) {
        self.0.set(false);
        window.request_animation_frame();
    }
}

/// Whether the scene moves what moves once: not where the gallery holds motion, or draws each frame of it itself.
pub(crate) fn moves_what_ends() -> bool {
    !super::loops::held() && !super::loops::sampled() && !super::loops::each_is_drawn()
}

/// How the scene moves a loop. Clones are the same.
#[derive(Clone)]
pub struct Moving {
    motion: LoopMotion,
    by: ByScene,
}

impl Moving {
    /// The loop `id`'s, `pose` giving it at each share of a round, a round taking `round` from when it was first drawn,
    /// as [`super::loops::phase`] counts it; `None` where the scene doesn't move it ([`ByScene::of`]).
    pub fn of(
        id: impl Into<ElementId>,
        round: Duration,
        pose: impl Fn(f32) -> LoopPose + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        let id = id.into();
        let first = super::loops::first(id.clone(), window, cx);
        Self::since(id, first, round, pose, window, cx)
    }

    /// One whose first round starts at `first`, still until then.
    pub fn since(
        id: impl Into<ElementId>,
        first: Instant,
        round: Duration,
        pose: impl Fn(f32) -> LoopPose + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        let by = ByScene::of(id, window, cx)?;
        let motion = LoopMotion::new(round, first, pose).every(super::loops::pace(window));
        Some(Self { motion, by })
    }

    /// What moves once and rests: `pose` gives it at each share of `length`, from `first`. It is written each time the
    /// display shows a frame, or 20 times a second where the processor draws them. Whoever draws it draws it again, at
    /// rest and without this, once `length` is over and before as long again is.
    pub fn once(
        by: &ByScene,
        first: Instant,
        length: Duration,
        pose: impl Fn(f32) -> LoopPose + 'static,
        window: &Window,
    ) -> Self {
        let motion = LoopMotion::new(length * 2, first, move |share| pose((share * 2.).min(1.)));
        let every = match super::loops::software(window) {
            true => Duration::from_millis(50),
            false => Duration::ZERO,
        };
        Self {
            motion: motion.every(every),
            by: by.clone(),
        }
    }

    /// A frame at most `every` so long.
    pub(super) fn every(self, every: Duration) -> Self {
        Self {
            motion: self.motion.every(every),
            ..self
        }
    }

    /// Not drawn until the scene moves it.
    pub(super) fn hidden_at_rest(self) -> Self {
        Self {
            motion: self.motion.hidden_at_rest(),
            ..self
        }
    }

    /// Paints what fills `bounds`, moved so about `origin`, and whether the scene can: where not, it is drawn anew for each
    /// frame from then on.
    pub(super) fn paint(
        &self,
        bounds: Bounds<Pixels>,
        origin: Point<Pixels>,
        window: &mut Window,
        paint: impl FnOnce(&mut Window),
    ) -> bool {
        let moves = window.paint_looped(&self.motion, bounds, origin, paint);
        if !moves {
            self.by.0.set(false);
            let view = window.current_view();
            crate::observe::on_endless_frame(window, move |_, cx| cx.notify(view));
        }
        moves
    }

    /// `child`, moved so about its middle, or [`MovedByScene::origin`].
    pub fn draw(self, child: impl IntoElement) -> MovedByScene {
        MovedByScene::new(child, self.motion, self.by)
    }
}

/// Words whose inks ease in once, each from another to its own, coloured by the scene as they were painted. Kept by who draws
/// them for as long as that takes.
#[derive(Clone)]
pub struct Inking {
    motion: LoopMotion,
    by: ByScene,
}

impl Inking {
    /// `ink` gives the ink of a letter by its own, at each share of `length` from `since`.
    pub fn new(
        length: Duration,
        since: Instant,
        ink: impl Fn(Hsla, f32) -> Hsla + 'static,
    ) -> Self {
        Self {
            motion: LoopMotion::once(length, since, |_| LoopPose::default()).inked(ink),
            by: ByScene::once(),
        }
    }

    /// Whether the scene does it: else they are drawn anew for each frame, in the ink each has by then.
    pub fn moves(&self) -> bool {
        self.by.moves() && !self.motion.is_settled()
    }

    pub fn draw(&self, words: impl IntoElement) -> MovedByScene {
        MovedByScene::new(words, self.motion.clone(), self.by.clone())
    }
}

/// Pictures shown one after another for ever, each for its share of the round: what can't be had by moving one, as an
/// arc that goes round a square's edge. All are drawn once, and the scene shows the one whose turn it is.
pub struct Flipped {
    pictures: Vec<Picture>,
    round: Duration,
    first: Instant,
    every: Duration,
}

impl Flipped {
    pub fn new(
        id: impl Into<ElementId>,
        pictures: Vec<Picture>,
        round: Duration,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        Self {
            pictures,
            round,
            first: super::loops::first(id, window, cx),
            every: super::loops::pace(window),
        }
    }
}

impl Element for Flipped {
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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, None, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        true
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
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let count = self.pictures.len();
        for (at, picture) in self.pictures.iter().enumerate() {
            let motion = LoopMotion::new(self.round, self.first, move |share| LoopPose {
                opacity: match (share * count as f32) as usize % count == at {
                    true => 1.,
                    false => 0.,
                },
                ..LoopPose::default()
            });
            let motion = motion.every(self.every);
            // Before the scene moves it, or where it can't, the first alone shows.
            let motion = match at {
                0 => motion,
                _ => motion.hidden_at_rest(),
            };
            window.paint_looped(&motion, bounds, bounds.center(), |window| {
                picture.draw(bounds, window, cx)
            });
        }
    }
}

/// `child`, laid out where it rests and moved by `motion` about `origin`, a share of its box.
pub struct MovedByScene {
    child: AnyElement,
    motion: LoopMotion,
    origin: Point<f32>,
    by: ByScene,
}

impl MovedByScene {
    /// About its middle.
    pub fn new(child: impl IntoElement, motion: LoopMotion, by: ByScene) -> Self {
        Self {
            child: child.into_any_element(),
            motion,
            origin: point(0.5, 0.5),
            by,
        }
    }

    /// Where it is scaled and turned about (CSS's `transform-origin` in percentages).
    pub fn origin(mut self, origin: Point<f32>) -> Self {
        self.origin = origin;
        self
    }

    fn origin_in(&self, bounds: Bounds<Pixels>) -> Point<Pixels> {
        bounds.origin
            + point(
                bounds.size.width * self.origin.x,
                bounds.size.height * self.origin.y,
            )
    }
}

impl Element for MovedByScene {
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
        let origin = self.origin_in(bounds);
        let child = &mut self.child;
        if self.motion.is_once() {
            window.prepaint_moving(&self.motion, bounds, origin, |window| {
                child.prepaint(window, cx);
            });
        } else {
            child.prepaint(window, cx);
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
        let origin = self.origin_in(bounds);
        let child = &mut self.child;
        if self.motion.is_once() {
            let paint = |window: &mut Window| child.paint(window, cx);
            if !window.paint_moving(&self.motion, bounds, origin, paint) {
                self.by.cant(window);
            }
            return;
        }
        let (motion, by) = (self.motion.clone(), self.by.clone());
        Moving { motion, by }.paint(bounds, origin, window, |window| child.paint(window, cx));
    }
}
