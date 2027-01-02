//! What an element with `writing-mode: vertical-rl` holds: laid out as it would be across the page, its lines one
//! under another, and drawn turned a quarter clockwise, so its lines read down the page and follow each other
//! right to left. That is how Chromium draws a vertical line of Latin: the line box it would set across, turned
//! about its corner (`LineRelativeRect::ComputeRelativeToPhysicalTransform`), its letters on their side, the
//! half of its leading rounded down to the right of them and their baseline their ascent in whole pixels from
//! there (`TextFragmentPainter::Paint`).
//!
//! The element's own box stays as it is, its padding and border where CSS says them: only what it holds is turned.
//! Its lines break at the element's height where that is set in px, and nowhere otherwise: its content is then as
//! long as its longest line, which is CSS's size for it where nothing above gives it a height.
//!
//! Every letter is turned, as `text-orientation: sideways` turns them: `mixed`, CSS's initial, stands a CJK
//! letter upright, which nothing the kit sets needs. What is turned hears no pointer, since GPUI's hitboxes aren't
//! turned with what is painted (vendor patch 0016), and a part observed inside it says the box it was laid out in.
//!
//! And an element turned by quarters about a point of its own box, as `transform: rotate(90deg)` turns a chevron
//! ([`Rotated`]): its box and all it holds, laid out as if it weren't.

use std::f32::consts::FRAC_PI_2;

use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Point, Size, Style, Window, point, px,
    radians, size,
};

/// `child` turned a quarter clockwise; `inline` is how long its lines are, down the page, where its element's
/// height says.
pub(super) struct Turned {
    child: AnyElement,
    inline: Option<Pixels>,
}

impl Turned {
    pub(super) fn new(child: impl IntoElement, inline: Option<f32>) -> Turned {
        Turned {
            child: child.into_any_element(),
            inline: inline.map(px),
        }
    }
}

/// `child` drawn turned `turns` quarters clockwise about `origin`, a point of its box in shares of its width and
/// height, as `transform: rotate(90deg)` draws it about its `transform-origin`: laid out where it is, unturned, so
/// nothing around it moves. Two quarters are `rotate(180deg)`, three `rotate(-90deg)`. Between quarters, as a chevron
/// turns, its icons and letters are drawn at the angle itself, and its boxes at the nearest quarter: GPUI draws no
/// box at another.
///
/// It turns about a point of the box as it is painted, its edges at whole pixels of the screen, so a square turned
/// about its middle covers the pixels it covered. Its hitboxes stay where it is laid out (vendor patch 0016),
/// which is where a square turned about its middle is drawn: a chevron hears the pointer over itself.
pub(super) struct Rotated {
    child: AnyElement,
    turns: f32,
    origin: Point<f32>,
}

impl Rotated {
    pub(super) fn new(child: AnyElement, turns: f32, origin: Point<f32>) -> Rotated {
        Rotated {
            child,
            turns,
            origin,
        }
    }

    /// Paints `draw` under `turns` quarter turns about `pivot`.
    fn turned(
        turns: u8,
        pivot: Point<Pixels>,
        window: &mut Window,
        draw: &mut dyn FnMut(&mut Window),
    ) {
        match turns {
            0 => draw(window),
            _ => window.with_paint_turn(pivot, |window| {
                Rotated::turned(turns - 1, pivot, window, draw)
            }),
        }
    }
}

impl Element for Rotated {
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
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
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
        let scale = window.scale_factor();
        let whole = |length: Pixels| (f32::from(length) * scale + 0.5).floor() / scale;
        let (left, top) = (whole(bounds.left()), whole(bounds.top()));
        let (right, bottom) = (whole(bounds.right()), whole(bounds.bottom()));
        let pivot = point(
            px(left + (right - left) * self.origin.x),
            px(top + (bottom - top) * self.origin.y),
        );
        let child = &mut self.child;
        let quarters = self.turns.round_ties_even();
        let rest = radians((self.turns - quarters) * FRAC_PI_2);
        let mut draw = |window: &mut Window| {
            Rotated::turned(
                quarters.rem_euclid(4.) as u8,
                pivot,
                window,
                &mut |window| child.paint(window, cx),
            );
        };
        match rest.0 == 0. {
            true => draw(window),
            false => window.with_paint_rotation(rest, pivot, draw),
        }
    }
}

/// `child` with its words and icons leaning by `lean` quarter turns about `origin`, a point of its box in shares of its
/// width and height, as `transform: skewX(-6deg)` leans a name not given yet: laid out where it is, upright.
pub(super) struct Leaning {
    child: AnyElement,
    lean: f32,
    origin: Point<f32>,
}

impl Leaning {
    pub(super) fn new(child: AnyElement, lean: f32, origin: Point<f32>) -> Leaning {
        Leaning {
            child,
            lean,
            origin,
        }
    }
}

impl Element for Leaning {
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
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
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
        let pivot = point(
            bounds.left() + bounds.size.width * self.origin.x,
            bounds.top() + bounds.size.height * self.origin.y,
        );
        let child = &mut self.child;
        window.with_paint_skew(radians(self.lean * FRAC_PI_2), pivot, |window| {
            child.paint(window, cx)
        });
    }
}

impl Element for Turned {
    /// The size it is laid out in, before the turn.
    type RequestLayoutState = Size<Pixels>;
    /// What it turns about.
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
    ) -> (LayoutId, Size<Pixels>) {
        let across = match self.inline {
            Some(inline) => AvailableSpace::Definite(inline),
            None => AvailableSpace::MaxContent,
        };
        let laid = self
            .child
            .layout_as_root(size(across, AvailableSpace::MinContent), window, cx);
        // As wide as its lines are tall together, and as tall as they are long.
        let style = Style {
            size: size(laid.height.into(), laid.width.into()),
            flex_shrink: 0.,
            ..Style::default()
        };
        (window.request_layout(style, None, cx), laid)
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Point<Pixels> {
        // Chromium rounds where a line's letters start, down the page, and Skia the line they stand on, across it,
        // each to a whole pixel, a half up; about a pivot on a whole pixel the turn keeps them there.
        let scale = window.scale_factor();
        let whole = |length: Pixels| px((f32::from(length) * scale + 0.5).floor() / scale);
        let pivot = point(whole(bounds.left()), whole(bounds.top()));
        // The turn takes (x, y) to (pivot.x + pivot.y - y, pivot.y - pivot.x + x): what is laid out from here has
        // its top left where the box's top right is, its first line down the box's right edge.
        let origin = point(pivot.x, pivot.x + pivot.y - whole(bounds.right()));
        // Laid out there, its hitboxes would hear the pointer over what isn't drawn there: under a mask of
        // nothing they hear none.
        let nothing = ContentMask {
            bounds: Bounds::default(),
        };
        window.with_content_mask(Some(nothing), |window| {
            self.child.prepaint_at(origin, window, cx)
        });
        pivot
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Size<Pixels>,
        pivot: &mut Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_paint_turn(*pivot, |window| self.child.paint(window, cx));
    }
}
