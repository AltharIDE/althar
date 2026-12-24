//! What is drawn over what comes after it, as `z-index` draws it: read, and reached by Tab, in its own place.

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

/// `child`, laid out as it is, and seen and pressed before the rest of what it stands in.
pub struct InFront(i32, AnyElement);

impl InFront {
    pub fn new(child: impl IntoElement) -> InFront {
        InFront::at(2, child)
    }

    /// At a level of its own, as over a bar at `Z_FLOAT`.
    pub fn at(level: i32, child: impl IntoElement) -> InFront {
        InFront(level, child.into_any_element())
    }
}

impl Element for InFront {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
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
        window.with_stacking(self.0, |window| self.1.prepaint(window, cx));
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
        window.with_stacking(self.0, |window| self.1.paint(window, cx));
    }
}
