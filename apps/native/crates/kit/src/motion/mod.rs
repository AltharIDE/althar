//! The kit's motion (`packages/ui/src/lib/motion`, DESIGN.md "Motion"): what enters, goes, moves elsewhere or is
//! pressed, timed and eased by the tokens, and only ever by transform and opacity, each with its reduced-motion form.
//!
//! - Here: the timings the web's script motion uses ([`ENTER`], [`EXIT`], [`MOVE`], [`SLIDE`], `motion.ts`'s `MOTION`)
//!   and its scales ([`scale_pop`], [`scale_press`]); an overlay popping open from `--scale-pop` and shutting back into
//!   it ([`Pop`]), and a part pressed to `--scale-press` like a button ([`pressed`]), each on GPUI's scale at paint
//!   time ([`scaled`]). A scaled part lays out at its own size and is drawn, and hit, scaled about its origin, as under
//!   CSS's `transform: scale()`.
//! - [`moved`]: a part drawn moved and scaled from where it is laid out, CSS's `translate` and `scale`, which the rest
//!   stand on.
//! - [`arrivals`]: what lands in a thread rises into its place; [`list_motion`]: lists that move as a whole (FLIP on a
//!   reorder, a card travelling between lanes, what comes and goes); [`size_motion`]: a box gliding between the sizes
//!   of what it holds; [`edge_morph`]: what floats on the composer's edge changing shape in place.
//! - [`leave_behind`]: what goes as its consumer takes it away, left as a still copy for as long as it takes to go,
//!   and the afterimage of what closed.
//! - [`pace`]: text an agent is still writing, shown at an even pace; [`typed_title`]: a title an agent renames,
//!   backspaced and typed in; [`beat`]: a drawing's loop of moments, played while it's on screen.
//! - [`once_ended`]: what is done once a transition has ended, as the web hears its `transitionend`.
//! - [`named`]: where a page names what it is of, for words carried there from elsewhere.
//! - [`page_turn`]: one page of a dialog becoming another.
//! - [`reorder`]: dragging an item of a list to another place in it.
//!
//! With less motion ([`App::reduce_motion`], which gpui-base reads from the system as the web reads
//! `prefers-reduced-motion`) the scales are 1, as base.css sets them: nothing grows, shrinks or travels, a press shows
//! at once, and what comes and goes only fades.

pub mod arrivals;
pub mod arrive;
pub mod beat;
pub mod edge_morph;
pub mod leave_behind;
pub mod list_motion;
pub mod message_motion;
mod moved;
pub mod named;
pub mod pace;
pub mod page_turn;
mod popped;
pub mod reorder;
pub mod size_motion;
pub mod typed_title;

mod ended;

pub use ended::{end_all, once_ended};
pub use moved::{FromItsCorner, Moved, Transform, from_its_corner, moved};
pub use popped::{Popped, Popping};

use std::cell::Cell;
use std::time::{Duration, Instant};

use althar_tokens as tokens;
use gpui_kit::{
    App, Div, ElementId, Entity, InteractiveElement, IntoElement, LoopMotion, MouseButton, Point,
    Stateful, Window,
    base::{Transition, transition},
    point,
};

use crate::foundations::ByScene;

pub use gpui_kit::{Scaled, scaled};

/// A motion as the web's script runs one (`motion.ts`' `Timing`): how long, and on what curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub duration: Duration,
    pub easing: tokens::Easing,
}

/// `linear`, as a Web Animation's easing names it.
pub const LINEAR: tokens::Easing = tokens::Easing::Linear(&[
    tokens::LinearPoint::new(0., 0.),
    tokens::LinearPoint::new(1., 1.),
]);

/// Arrives or answers: an overlay, a new row (`--enter`, `--ease-out`).
pub const ENTER: Timing = Timing {
    duration: tokens::ENTER,
    easing: tokens::EASE_OUT,
};

/// Goes, quicker than it came (`--exit`, `--ease-out`).
pub const EXIT: Timing = Timing {
    duration: tokens::EXIT,
    easing: tokens::EASE_OUT,
};

/// On screen, going elsewhere: a reorder, a card changing lanes (`--move`, `--ease-move`); a spring that passes its
/// place by half a percent, run on its sampled `linear()` as the compositor runs it.
pub const MOVE: Timing = Timing {
    duration: tokens::MOVE,
    easing: tokens::EASE_MOVE,
};

/// A selection moving between choices (`--slide`, `--ease-slide`): a quicker spring.
pub const SLIDE: Timing = Timing {
    duration: tokens::SLIDE,
    easing: tokens::EASE_SLIDE,
};

/// What fades in or out in place of a motion, with less motion: `--exit`'s time, on a straight line.
pub const FADE: Timing = Timing {
    duration: tokens::EXIT,
    easing: LINEAR,
};

impl Timing {
    /// How far along it is `elapsed` after it started: its curve at that share of its time, 0 before it starts and 1
    /// (its end, a spring's settled place) from its end on, as a Web Animation fills neither way.
    pub fn progress(&self, elapsed: Duration) -> f32 {
        if elapsed >= self.duration {
            return 1.;
        }
        self.easing
            .sample(elapsed.as_secs_f32() / self.duration.as_secs_f32())
    }

    /// Whether it has finished `elapsed` after it started.
    pub fn done(&self, elapsed: Duration) -> bool {
        elapsed >= self.duration
    }

    /// The same curve over `delay` more, its start held: a Web Animation's `delay` with `fill: backwards`.
    pub fn after(&self, delay: Duration, elapsed: Duration) -> f32 {
        self.progress(elapsed.saturating_sub(delay))
    }
}

/// From `from` to `to`, `progress` of the way; past either end where a spring's curve passes them.
pub fn mix(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}

/// The kit's clock, as a motion reads it: the executor's, which the gallery and the tests step.
pub fn now(cx: &App) -> Instant {
    cx.background_executor().now()
}

thread_local! {
    /// Until when nothing is to be drawn again for what lands meanwhile ([`undisturbed`]).
    static UNDISTURBED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// What starts at `since` moves for `length`, and much of the window is in it, as a card on its way to another lane: what a
/// screen is told of meanwhile may take longer to draw than one of its frames, and can wait for its end
/// ([`undisturbed_for`]).
pub fn undisturbed(since: Instant, length: Duration) {
    let end = since + length;
    UNDISTURBED.set(Some(UNDISTURBED.get().map_or(end, |was| was.max(end))));
}

/// Whether something that asked to be [`undisturbed`] moves yet `at` a time.
pub fn undisturbed_at(at: Instant) -> bool {
    UNDISTURBED.get().is_some_and(|end| at < end)
}

/// How long something that asked to be [`undisturbed`] moves yet; `None` where nothing does.
pub fn undisturbed_for(cx: &App) -> Option<Duration> {
    let end = UNDISTURBED.get()?;
    let left = end.saturating_duration_since(heard(cx));
    (!left.is_zero()).then_some(left)
}

/// When what is happening now is heard, for what goes on a while after it: the time itself, where [`now`] is, for a
/// motion a test steps, when what is drawn now shows.
pub fn heard(cx: &App) -> Instant {
    cx.background_executor().clock_now()
}

/// Whether the person asked for less motion: the kit reads it as it draws, so a change shows at the next frame.
pub fn reduced_motion(cx: &App) -> bool {
    cx.reduce_motion()
}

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
/// its element appears; one first drawn shut isn't shown. Draw it with [`Pop::draw`] about where it grows from, at
/// [`Pop::opacity`], while [`Pop::shown`].
#[derive(Clone, Debug, PartialEq)]
pub struct Pop {
    pub scale: f32,
    pub opacity: f32,
    /// Whether it's drawn: until it has shut.
    pub shown: bool,
    /// What the scene moves it with, once it is painted: it is then drawn as it ends up opened, whole, and moved from there
    /// to where it is ([`Pop::draw`]). None where it is drawn where it is, anew for each frame.
    pub moved: Option<Popping>,
}

/// A frame of a 60 Hz display.
const A_FRAME: Duration = Duration::from_millis(17);

/// Whether an overlay is open, and since when; never, for one shut from the start.
struct Opening {
    open: bool,
    since: Option<Instant>,
    /// The frame it was first drawn shut in.
    shut: Option<Instant>,
    /// What the scene moves it with, this way.
    moved: Option<Popping>,
    by: ByScene,
}

impl Pop {
    /// Where the overlay `id` is now, open or shutting as `open` says. Call it as the overlay renders.
    pub fn sample(id: impl Into<ElementId>, open: bool, window: &mut Window, cx: &mut App) -> Pop {
        Pop::sampled(id, open, false, 0., window, cx)
    }

    /// [`Pop::sample`] of one that, `at_once`, is there whole as it opens, with nothing to run (`instant-open`), or that
    /// comes from `off` its place, down it, as well.
    pub fn sampled(
        id: impl Into<ElementId>,
        open: bool,
        at_once: bool,
        off: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Pop {
        let now = cx.background_executor().now();
        let opening = window.use_keyed_state((id.into(), "pop"), cx, |_, _| Opening {
            open,
            since: open.then_some(now),
            shut: None,
            moved: None,
            by: ByScene::once(),
        });
        let since = match opening.read(cx) {
            Opening {
                open: was, since, ..
            } if *was == open => *since,
            _ => {
                opening.update(cx, |opening, _| {
                    opening.open = open;
                    opening.since = Some(now);
                    opening.shut = None;
                    opening.moved = None;
                });
                Some(now)
            }
        };
        let Some(since) = since else {
            return Pop {
                scale: scale_pop(cx),
                opacity: 0.,
                shown: false,
                moved: None,
            };
        };
        let duration = if open { tokens::ENTER } else { tokens::EXIT };
        let elapsed = now.saturating_duration_since(since);
        let done = elapsed >= duration || (open && at_once);
        let from = scale_pop(cx);
        let moved = opening.read(cx).moved.clone();
        if !done && opening.read(cx).by.moves() && !moved.as_ref().is_some_and(Popping::is_settled)
        {
            let moved = moved.unwrap_or_else(|| {
                let by = opening.read(cx).by.clone();
                let moved = Popping::new(open, since, from, off, by);
                opening.update(cx, |opening, _| opening.moved = Some(moved.clone()));
                moved
            });
            return Pop {
                scale: 1.,
                opacity: 1.,
                shown: true,
                moved: Some(moved),
            };
        }
        let eased = match done {
            true => 1.,
            false => tokens::EASE_OUT.sample(elapsed.as_secs_f32() / duration.as_secs_f32()),
        };
        // Shut, it is there for the frame that draws it so, and gone the next: a browser says an animation has ended in
        // the frame that ends it, and what hears it takes the overlay away after that. Drawn first long after, it is
        // gone at once: nothing of it would show. The scene has shown that frame itself, where it moved it.
        let shown = match done && !open {
            true if moved.is_some_and(|moved| moved.is_over()) => false,
            true => {
                let shut = opening.update(cx, |opening, _| *opening.shut.get_or_insert(now));
                now <= shut && elapsed < duration + A_FRAME
            }
            false => true,
        };
        if !done || (shown && !open) {
            window.request_animation_frame();
            #[cfg(any(test, feature = "test-support"))]
            if done {
                SHUT.set(SHUT.get() + 1);
            }
        }
        let openness = if open { eased } else { 1. - eased };
        Pop {
            scale: from + (1. - from) * openness,
            opacity: openness,
            shown,
            moved: None,
        }
    }

    /// `child`, which fills where it is laid out, popping about `origin`, a share of its box. Its opacity is `child`'s own to
    /// draw ([`Pop::opacity`]).
    pub fn draw(&self, child: impl IntoElement, origin: Point<f32>) -> Popped {
        Popped::new(child, self.moved.clone(), self.scale, origin)
    }

    /// `child`, which fades as it does and stays as large.
    pub fn fade(&self, child: impl IntoElement) -> Popped {
        let moved = self.moved.as_ref().map(Popping::fading);
        Popped::new(child, moved, 1., point(0.5, 0.5))
    }

    /// What the scene moves what grows with it with, and what only fades with it.
    pub fn moved_by(&self) -> (Option<LoopMotion>, Option<LoopMotion>) {
        let moved = self.moved.as_ref();
        (
            moved.map(|moved| moved.motion().clone()),
            moved.map(|moved| moved.fading().motion().clone()),
        )
    }

    /// Gone where it is drawn shut and that has been heard ([`hearing_shut`]), as Radix's select has its list: its menus go
    /// the frame after.
    pub(crate) fn heard(self) -> Pop {
        #[cfg(any(test, feature = "test-support"))]
        if self.opacity == 0. && SHUT_HEARD.get() {
            return Pop {
                shown: false,
                ..self
            };
        }
        self
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static SHUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SHUT_HEARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `draw` with a select's list drawn shut gone ([`Pop::heard`]), as a page's is once it has heard that the animation
/// ended, before any other frame: a play that looks for what the list covered finds it then.
#[cfg(any(test, feature = "test-support"))]
pub fn hearing_shut<R>(draw: impl FnOnce() -> R) -> R {
    SHUT_HEARD.set(true);
    let drawn = draw();
    SHUT_HEARD.set(false);
    drawn
}

/// How often something was drawn shut, there for that frame alone ([`Pop`]), since this was last asked: its animation
/// has ended, and what hears that has yet to.
#[cfg(any(test, feature = "test-support"))]
pub fn take_shut() -> usize {
    SHUT.take()
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::Duration,
    };

    use althar_tokens as tokens;
    use gpui_kit::{
        Context, InteractiveElement, IntoElement, Modifiers, MouseButton, ParentElement, Render,
        Styled, TestAppContext, TestDispatcher, VisualTestContext, Window, div, point, px,
    };

    use super::{Pop, hearing_shut, press_scale, scaled};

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
        pop: Rc<RefCell<Option<Pop>>>,
    }

    impl Render for Overlay {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut pop = Pop::sample("menu", self.open.get(), window, cx);
            // Where the scene has it by now, where that moves it.
            if let Some(motion) = pop.moved_by().0 {
                let pose = motion.at(super::now(cx));
                (pop.scale, pop.opacity) = (pose.scale.x, pose.opacity);
            }
            self.pop.replace(Some(pop));
            div()
        }
    }

    #[test]
    fn an_overlay_pops_open_and_shuts() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let open = Rc::new(Cell::new(true));
        let pop: Rc<RefCell<Option<Pop>>> = Rc::default();
        let (_, cx) = app.add_window_view(|_, _| Overlay {
            open: open.clone(),
            pop: pop.clone(),
        });
        let now = |pop: &Rc<RefCell<Option<Pop>>>| pop.borrow().clone().expect("drawn");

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

        // The frame that ends it draws it shut, as a browser's does, and the next is without it.
        open.set(true);
        frame(cx);
        after(tokens::ENTER, cx);
        open.set(false);
        frame(cx);
        after(tokens::EXIT, cx);
        assert_eq!((now(&pop).shown, now(&pop).opacity), (true, 0.));
        // A select's is gone in a frame drawn at the same time, once it is heard to have ended.
        assert!(now(&pop).heard().shown);
        hearing_shut(|| assert!(!now(&pop).heard().shown));
        after(Duration::from_millis(16), cx);
        assert!(!now(&pop).shown);
    }
}
