//! What goes round and round for as long as it is shown (an arc round a mark, the light's drift), as a CSS animation
//! with `infinite` does: each from where it was first drawn, on the app's clock, and still with less motion.
//!
//! The web's capture leaves an infinite animation at its start (conformance/README.md, "The values"), so a case shows
//! where it settles; the gallery holds every loop at its start the same way while it captures ([`hold`]), and a loop
//! held asks for no frames, so the window can settle.

use std::{
    cell::RefCell,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gpui_kit::{AnyWindowHandle, App, ElementId, EntityId, Window};

static HELD: AtomicBool = AtomicBool::new(false);
static SAMPLED: AtomicBool = AtomicBool::new(false);
static UNSEEN: AtomicBool = AtomicBool::new(false);

/// Holds every loop at its start from now on, or lets them go again.
pub fn hold(held: bool) {
    HELD.store(held, Ordering::Relaxed);
}

/// Lets loops run without asking for frames, or ask again: while the gallery samples motion, which draws a frame
/// every 1/60 s itself and settles once all but the loops are still, as the web's motion capture does.
pub fn sample(sampled: bool) {
    SAMPLED.store(sampled, Ordering::Relaxed);
}

/// Whether loops run without asking for frames, while the gallery samples motion ([`sample`]).
pub fn sampled() -> bool {
    SAMPLED.load(Ordering::Relaxed)
}

/// Says that nothing drawn so far is seen, or that it is from now on: the gallery draws a story more than once before
/// its first frame, as native learns where things are from the frame before, which a browser asks of its layout. What
/// changes between those starts no transition, as a style that changes before it was ever drawn starts none.
pub fn unseen(unseen: bool) {
    UNSEEN.store(unseen, Ordering::Relaxed);
}

/// Whether something drawn is seen yet ([`unseen`]).
pub fn seen() -> bool {
    !UNSEEN.load(Ordering::Relaxed)
}

type Waiting = (AnyWindowHandle, Box<dyn FnOnce(&mut Window, &mut App)>);

thread_local! {
    static AFTER_SEEN: RefCell<Vec<Waiting>> = const { RefCell::new(Vec::new()) };
}

/// Does `what` once what is drawn now has been seen, as the web's effect runs once a component is on the page: what it
/// changes eases from what was drawn. That is as soon as this draw is done, or, while nothing drawn is seen
/// ([`unseen`]), when the gallery says it is ([`run_after_seen`]).
pub fn after_seen(
    window: &mut Window,
    cx: &mut App,
    what: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    if seen() {
        window.defer(cx, what);
    } else {
        let handle = window.window_handle();
        AFTER_SEEN.with_borrow_mut(|waiting| waiting.push((handle, Box::new(what))));
    }
}

/// Does what waited for this window to be seen ([`after_seen`]), and forgets what other windows left; whether there
/// was any to do, for the window to be drawn again.
pub fn run_after_seen(window: &mut Window, cx: &mut App) -> bool {
    let handle = window.window_handle();
    let waiting = AFTER_SEEN.take();
    let mut ran = false;
    for (_, what) in waiting.into_iter().filter(|(of, _)| *of == handle) {
        what(window, cx);
        ran = true;
    }
    ran
}

/// Over how long what changed now is eased: `duration`, or no time where nothing drawn was seen ([`unseen`]).
pub fn seen_over(duration: Duration) -> Duration {
    match seen() {
        true => duration,
        false => Duration::ZERO,
    }
}

/// Whether loops are held at their start.
pub fn held() -> bool {
    HELD.load(Ordering::Relaxed)
}

static SOFTWARE: OnceLock<bool> = OnceLock::new();

/// The least time between two frames of what the scene moves alone ([`super::looped`]): 30 a second, less what they come
/// early by, which its slow drifts and small wheels need no more than; 9 where the processor draws them, as each frame then
/// draws the window whole, some 25 ms of it, or twice that with Althar's light in view.
pub fn pace(window: &Window) -> Duration {
    Duration::from_millis(if software(window) { 110 } else { 28 })
}

/// How long words that come in wait for those after them, once some are shown: none with a graphics card; where the
/// processor draws the window they come some 13 times a second, for the same reason. Known once a loop or the window has
/// asked how it is drawn ([`drawn_by`]), and none until then.
pub fn words_wait() -> Option<Duration> {
    (SOFTWARE.get().copied().unwrap_or(false)).then(|| Duration::from_millis(75))
}

/// Finds out how `window` is drawn, for what is asked with no window ([`words_wait`]).
pub fn drawn_by(window: &Window) {
    software(window);
}

/// Whether the processor draws what the window shows, with no graphics card to: each frame costs it by how much there is to
/// fill.
pub(super) fn software(window: &Window) -> bool {
    *SOFTWARE.get_or_init(|| {
        let specs = window.gpu_specs();
        specs.is_some_and(|specs| specs.is_software_emulated)
    })
}

/// Asks for the next frame of a loop that is drawn anew for each, its view and those round it with it: 30 a second, which
/// is what a slow drift, a dash or a colour's round needs, and half what the display would have.
pub fn ask(window: &Window, cx: &App) {
    let view = window.current_view();
    // Less what a frame comes early by.
    let due = cx.background_executor().now() + Duration::from_millis(28);
    wait(window, view, due);
}

fn wait(window: &Window, view: EntityId, due: Instant) {
    // It never ends, so nothing waits for its end.
    crate::observe::moves_by_script();
    window.on_next_frame(
        move |window, cx| match cx.background_executor().now() < due {
            true => wait(window, view, due),
            false => cx.notify(view),
        },
    );
}

/// How long the loop `id` has run: since it was first drawn, on the app's clock (so a test's clock moves it); zero
/// while loops are held, or with less motion. While it runs, it asks for the next frame.
pub fn running(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Duration {
    if held() || cx.reduce_motion() {
        return Duration::ZERO;
    }
    let now: Instant = cx.background_executor().now();
    let first = first(id, window, cx);
    if !SAMPLED.load(Ordering::Relaxed) {
        ask(window, cx);
    }
    now.saturating_duration_since(first)
}

/// When the loop `id` was first drawn.
pub(super) fn first(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Instant {
    let now: Instant = cx.background_executor().now();
    *window
        .use_keyed_state((id.into(), "loop"), cx, |_, _| now)
        .read(cx)
}

/// How far through its round the loop `id` is, from 0 to 1, a round taking `round`.
pub fn phase(id: impl Into<ElementId>, round: Duration, window: &mut Window, cx: &mut App) -> f32 {
    let ran = running(id, window, cx);
    (ran.as_secs_f64() / round.as_secs_f64()).fract() as f32
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{Empty, TestAppContext};

    use super::{after_seen, run_after_seen, unseen};

    #[gpui_kit::test]
    fn what_waits_to_be_seen_is_done_once_it_is(app: &mut TestAppContext) {
        let (_, cx) = app.add_window_view(|_, _| Empty);
        let done = Rc::new(Cell::new(0));
        let count = |done: &Rc<Cell<i32>>| {
            let done = done.clone();
            move |_: &mut gpui_kit::Window, _: &mut gpui_kit::App| done.set(done.get() + 1)
        };
        cx.update(|window, cx| after_seen(window, cx, count(&done)));
        assert_eq!(done.get(), 1);
        unseen(true);
        cx.update(|window, cx| after_seen(window, cx, count(&done)));
        unseen(false);
        assert_eq!(done.get(), 1);
        assert!(cx.update(run_after_seen));
        assert_eq!(done.get(), 2);
        assert!(!cx.update(run_after_seen));
    }
}
