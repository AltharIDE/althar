use crate::{
    AnyElement, App, Bounds, Element, GlobalElementId, InspectorElementId, IntoElement, LayoutId,
    Pixels, Point, Window, point,
};

/// Scales `child` as it's painted, by `scale` about its centre, as CSS's `transform: scale()`
/// does: its layout is untouched, and what it and its descendants paint is drawn scaled, the
/// pointer tested where it's drawn. For an overlay that grows from 0.96 as it opens, or a
/// button pressed to 0.97.
pub fn scaled(child: impl IntoElement, scale: f32) -> Scaled {
    Scaled {
        child: child.into_any_element(),
        scale,
        origin: point(0.5, 0.5),
        zoom: false,
    }
}

/// An element whose child is painted scaled about a point. See [`scaled`].
pub struct Scaled {
    child: AnyElement,
    scale: f32,
    origin: Point<f32>,
    zoom: bool,
}

impl Scaled {
    /// Where the scale is about, as fractions of the element's width and height (CSS's
    /// `transform-origin` in percentages): (0.5, 0.5), its centre, unless set.
    pub fn origin(mut self, origin: Point<f32>) -> Self {
        self.origin = origin;
        self
    }

    /// As CSS's `zoom` draws it rather than `transform`: [`Window::with_paint_zoom`]. Its layout is still its own, for
    /// what holds it to give it the room.
    pub fn zoom(mut self) -> Self {
        self.zoom = true;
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

impl Element for Scaled {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<crate::ElementId> {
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
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // The child's hitboxes remember the scale, so the pointer is tested where it's drawn.
        let origin = self.origin_in(bounds);
        window.with_paint_scale(self.scale, origin, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let origin = self.origin_in(bounds);
        if self.zoom {
            return window
                .with_paint_zoom(self.scale, origin, |window| self.child.paint(window, cx));
        }
        window.with_paint_corner(bounds.origin, |window| {
            window.with_paint_scale(self.scale, origin, |window| self.child.paint(window, cx))
        });
    }
}
