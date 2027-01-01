//! A row a key moved to, scrolled into sight in the list that holds it, as Radix's lists do with
//! `scrollIntoView({ block: 'nearest' })` when a key (or opening) moves focus or the highlight: the least scroll that
//! shows it whole. The pointer's highlight doesn't scroll (`focus({ preventScroll: true })`).
//!
//! The list scrolls with [`Reveal::scroll`] (`.track_scroll(…)`), asks as a key moves ([`Reveal::ask`]), and draws
//! each row in [`Revealed`], which scrolls to the row that is active once it is laid out.

use std::{cell::Cell, panic::Location, rc::Rc};

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, ScrollHandle, Window, point,
};

/// What a scrolling list keeps to bring a row into sight.
#[derive(Clone, Default)]
pub struct Reveal {
    scroll: ScrollHandle,
    asked: Rc<Cell<bool>>,
    /// The row last followed.
    followed: Rc<Cell<Option<usize>>>,
}

impl Reveal {
    /// What the list scrolls with.
    pub fn scroll(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// A key, or opening, moved the active row: bring it into sight as it is next drawn.
    pub fn ask(&self) {
        self.asked.set(true);
    }

    /// Brings the active row into sight each time it is another, whatever moved it: for a list told only which it is.
    pub fn follow(&self, active: usize) {
        if self.followed.replace(Some(active)) != Some(active) {
            self.ask();
        }
    }

    /// Scrolls the list the least that shows `row`, if it was asked to.
    fn show(&self, row: Bounds<Pixels>, window: &mut Window) {
        if !self.asked.replace(false) {
            return;
        }
        let port = self.scroll.bounds();
        let offset = self.scroll.offset();
        let by = if row.top() < port.top() {
            port.top() - row.top()
        } else if row.bottom() > port.bottom() {
            // No further than shows its top, where it is taller than the list.
            -(row.bottom() - port.bottom()).min(row.top() - port.top())
        } else {
            return;
        };
        self.scroll.set_offset(point(offset.x, offset.y + by));
        window.refresh();
    }
}

/// A row of a list that scrolls, brought into sight when it is the active one and a key asked.
pub struct Revealed {
    child: AnyElement,
    active: bool,
    reveal: Reveal,
}

impl Revealed {
    pub fn new(child: impl IntoElement, active: bool, reveal: &Reveal) -> Revealed {
        Revealed {
            child: child.into_any_element(),
            active,
            reveal: reveal.clone(),
        }
    }
}

impl Element for Revealed {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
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
        if self.active {
            self.reveal.show(bounds, window);
        }
        self.child.prepaint(window, cx);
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
        self.child.paint(window, cx);
    }
}
