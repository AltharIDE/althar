//! A part drawn moved and scaled from where it is laid out, as CSS's `translate` and `scale` draw one: its layout is
//! untouched, so nothing around it moves, and what it and its descendants paint is drawn moved, scaled about its
//! origin, and hit where it's drawn. The web's script motion (Web Animations of `translate`, `scale` and `opacity`)
//! comes down to this: [`Transform`] is one frame of it.
//!
//! GPUI moves an element in prepaint (`with_element_offset`, as a scroller moves what it holds) by whole device pixels,
//! and by what is left of a pixel, and scales it, at paint time (`with_paint_scale`, the vendored patch `scaled`
//! uses): what it paints is then drawn where the move puts it, antialiased, as Chromium draws a layer moved by a
//! fraction of a pixel, where a box laid out there would be snapped to the pixel grid. Opacity is the part's own (`Styled::opacity`), as a
//! `div`'s reaches all it holds. Scale is uniform: the kit's motion never scales a part's two axes apart, but for a
//! copy of a part drawn smaller as a picture of the app (ListMotion's `scaleOf`), which isn't drawn natively.

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Styled, Window, point, px,
};

/// One frame of a motion: how far a part is moved from where it is laid out, in px, what it is scaled to about its
/// origin, and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
    pub opacity: f32,
}

impl Transform {
    /// Where it is laid out, whole.
    pub const NONE: Transform = Transform {
        dx: 0.,
        dy: 0.,
        scale: 1.,
        opacity: 1.,
    };

    pub fn is_none(&self) -> bool {
        *self == Transform::NONE
    }

    /// Moved by (`dx`, `dy`).
    pub fn by(dx: f32, dy: f32) -> Transform {
        Transform {
            dx,
            dy,
            ..Transform::NONE
        }
    }

    /// From `self` to `to`, `progress` of the way, each value on the same curve.
    pub fn mix(&self, to: &Transform, progress: f32) -> Transform {
        Transform {
            dx: super::mix(self.dx, to.dx, progress),
            dy: super::mix(self.dy, to.dy, progress),
            scale: super::mix(self.scale, to.scale, progress),
            opacity: super::mix(self.opacity, to.opacity, progress),
        }
    }

    /// This one, then `other` on top of it: the moves add, the scales and opacities multiply.
    pub fn then(&self, other: &Transform) -> Transform {
        Transform {
            dx: self.dx + other.dx,
            dy: self.dy + other.dy,
            scale: self.scale * other.scale,
            opacity: self.opacity * other.opacity,
        }
    }
}

impl Default for Transform {
    fn default() -> Self {
        Transform::NONE
    }
}

/// `child` drawn as `transform` has it: its opacity set on it, then moved and scaled about its centre.
pub fn moved<E: IntoElement + Styled>(child: E, transform: Transform) -> Moved {
    let child = match transform.opacity {
        opacity if opacity < 1. => child.opacity(opacity.max(0.)).into_any_element(),
        _ => child.into_any_element(),
    };
    Moved {
        child,
        offset: point(px(transform.dx), px(transform.dy)),
        share: point(0., 0.),
        scale: transform.scale,
        origin: point(0.5, 0.5),
        placed: None,
        told: false,
        whole_pixels: false,
        from_a_pixel: false,
    }
}

/// How far a part is moved, told where it is laid out.
type Placed = Box<dyn FnOnce(Bounds<Pixels>) -> Point<Pixels>>;

/// An element drawn moved and scaled from where it is laid out. See [`moved`].
pub struct Moved {
    child: AnyElement,
    offset: Point<Pixels>,
    /// A further move by shares of its own width and height, as `translate: 50%` moves.
    share: Point<f32>,
    scale: f32,
    origin: Point<f32>,
    placed: Option<Placed>,
    /// Whether it was told where to go by that, which says so once.
    told: bool,
    whole_pixels: bool,
    from_a_pixel: bool,
}

impl Moved {
    /// `child`, already made with its own opacity, moved by `offset` and scaled by `scale`.
    pub fn new(child: AnyElement, offset: Point<Pixels>, scale: f32) -> Moved {
        Moved {
            child,
            offset,
            share: point(0., 0.),
            scale,
            origin: point(0.5, 0.5),
            placed: None,
            told: false,
            whole_pixels: false,
            from_a_pixel: false,
        }
    }

    /// Moved to the nearest whole device pixel, as Chromium moves what scrolls: it draws that as a layer of its own, and
    /// puts such a layer on whole pixels wherever it is moved to.
    pub fn by_whole_pixels(mut self, whole: bool) -> Self {
        self.whole_pixels = whole;
        self
    }

    /// Moved by what `placed` says once it is laid out, told where: what glides from where it stood before.
    pub fn placed(
        mut self,
        placed: impl FnOnce(Bounds<Pixels>) -> Point<Pixels> + 'static,
    ) -> Self {
        self.placed = Some(Box::new(placed));
        self
    }

    /// Put on the whole device pixel its corner is nearest: what is snapped in it is snapped from there, not from the
    /// fraction of one it is laid out at.
    pub fn from_a_pixel(mut self, whole: bool) -> Self {
        self.from_a_pixel = whole;
        self
    }

    /// Moved further by shares of its own width and height, as a percentage in `translate` moves it: 0.5 is half.
    pub fn by_share(mut self, share: Point<f32>) -> Self {
        self.share = share;
        self
    }

    /// How far it is moved, in bounds `bounds`.
    fn offset(&self, bounds: Bounds<Pixels>) -> Point<Pixels> {
        self.offset
            + point(
                bounds.size.width * self.share.x,
                bounds.size.height * self.share.y,
            )
    }

    /// How far it is moved, in bounds `bounds`: the whole device pixels, and what is left.
    fn moved(&self, bounds: Bounds<Pixels>, scale_factor: f32) -> (Point<Pixels>, Point<Pixels>) {
        let offset = self.offset(bounds);
        if self.whole_pixels {
            let whole = offset.map(|at| px((f32::from(at) * scale_factor).round() / scale_factor));
            return (whole, Point::default());
        }
        Moved::whole(offset, scale_factor)
    }

    /// `offset` as the whole device pixels it is laid out by, and the rest, which it is painted by.
    pub fn whole(offset: Point<Pixels>, scale_factor: f32) -> (Point<Pixels>, Point<Pixels>) {
        let whole = offset.map(|at| px((f32::from(at) * scale_factor).trunc() / scale_factor));
        (whole, offset - whole)
    }

    /// Paints `draw` moved by `rest`, a fraction of a pixel, and scaled about `origin`, at paint time.
    pub fn painted<R>(
        scale: f32,
        rest: Point<Pixels>,
        origin: Point<Pixels>,
        window: &mut Window,
        draw: impl FnOnce(&mut Window) -> R,
    ) -> R {
        let scaled = |window: &mut Window| match scale {
            1. => draw(window),
            _ => window.with_paint_scale(scale, origin, draw),
        };
        if rest == point(px(0.), px(0.)) {
            return scaled(window);
        }
        // GPUI's paint transform is a scale about a point: twice the size about the origin, then half about the
        // move, is the move alone, `0 + (rest - rest / 2) × 2`, exactly.
        window.with_paint_scale(2., point(px(0.), px(0.)), |window| {
            window.with_paint_scale(0.5, rest, scaled)
        })
    }

    /// Where the scale is about, as fractions of its width and height (CSS's `transform-origin` in percentages): its
    /// centre unless set.
    pub fn origin(mut self, origin: Point<f32>) -> Self {
        self.origin = origin;
        self
    }

    /// The scale's origin in the element space it is painted in: its laid-out box's, moved with it by `whole`.
    fn origin_in(&self, bounds: Bounds<Pixels>, whole: Point<Pixels>) -> Point<Pixels> {
        bounds.origin
            + whole
            + point(
                bounds.size.width * self.origin.x,
                bounds.size.height * self.origin.y,
            )
    }
}

impl Element for Moved {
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
        !self.told && self.child.again()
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
        if let Some(placed) = self.placed.take() {
            self.offset = placed(bounds);
            self.told = true;
        }
        let (whole, rest) = self.moved(bounds, window.scale_factor());
        let origin = self.origin_in(bounds, whole);
        let short = match self.whole_pixels {
            true => self.offset(bounds) - whole,
            false => Point::default(),
        };
        let (scale, child) = (self.scale, &mut self.child);
        crate::observe::snapped(short, || {
            window.with_element_offset(whole, |window| {
                Moved::painted(scale, rest, origin, window, |window| {
                    child.prepaint(window, cx)
                })
            })
        });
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
        let (whole, rest) = self.moved(bounds, window.scale_factor());
        let origin = self.origin_in(bounds, whole);
        let (scale, child) = (self.scale, &mut self.child);
        let draw = |window: &mut Window| {
            Moved::painted(scale, rest, origin, window, |window| {
                child.paint(window, cx)
            })
        };
        let corner = bounds.origin + whole;
        match scale {
            _ if self.from_a_pixel => window.with_paint_on_pixel(corner, draw),
            // Only moved, it is snapped where it is laid out and then moved, as Chromium has it; scaled, it is drawn from
            // the whole pixel its corner is nearest.
            1. => window.with_paint_corner(Point::default(), draw),
            _ => window.with_paint_corner(corner, draw),
        }
    }
}

/// `child`, what it holds put on whole pixels from its own corner, wherever that is in something scaled: as what a
/// `transform` moves there has it on the web, its boxes as they stand in it and then all of it moved.
pub fn from_its_corner(child: impl IntoElement) -> FromItsCorner {
    FromItsCorner {
        child: child.into_any_element(),
    }
}

/// See [`from_its_corner`].
pub struct FromItsCorner {
    child: AnyElement,
}

impl Element for FromItsCorner {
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
        window.with_paint_from(bounds.origin, |window| self.child.prepaint(window, cx));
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
        window.with_paint_from(bounds.origin, |window| self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{
        Context, InteractiveElement, Modifiers, MouseButton, ParentElement, Render, TestAppContext,
        TestDispatcher, VisualTestContext, div, point, px, size,
    };

    use super::*;

    /// A part 100px square at (50, 50), drawn moved by (100, 20) and at half its size: at (175, 95) to (225, 145).
    struct Shifted {
        hits: Rc<Cell<usize>>,
    }

    impl Render for Shifted {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let hits = self.hits.clone();
            div().size_full().child(
                div().absolute().left(px(50.)).top(px(50.)).child(moved(
                    div()
                        .id("part")
                        .size(px(100.))
                        .on_mouse_down(MouseButton::Left, move |_, _, _| hits.set(hits.get() + 1)),
                    Transform {
                        dx: 100.,
                        dy: 20.,
                        scale: 0.5,
                        opacity: 0.5,
                    },
                )),
            )
        }
    }

    #[test]
    fn a_moved_part_is_hit_where_it_is_drawn() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let hits = Rc::new(Cell::new(0));
        let (_, cx) = app.add_window_view(|_, _| Shifted { hits: hits.clone() });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let clicks = |x: f32, y: f32, cx: &mut VisualTestContext| {
            let before = hits.get();
            cx.simulate_click(point(px(x), px(y)), Modifiers::none());
            hits.get() - before
        };
        // Where it's laid out, it isn't; where it's drawn, it is.
        assert_eq!(clicks(60., 60., cx), 0);
        assert_eq!(clicks(176., 96., cx), 1);
        assert_eq!(clicks(224., 144., cx), 1);
        assert_eq!(clicks(230., 120., cx), 0);
    }

    /// What is centred by half its size is drawn at a fraction of a pixel; what scrolls, on the nearest whole one.
    #[test]
    fn what_scrolls_is_moved_by_whole_pixels() {
        let bounds = Bounds::new(Point::default(), size(px(20.), px(33.)));
        let centred =
            || Moved::new(div().into_any_element(), Point::default(), 1.).by_share(point(0., -0.5));
        let dy = |(whole, rest): (Point<Pixels>, Point<Pixels>)| (whole.y * 1.25, rest.y * 1.25);
        assert_eq!(dy(centred().moved(bounds, 1.25)), (px(-20.), px(-0.625)));
        let scrolls = centred().by_whole_pixels(true);
        assert_eq!(dy(scrolls.moved(bounds, 1.25)), (px(-21.), px(0.)));
    }

    #[test]
    fn mixes_and_stacks() {
        let from = Transform {
            dx: -10.,
            dy: 6.,
            scale: 0.96,
            opacity: 0.,
        };
        let half = from.mix(&Transform::NONE, 0.5);
        assert_eq!((half.dx, half.dy, half.opacity), (-5., 3., 0.5));
        assert!((half.scale - 0.98).abs() < 1e-6);
        let both = Transform::by(1., 2.).then(&Transform {
            scale: 0.5,
            opacity: 0.5,
            ..Transform::by(3., 4.)
        });
        assert_eq!(
            (both.dx, both.dy, both.scale, both.opacity),
            (4., 6., 0.5, 0.5)
        );
    }
}
