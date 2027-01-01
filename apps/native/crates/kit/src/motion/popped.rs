//! An overlay the scene pops: painted once, whole, and moved and faded to where it is right before each frame shows, as a
//! browser's compositor runs `@keyframes pop`. Neither it nor the page it is on is drawn again until it ends
//! ([`Window::paint_moving`]). Pressed on its way it is drawn anew from there, for what hears that to find each thing where
//! it shows.

use std::time::Instant;

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, LoopMotion, LoopPose, Pixels, Point, Window, point,
};

use crate::foundations::ByScene;

/// How the scene pops an overlay, one way. Clones are the same.
#[derive(Clone, Debug, PartialEq)]
pub struct Popping {
    motion: LoopMotion,
    /// The same, of what only fades: a dialog's scrim.
    fades: LoopMotion,
    by: ByScene,
}

impl Popping {
    /// Open, or shutting, since then, from `scale` and `off` its place, or back to that.
    pub(super) fn new(open: bool, since: Instant, scale: f32, off: f32, by: ByScene) -> Popping {
        let lasts = if open { tokens::ENTER } else { tokens::EXIT };
        let openness = move |passed: f32| {
            let eased = tokens::EASE_OUT.sample(passed);
            if open { eased } else { 1. - eased }
        };
        let grows = move |passed: f32| {
            let openness = openness(passed);
            let scale = scale + (1. - scale) * openness;
            LoopPose {
                scale: point(scale, scale),
                shift: point(0., off * (1. - openness) * scale),
                opacity: openness,
                ..LoopPose::default()
            }
        };
        let fades = move |passed: f32| LoopPose {
            opacity: openness(passed),
            ..LoopPose::default()
        };
        Popping {
            motion: LoopMotion::once(lasts, since, grows),
            fades: LoopMotion::once(lasts, since, fades),
            by,
        }
    }

    pub(super) fn motion(&self) -> &LoopMotion {
        &self.motion
    }

    pub(super) fn fading(&self) -> Popping {
        Popping {
            motion: self.fades.clone(),
            ..self.clone()
        }
    }

    /// Whether it was pressed on its way.
    pub(super) fn is_settled(&self) -> bool {
        self.motion.is_settled() || self.fades.is_settled()
    }

    /// Whether the window has shown it where it ends.
    pub(super) fn is_over(&self) -> bool {
        self.motion.has_ended()
    }

    /// Prepaints what [`Popping::paint`] is to paint in `bounds`.
    pub fn prepaint<R>(
        &self,
        bounds: Bounds<Pixels>,
        origin: Point<Pixels>,
        window: &mut Window,
        prepaint: impl FnOnce(&mut Window) -> R,
    ) -> R {
        window.prepaint_moving(&self.motion, bounds, origin, prepaint)
    }

    /// Paints what fills `bounds`, popping about `origin`.
    pub fn paint(
        &self,
        bounds: Bounds<Pixels>,
        origin: Point<Pixels>,
        window: &mut Window,
        paint: impl FnOnce(&mut Window),
    ) {
        if !window.paint_moving(&self.motion, bounds, origin, paint) {
            self.by.cant(window);
        }
    }
}

/// See [`super::Pop::draw`].
pub struct Popped {
    child: AnyElement,
    moved: Option<Popping>,
    scale: f32,
    origin: Point<f32>,
}

impl Popped {
    pub(super) fn new(
        child: impl IntoElement,
        moved: Option<Popping>,
        scale: f32,
        origin: Point<f32>,
    ) -> Popped {
        Popped {
            child: child.into_any_element(),
            moved,
            scale,
            origin,
        }
    }

    fn origin_in(&self, bounds: Bounds<Pixels>) -> Point<Pixels> {
        bounds.origin
            + point(
                bounds.size.width * self.origin.x,
                bounds.size.height * self.origin.y,
            )
    }
}

impl Element for Popped {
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
        let prepaint = |window: &mut Window| {
            child.prepaint(window, cx);
        };
        match &self.moved {
            Some(moved) => moved.prepaint(bounds, origin, window, prepaint),
            None => window.with_paint_scale(self.scale, origin, prepaint),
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
        let (child, scale) = (&mut self.child, self.scale);
        window.with_paint_corner(bounds.origin, |window| match &self.moved {
            Some(moved) => moved.paint(bounds, origin, window, |window| child.paint(window, cx)),
            None => window.with_paint_scale(scale, origin, |window| child.paint(window, cx)),
        });
    }
}
