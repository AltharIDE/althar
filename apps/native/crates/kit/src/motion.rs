//! What grows and what is pressed: an overlay popping open from `--scale-pop` and shutting back into it, and a part
//! pressed to `--scale-press` like a button, each on GPUI's scale at paint time ([`scaled`]), timed and eased by the
//! tokens. A scaled part lays out at its own size and is drawn, and hit, scaled about its origin, as under CSS's
//! `transform: scale()`.
//!
//! With less motion ([`App::reduce_motion`]) both scales are 1, as base.css sets them: nothing grows or shrinks, a
//! press shows at once, and an overlay only fades, over the same `--enter` and `--exit`.

use std::time::Instant;

use althar_tokens as tokens;
use gpui_kit::{
    App, Div, ElementId, Entity, InteractiveElement, MouseButton, Stateful, Window,
    base::{Transition, transition},
};

pub use gpui_kit::{Scaled, scaled};

/// `--scale-pop`: what an overlay grows from, and shuts back into.
pub fn scale_pop(cx: &App) -> f32 {
    match cx.reduce_motion() {
        true => tokens::reduced_motion::SCALE_POP,
        false => tokens::SCALE_POP,
    }
}

/// `--scale-press`: what a part pressed like a button is drawn at while it's held.
pub fn scale_press(cx: &App) -> f32 {
    match cx.reduce_motion() {
        true => tokens::reduced_motion::SCALE_PRESS,
        false => tokens::SCALE_PRESS,
    }
}

/// The scale a part pressed like a button is drawn at: `--scale-press` while it's `held`, eased there and back over
/// `--press` on `--ease-out`, as `transition: transform var(--press) var(--ease-out)` and `:active { transform:
/// scale(var(--scale-press)) }` run it. Let go before it gets there, it comes back from where it was, as soon as CSS's
/// reversed transition would. With less motion, 1.
pub fn press_scale(id: impl Into<ElementId>, held: bool, window: &mut Window, cx: &mut App) -> f32 {
    let target = if held { scale_press(cx) } else { 1. };
    let policy = Transition::new(tokens::PRESS).ease(|progress| tokens::EASE_OUT.sample(progress));
    transition((id.into(), "press"), target, policy, window, cx)
}

/// `part` pressed like a button: drawn at [`press_scale`] while the pointer holds it down, from the press until the
/// button goes up anywhere, as `:active` lasts. It's hit where it's drawn. `id` names its press: the part's own id.
pub fn pressed(
    id: impl Into<ElementId>,
    part: Stateful<Div>,
    window: &mut Window,
    cx: &mut App,
) -> Scaled {
    let id = id.into();
    let held = window.use_keyed_state((id.clone(), "held"), cx, |_, _| false);
    let scale = press_scale(id, *held.read(cx), window, cx);
    scaled(
        part.on_mouse_down(MouseButton::Left, hold(&held, true))
            .on_mouse_up(MouseButton::Left, hold(&held, false))
            .on_mouse_up_out(MouseButton::Left, hold(&held, false)),
        scale,
    )
}

/// A handler that holds a press down or lets it go, and draws the change.
fn hold<Event>(
    held: &Entity<bool>,
    down: bool,
) -> impl Fn(&Event, &mut Window, &mut App) + 'static {
    let held = held.clone();
    move |_, window, cx| {
        if *held.read(cx) != down {
            held.update(cx, |held, _| *held = down);
            window.refresh();
        }
    }
}

/// An overlay as it pops open and shuts (`@keyframes pop` and `shut`): from `--scale-pop` and transparent to its size
/// over `--enter`, and back over `--exit`, both on `--ease-out`. It pops as it first opens, as a CSS animation runs when
/// its element appears; one first drawn shut isn't shown. Draw it with [`scaled`] about where it grows from, at
/// [`Pop::opacity`], while [`Pop::shown`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pop {
    pub scale: f32,
    pub opacity: f32,
    /// Whether it's drawn: until it has shut.
    pub shown: bool,
}

/// Whether an overlay is open, and since when; never, for one shut from the start.
struct Opening {
    open: bool,
    since: Option<Instant>,
}

impl Pop {
    /// Where the overlay `id` is now, open or shutting as `open` says. Call it as the overlay renders.
    pub fn sample(id: impl Into<ElementId>, open: bool, window: &mut Window, cx: &mut App) -> Pop {
        let now = cx.background_executor().now();
        let opening = window.use_keyed_state((id.into(), "pop"), cx, |_, _| Opening {
            open,
            since: open.then_some(now),
        });
        let since = match opening.read(cx) {
            Opening { open: was, since } if *was == open => *since,
            _ => {
                opening.update(cx, |opening, _| {
                    opening.open = open;
                    opening.since = Some(now);
                });
                Some(now)
            }
        };
        let Some(since) = since else {
            return Pop {
                scale: scale_pop(cx),
                opacity: 0.,
                shown: false,
            };
        };
        let duration = if open { tokens::ENTER } else { tokens::EXIT };
        let elapsed = now.saturating_duration_since(since);
        let done = elapsed >= duration;
        let eased = match done {
            true => 1.,
            false => tokens::EASE_OUT.sample(elapsed.as_secs_f32() / duration.as_secs_f32()),
        };
        if !done {
            window.request_animation_frame();
        }
        let openness = if open { eased } else { 1. - eased };
        let from = scale_pop(cx);
        Pop {
            scale: from + (1. - from) * openness,
            opacity: openness,
            shown: open || !done,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use althar_tokens as tokens;
    use gpui_kit::{
        Context, InteractiveElement, IntoElement, Modifiers, MouseButton, ParentElement, Render,
        Styled, TestAppContext, TestDispatcher, VisualTestContext, Window, div, point, px,
    };

    use super::{Pop, press_scale, scaled};

    /// Draws the window's next frame, as the gallery does, after what its last asked for.
    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    /// Steps the test's clock, and draws the frame there.
    fn after(by: Duration, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(by);
        cx.run_until_parked();
        frame(cx);
    }

    /// A part 100px square at (50, 50), drawn at half its size about its middle: at (75, 75) to (125, 125).
    struct Halved {
        hits: Rc<Cell<usize>>,
    }

    impl Render for Halved {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let hits = self.hits.clone();
            div().size_full().child(
                div().absolute().left(px(50.)).top(px(50.)).child(scaled(
                    div()
                        .id("part")
                        .size(px(100.))
                        .on_mouse_down(MouseButton::Left, move |_, _, _| hits.set(hits.get() + 1)),
                    0.5,
                )),
            )
        }
    }

    #[test]
    fn a_scaled_part_is_hit_where_it_is_drawn() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let hits = Rc::new(Cell::new(0));
        let (_, cx) = app.add_window_view(|_, _| Halved { hits: hits.clone() });
        frame(cx);
        let clicks = |x: f32, y: f32, cx: &mut VisualTestContext| {
            let before = hits.get();
            cx.simulate_click(point(px(x), px(y)), Modifiers::none());
            hits.get() - before
        };
        // Where it's laid out but not drawn, the pointer misses it; where it's drawn, it's hit.
        assert_eq!(clicks(60., 60., cx), 0);
        assert_eq!(clicks(140., 100., cx), 0);
        assert_eq!(clicks(76., 76., cx), 1);
        assert_eq!(clicks(100., 100., cx), 1);
        assert_eq!(clicks(124., 124., cx), 1);
        assert_eq!(clicks(126., 100., cx), 0);
    }

    /// The press scale of a part held as `held` says, as it was last drawn.
    struct Held {
        held: Rc<Cell<bool>>,
        scale: Rc<Cell<f32>>,
    }

    impl Render for Held {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.scale
                .set(press_scale("button", self.held.get(), window, cx));
            div()
        }
    }

    #[test]
    fn a_press_eases_to_scale_press_and_back() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let (held, scale) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0.)));
        let (_, cx) = app.add_window_view(|_, _| Held {
            held: held.clone(),
            scale: scale.clone(),
        });
        frame(cx);
        assert_eq!(scale.get(), 1.);

        held.set(true);
        frame(cx);
        after(tokens::PRESS / 4, cx);
        let partway = scale.get();
        assert!(tokens::SCALE_PRESS < partway && partway < 1., "{partway}");
        after(tokens::PRESS, cx);
        assert!(
            (scale.get() - tokens::SCALE_PRESS).abs() < 1e-6,
            "{}",
            scale.get()
        );

        // Let go, it comes back to its size.
        held.set(false);
        frame(cx);
        after(tokens::PRESS, cx);
        assert_eq!(scale.get(), 1.);

        // With less motion it isn't scaled at all.
        cx.update(|_, cx| cx.set_reduce_motion(true));
        held.set(true);
        frame(cx);
        after(tokens::PRESS / 4, cx);
        assert_eq!(scale.get(), 1.);
    }

    /// An overlay, open as `open` says, as it was last drawn.
    struct Overlay {
        open: Rc<Cell<bool>>,
        pop: Rc<Cell<Option<Pop>>>,
    }

    impl Render for Overlay {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.pop
                .set(Some(Pop::sample("menu", self.open.get(), window, cx)));
            div()
        }
    }

    #[test]
    fn an_overlay_pops_open_and_shuts() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let (open, pop) = (Rc::new(Cell::new(true)), Rc::new(Cell::new(None)));
        let (_, cx) = app.add_window_view(|_, _| Overlay {
            open: open.clone(),
            pop: pop.clone(),
        });
        let now = |pop: &Rc<Cell<Option<Pop>>>| pop.get().expect("drawn");

        // It pops as it first shows: from --scale-pop and transparent, to its size.
        frame(cx);
        let start = now(&pop);
        assert_eq!(
            (start.scale, start.opacity, start.shown),
            (tokens::SCALE_POP, 0., true)
        );
        after(tokens::ENTER / 2, cx);
        let partway = now(&pop);
        assert!(tokens::SCALE_POP < partway.scale && partway.scale < 1.);
        assert!(0. < partway.opacity && partway.opacity < 1.);
        after(tokens::ENTER, cx);
        let open_now = now(&pop);
        assert_eq!((open_now.scale, open_now.opacity), (1., 1.));

        // It shuts back into --scale-pop, faster, and then isn't drawn.
        open.set(false);
        frame(cx);
        after(tokens::EXIT / 2, cx);
        assert!(now(&pop).shown && now(&pop).opacity < 1.);
        after(tokens::EXIT, cx);
        assert!(!now(&pop).shown);
    }
}
