//! What goes round and round for as long as it is shown (an arc round a mark, the light's drift), as a CSS animation
//! with `infinite` does: each from where it was first drawn, on the app's clock, and still with less motion.
//!
//! The web's capture leaves an infinite animation at its start (conformance/README.md, "The values"), so a case shows
//! where it settles; the gallery holds every loop at its start the same way while it captures ([`hold`]), and a loop
//! held asks for no frames, so the window can settle.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gpui_kit::{App, ElementId, EntityId, Window, WindowId};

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

/// How often what moves steps where the processor draws it with Althar's light in view, which fills much of the window with
/// soft pictures over each other.
pub(super) const LIT: Duration = Duration::from_millis(90);

static SOFTWARE: OnceLock<bool> = OnceLock::new();

thread_local! {
    /// The windows whose light drifts, for as long as it does ([`lit`]).
    static LIGHTS: RefCell<Vec<(WindowId, Weak<()>)>> = const { RefCell::new(Vec::new()) };
}

/// Says that a light drifts in `window`, for as long as what it gives is held.
pub(super) fn lit(window: &Window) -> Rc<()> {
    let light = Rc::new(());
    let id = window.window_handle().window_id();
    LIGHTS.with_borrow_mut(|lights| {
        lights.retain(|(_, light)| light.strong_count() > 0);
        lights.push((id, Rc::downgrade(&light)));
    });
    light
}

fn is_lit(window: &Window) -> bool {
    let id = window.window_handle().window_id();
    LIGHTS.with_borrow(|lights| {
        (lights.iter()).any(|(on, light)| *on == id && light.strong_count() > 0)
    })
}

/// The least time between two frames of what the scene moves alone ([`super::looped`]): 30 a second, less what they come
/// early by, which its slow drifts and small wheels need no more than; 9 where the processor draws them, as each frame then
/// draws the window whole, some 25 ms of it, or twice that with Althar's light in view: what moves there steps as the light
/// does ([`LIT`]), as a frame for it alone would draw the light again.
pub fn pace(window: &Window) -> Duration {
    match (software(window), is_lit(window)) {
        (true, true) => LIT,
        (true, false) => Duration::from_millis(110),
        (false, _) => Duration::from_millis(28),
    }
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
mod lights {
    use super::{is_lit, lit};
    use crate::primitives::harness::{app, open};
    use gpui_kit::{IntoElement as _, div};

    #[test]
    fn a_window_is_lit_for_as_long_as_its_light_drifts() {
        let mut app = app();
        let cx = open(&mut app, |_, _| div().into_any_element());
        cx.update(|window, _| {
            assert!(!is_lit(window));
            let light = lit(window);
            assert!(is_lit(window));
            drop(light);
            assert!(!is_lit(window));
        });
    }
}
