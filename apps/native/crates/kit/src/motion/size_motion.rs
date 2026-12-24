//! What holds content that changes size as it changes (`lib/motion/SizeMotion.tsx`): a card going from its rows to a
//! walk in, a walk from its ways to a step. Its height glides from where it was to where it is on the move spring
//! ([`MOVE`]), as what is on screen and goes elsewhere does (ADR-069), and what arrives under a new `step` fades in as
//! an arrival does. The content is laid out at its new size at once; only what holds it is drawn at the old height for
//! the length of the glide, clipped, with room for its shadows. With reduced motion it is its new size at once, and
//! nothing fades.
//!
//! The web hears of a new size from a `ResizeObserver` after layout and before paint, and its glide starts from the old
//! height in that same frame. Here the holder lays out at the height its content had last frame, reads the content's
//! new height as it prepaints, and glides from there, so the frame it changes in is drawn at the old height, clipped,
//! as the web's is. What the web does after layout, a GPUI element does in prepaint: a change it hears of is laid out
//! the frame after, so a change of under a pixel (which doesn't glide) lands a frame late.

use std::time::Instant;

use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Display, Element, ElementId, FlexDirection,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Refineable,
    SharedString, Style, StyleRefinement, Styled, Window, div, px,
};

use super::{ENTER, MOVE, Transform, mix, moved};
use crate::observe::ObservePart as _;

/// Room past the edge, while it glides, for the shadows of what it holds.
pub const SHADOWS: Pixels = px(12.);

/// How far a new step rises as it fades in.
const STEP_RISE: f32 = 4.;

/// What holds content that changes size. See the module.
pub fn size_motion(id: impl Into<ElementId>) -> SizeMotion {
    SizeMotion {
        id: id.into(),
        step: None,
        glides: true,
        content_part: None,
        style: StyleRefinement::default(),
        children: Vec::new(),
        inner: None,
    }
}

pub struct SizeMotion {
    id: ElementId,
    step: Option<SharedString>,
    glides: bool,
    content_part: Option<&'static str>,
    style: StyleRefinement,
    children: Vec<AnyElement>,
    inner: Option<AnyElement>,
}

impl SizeMotion {
    /// What is on show, by name: a new one fades in.
    pub fn step(mut self, step: impl Into<SharedString>) -> Self {
        self.step = Some(step.into());
        self
    }

    /// Whether a new size glides now. One that doesn't lands at once, and is where the next that does goes from: for a
    /// page that becomes another, whose other changes are only changes.
    pub fn glides(mut self, glides: bool) -> Self {
        self.glides = glides;
        self
    }

    /// Names what it holds for the gallery's motion capture, as the web names the `div` that fades a new step in.
    /// The holder, whose height glides, is named with [`ObservePart::part`].
    pub fn content_part(mut self, name: &'static str) -> Self {
        self.content_part = Some(name);
        self
    }
}

/// What it keeps between frames: its content's height as last told, the glide it is on, and the step it shows and
/// since when.
#[derive(Default)]
struct Sizing {
    was: Option<Pixels>,
    glide: Option<Glide>,
    step: Option<SharedString>,
    stepped: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    since: Instant,
}

impl Glide {
    fn at(&self, now: Instant) -> Option<f32> {
        let elapsed = now.saturating_duration_since(self.since);
        (!MOVE.done(elapsed)).then(|| mix(self.from, self.to, MOVE.progress(elapsed)))
    }
}

/// How a new step shows `elapsed` after it arrived: risen 4px and faded in on the enter timing.
fn stepping(since: Option<Instant>, now: Instant) -> Option<Transform> {
    let elapsed = now.saturating_duration_since(since?);
    if ENTER.done(elapsed) {
        return None;
    }
    let progress = ENTER.progress(elapsed);
    Some(Transform {
        dy: mix(STEP_RISE, 0., progress),
        opacity: progress,
        ..Transform::NONE
    })
}

pub struct Sized {
    style: Style,
    clip: LayoutId,
    inner: LayoutId,
}

impl Element for SizeMotion {
    type RequestLayoutState = Sized;
    type PrepaintState = Option<ContentMask<Pixels>>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Sized) {
        let now = cx.background_executor().now();
        let reduced = cx.reduce_motion() || !self.glides;
        let step = self.step.clone();
        let (height, fade) = window.with_element_state(id.expect("keyed"), |state, _| {
            let mut sizing: Sizing = match state {
                Some(sizing) => sizing,
                None => Sizing {
                    step: step.clone(),
                    ..Sizing::default()
                },
            };
            if sizing.step != step {
                sizing.step = step;
                sizing.stepped = (!reduced).then_some(now);
            }
            let gliding = sizing.glide.and_then(|glide| glide.at(now));
            if gliding.is_none() {
                sizing.glide = None;
            }
            let fade = stepping(sizing.stepped, now);
            if fade.is_none() {
                sizing.stepped = None;
            }
            // Its content's height as last told, while motion isn't reduced, so a change is drawn at the old height
            // first; reduced, its own.
            let height = match reduced {
                true => None,
                false => gliding.map(px).or(sizing.was),
            };
            ((height, fade), sizing)
        });
        if fade.is_some() {
            window.request_animation_frame();
        }
        let content = div().children(self.children.drain(..));
        let content = match self.content_part {
            Some(name) => div().flex_shrink_0().child(content.part(name)),
            None => content.flex_shrink_0(),
        };
        let mut inner = moved(content, fade.unwrap_or(Transform::NONE)).into_any_element();
        let inner_id = inner.request_layout(window, cx);
        self.inner = Some(inner);
        // What is drawn at the height it glides through: its content laid out whole in it, unshrunk.
        let mut held = Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            ..Style::default()
        };
        if let Some(height) = height {
            held.size.height = height.into();
        }
        let clip = window.request_layout(held, [inner_id], cx);
        let mut style = Style::default();
        style.refine(&self.style);
        let layout = window.request_layout(style.clone(), [clip], cx);
        (
            layout,
            Sized {
                style,
                clip,
                inner: inner_id,
            },
        )
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        sized: &mut Sized,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<ContentMask<Pixels>> {
        let now = cx.background_executor().now();
        let reduced = cx.reduce_motion() || !self.glides;
        let to = window.layout_bounds(sized.inner).size.height;
        let held = window.layout_bounds(sized.clip);
        let (gliding, told) = window.with_element_state(id.expect("keyed"), |state, _| {
            let mut sizing: Sizing = state.unwrap_or_default();
            // Mid-glide, from where it is drawn now.
            let from = match sizing.glide {
                Some(_) => Some(held.size.height),
                None => sizing.was,
            };
            let told = sizing.was != Some(to);
            sizing.was = Some(to);
            // Only a new size starts a glide, as the web's observer is told only of one.
            if told
                && let Some(from) = from
                && (from - to).abs() >= px(1.)
                && !reduced
            {
                sizing.glide = Some(Glide {
                    from: from.into(),
                    to: to.into(),
                    since: now,
                });
            }
            if reduced {
                sizing.glide = None;
            }
            ((sizing.glide.is_some(), told), sizing)
        });
        // A new height is laid out next frame, and a glide drawn frame by frame.
        if gliding || told && !reduced {
            window.request_animation_frame();
        }
        let clip = gliding.then(|| ContentMask {
            bounds: held.dilate(SHADOWS),
        });
        let inner = self.inner.as_mut().expect("laid out");
        window.with_content_mask(clip, |window| inner.prepaint(window, cx));
        clip
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        sized: &mut Sized,
        clip: &mut Option<ContentMask<Pixels>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let inner = self.inner.as_mut().expect("laid out");
        let clip = *clip;
        sized.style.paint(bounds, window, cx, |window, cx| {
            window.with_content_mask(clip, |window| inner.paint(window, cx));
        });
    }
}

impl ParentElement for SizeMotion {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for SizeMotion {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use gpui_kit::{
        Context, Entity, Render, TestAppContext, TestDispatcher, VisualTestContext, canvas, px,
        size,
    };

    use super::*;

    struct Holder {
        tall: f32,
        step: &'static str,
        glides: bool,
        holder: Rc<Cell<Option<Bounds<Pixels>>>>,
        content: Rc<Cell<Option<Bounds<Pixels>>>>,
    }

    impl Render for Holder {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (holder, content) = (self.holder.clone(), self.content.clone());
            div()
                .w(px(300.))
                .child(
                    size_motion("held")
                        .step(self.step)
                        .glides(self.glides)
                        .child(
                            div().h(px(self.tall)).child(
                                canvas(
                                    move |bounds, _, _| content.set(Some(bounds)),
                                    |_, _, _, _| {},
                                )
                                .size_full(),
                            ),
                        ),
                )
                .child(
                    canvas(
                        move |bounds, _, _| holder.set(Some(bounds)),
                        |_, _, _, _| {},
                    )
                    .h(px(10.)),
                )
        }
    }

    type Seen = Rc<Cell<Option<Bounds<Pixels>>>>;

    fn holder(reduced: bool) -> (Entity<Holder>, &'static mut VisualTestContext, Seen, Seen) {
        let app = Box::leak(Box::new(TestAppContext::build(
            TestDispatcher::new(0),
            None,
        )));
        app.update(|cx| cx.set_reduce_motion(reduced));
        let (below, content): (Seen, Seen) = (Rc::default(), Rc::default());
        let (view, cx) = app.add_window_view(|_, _| Holder {
            tall: 100.,
            step: "rows",
            glides: true,
            holder: below.clone(),
            content: content.clone(),
        });
        cx.simulate_resize(size(px(400.), px(800.)));
        frame(cx);
        (view, cx, below, content)
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn after(ms: u64, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        frame(cx);
    }

    /// Where what follows it is drawn: its height, as drawn.
    fn height(below: &Seen) -> f32 {
        below.get().expect("drawn").origin.y.into()
    }

    fn set(view: &Entity<Holder>, cx: &mut VisualTestContext, change: impl FnOnce(&mut Holder)) {
        cx.update(|_, cx| view.update(cx, |it, _| change(it)));
        frame(cx);
    }

    #[test]
    fn glides_its_height_from_the_old_to_the_new_on_the_move_spring() {
        let (view, cx, below, content) = holder(false);
        frame(cx);
        assert_eq!(height(&below), 100.);
        set(&view, cx, |it| it.tall = 240.);
        // The content is laid out at its new size at once; what holds it is drawn at the old height first.
        assert_eq!(content.get().unwrap().size.height, px(240.));
        assert_eq!(height(&below), 100.);
        after(100, cx);
        let partway = height(&below);
        let expected = mix(100., 240., MOVE.progress(Duration::from_millis(100)));
        assert!(
            (partway - expected).abs() < 2.,
            "{partway} against {expected}"
        );
        // Changed again mid-glide: from where it is drawn now.
        set(&view, cx, |it| it.tall = 180.);
        let from = height(&below);
        after(100, cx);
        let expected = mix(from, 180., MOVE.progress(Duration::from_millis(100)));
        assert!(
            (height(&below) - expected).abs() < 2.,
            "{} against {expected}",
            height(&below)
        );
        // Drawn again on the way, at the same size: the glide goes on, not begun again.
        set(&view, cx, |it| it.tall = 100.);
        let from = height(&below);
        after(50, cx);
        after(50, cx);
        let expected = mix(from, 100., MOVE.progress(Duration::from_millis(100)));
        assert!(
            (height(&below) - expected).abs() < 2.,
            "{} against {expected}",
            height(&below)
        );
        after(500, cx);
        assert_eq!(height(&below), 100.);
    }

    #[test]
    fn glides_only_as_it_is_asked_to() {
        let (view, cx, below, _) = holder(false);
        set(&view, cx, |it| (it.glides, it.tall) = (false, 160.));
        assert_eq!(height(&below), 160.);
        // Asked, from the size it has come to.
        set(&view, cx, |it| (it.glides, it.tall) = (true, 240.));
        assert_eq!(height(&below), 160.);
        after(500, cx);
        assert_eq!(height(&below), 240.);
    }

    #[test]
    fn is_its_new_size_at_once_with_reduced_motion() {
        let (view, cx, below, _) = holder(true);
        set(&view, cx, |it| it.tall = 300.);
        assert_eq!(height(&below), 300.);
    }

    #[test]
    fn fades_a_new_step_in_and_not_the_one_it_opened_on() {
        let (view, cx, _, content) = holder(false);
        frame(cx);
        let first = content.get().unwrap().origin.y;
        set(&view, cx, |it| it.step = "walk");
        // Risen 4px as it arrives.
        assert_eq!(content.get().unwrap().origin.y, first + px(STEP_RISE));
        after(250, cx);
        assert_eq!(content.get().unwrap().origin.y, first);
    }
}
