//! `-webkit-line-clamp` over a box of blocks, a claim written in paragraphs: Chromium counts the lines of every block
//! inside, and ends the last it keeps in "…" wherever there is more, in that block or in one after it.
//!
//! The box is as tall as its own lines say ([`gpui_kit::Styled::max_h`]); what is here is which line ends in "…".

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

use super::inline::InlineLayout;

/// How many lines are left to keep, and the block whose lines were the last kept.
struct Left {
    lines: usize,
    last: Option<InlineLayout>,
}

thread_local! {
    /// The clamps around what is being laid out or placed, the innermost last.
    static WITHIN: RefCell<Vec<Rc<RefCell<Left>>>> = const { RefCell::new(Vec::new()) };
}

/// `child`'s blocks, their lines clamped together to the first `lines`.
pub fn clamped(lines: usize, child: impl IntoElement) -> AnyElement {
    Clamped {
        lines,
        child: child.into_any_element(),
    }
    .into_any_element()
}

/// Whether a clamp counts the lines of what is laid out now.
pub(crate) fn counts() -> bool {
    WITHIN.with_borrow(|within| !within.is_empty())
}

/// A block of words has its place: its lines are counted, those past the clamp are cut, and the last kept ends in
/// "…" where anything follows it. Blocks have their places in the order they are read.
pub(crate) fn placed(block: &InlineLayout, window: &Window) {
    let Some(left) = WITHIN.with_borrow(|within| within.last().cloned()) else {
        return;
    };
    let count = block.line_count();
    if count == 0 {
        return;
    }
    let mut left = left.borrow_mut();
    if left.lines == 0 {
        if let Some(last) = left.last.take() {
            last.cut(last.line_count(), window);
        }
        return;
    }
    if count > left.lines {
        block.cut(left.lines, window);
        (left.lines, left.last) = (0, None);
    } else {
        left.lines -= count;
        left.last = Some(block.clone());
    }
}

struct Clamped {
    lines: usize,
    child: AnyElement,
}

impl Clamped {
    fn within<R>(&mut self, f: impl FnOnce(&mut AnyElement) -> R) -> R {
        let left = Left {
            lines: self.lines,
            last: None,
        };
        WITHIN.with_borrow_mut(|within| within.push(Rc::new(RefCell::new(left))));
        let done = f(&mut self.child);
        WITHIN.with_borrow_mut(|within| within.pop());
        done
    }
}

impl Element for Clamped {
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
        (self.within(|child| child.request_layout(window, cx)), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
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
        self.within(|child| child.prepaint(window, cx));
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
/// Out of every part being drawn, after a panic in one ([`crate::panicked`]).
pub(crate) fn forget() {
    WITHIN.take();
}
