//! Whether a part is on screen (`useOnScreen`), for clocks that should run only while someone can see them. The web
//! asks an `IntersectionObserver`; here a part wrapped in [`OnScreen::watch`] notes, as it is drawn, how much of it
//! shows within the clip it is drawn in (its scrollers' and the window's), and [`on_screen`] reads that the next
//! frame. A part not drawn is not on screen: one whose place stops drawing it is read as off.

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, Entity, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Window,
};

/// Whether `bounds` shows within `clip`: any of it at `threshold` 0, or at least that share of its area.
pub fn shows(bounds: Bounds<Pixels>, clip: Bounds<Pixels>, threshold: f32) -> bool {
    let seen = bounds.intersect(&clip);
    let area =
        |bounds: Bounds<Pixels>| f32::from(bounds.size.width) * f32::from(bounds.size.height);
    let (whole, part) = (area(bounds), area(seen));
    if seen.size.width <= Pixels::ZERO || seen.size.height <= Pixels::ZERO {
        // An edge that only touches, as an observer counts a part of no size where it is in view.
        return whole == 0. && clip.contains(&bounds.origin) && threshold == 0.;
    }
    match threshold {
        0. => true,
        _ => part / whole >= threshold,
    }
}

/// What a watched part noted when it was last drawn.
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    shows: bool,
}

/// Whether a part shows, as it was last drawn, and the way to watch it.
#[derive(Clone)]
pub struct OnScreen {
    seen: Entity<Seen>,
    /// Whether it showed when it was last drawn. False until it is.
    pub shows: bool,
}

/// Whether the part watched as `id` in the place that draws it showed when it was last drawn.
pub fn on_screen(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> OnScreen {
    let seen = window.use_keyed_state(id.into(), cx, |_, _| Seen::default());
    let shows = seen.read(cx).shows;
    OnScreen { seen, shows }
}

impl OnScreen {
    /// `child`, noting as it is drawn whether `threshold` of it shows. Where that changes, the window is drawn again.
    pub fn watch(&self, threshold: f32, child: impl IntoElement) -> Watched {
        Watched {
            seen: self.seen.clone(),
            threshold,
            child: child.into_any_element(),
        }
    }
}

pub struct Watched {
    seen: Entity<Seen>,
    threshold: f32,
    child: AnyElement,
}

impl Element for Watched {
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
        window.stands_here();
        let now = shows(bounds, window.shown_mask().bounds, self.threshold);
        if self.seen.read(cx).shows != now {
            self.seen.update(cx, |seen, _| seen.shows = now);
            window.refresh();
        }
        self.child.prepaint(window, cx);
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
    use gpui_kit::{point, px, size};

    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn counts_a_part_on_screen_by_how_much_of_it_shows() {
        let window = rect(0., 0., 800., 600.);
        assert!(shows(rect(10., 10., 50., 50.), window, 0.));
        assert!(shows(rect(-40., 590., 50., 50.), window, 0.));
        assert!(!shows(rect(-40., 590., 50., 50.), window, 0.5));
        assert!(shows(rect(0., 580., 50., 40.), window, 0.5));
        assert!(!shows(rect(0., 700., 50., 50.), window, 0.));
    }
}
