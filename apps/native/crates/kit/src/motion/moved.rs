//! A part drawn moved and scaled from where it is laid out, as CSS's `translate` and `scale` draw one: its layout is
//! untouched, so nothing around it moves, and what it and its descendants paint is drawn moved, scaled about its
//! origin, and hit where it's drawn. The web's script motion (Web Animations of `translate`, `scale` and `opacity`)
//! comes down to this: [`Transform`] is one frame of it.
//!
//! GPUI moves an element in prepaint (`with_element_offset`, as a scroller moves what it holds) and scales it at paint
//! time (`with_paint_scale`, the vendored patch `scaled` uses); opacity is the part's own (`Styled::opacity`), as a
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
        scale: transform.scale,
        origin: point(0.5, 0.5),
    }
}

/// An element drawn moved and scaled from where it is laid out. See [`moved`].
pub struct Moved {
    child: AnyElement,
    offset: Point<Pixels>,
    scale: f32,
    origin: Point<f32>,
}

impl Moved {
    /// `child`, already made with its own opacity, moved by `offset` and scaled by `scale`.
    pub fn new(child: AnyElement, offset: Point<Pixels>, scale: f32) -> Moved {
        Moved {
            child,
            offset,
            scale,
            origin: point(0.5, 0.5),
        }
    }

    /// Where the scale is about, as fractions of its width and height (CSS's `transform-origin` in percentages): its
    /// centre unless set.
    pub fn origin(mut self, origin: Point<f32>) -> Self {
        self.origin = origin;
        self
    }

    /// The scale's origin in the element space it is painted in: its laid-out box's, moved with it.
    fn origin_in(&self, bounds: Bounds<Pixels>) -> Point<Pixels> {
        bounds.origin
            + self.offset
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

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (offset, scale, origin) = (self.offset, self.scale, self.origin_in(bounds));
        let child = &mut self.child;
        window.with_element_offset(offset, |window| match scale {
            1. => child.prepaint(window, cx),
            _ => window.with_paint_scale(scale, origin, |window| child.prepaint(window, cx)),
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
        match self.scale {
            1. => self.child.paint(window, cx),
            scale => {
                let origin = self.origin_in(bounds);
                window.with_paint_scale(scale, origin, |window| self.child.paint(window, cx));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{
        Context, InteractiveElement, Modifiers, MouseButton, ParentElement, Render, TestAppContext,
        TestDispatcher, VisualTestContext, div, point, px,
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
