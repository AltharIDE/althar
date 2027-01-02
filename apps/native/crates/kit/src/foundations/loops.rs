//! What goes round and round for as long as it is shown (an arc round a mark, the light's drift), as a CSS animation
//! with `infinite` does: each from where it was first drawn, on the app's clock, and still with less motion.
//!
//! The web's capture leaves an infinite animation at its start (conformance/README.md, "The values"), so a case shows
//! where it settles; the gallery holds every loop at its start the same way while it captures ([`hold`]), and a loop
//! held asks for no frames, so the window can settle.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gpui_kit::{App, ElementId, EntityId, Window};

static HELD: AtomicBool = AtomicBool::new(false);
static SAMPLED: AtomicBool = AtomicBool::new(false);
static UNSEEN: AtomicBool = AtomicBool::new(false);
static EACH: AtomicBool = AtomicBool::new(false);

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

/// Says that each frame is drawn anew and read as it is drawn, as the gallery's captures are, and never shown: the scene
/// moves nothing on from there.
pub fn draws_each() {
    EACH.store(true, Ordering::Relaxed);
}

/// Whether each frame is drawn anew and read so ([`draws_each`]).
pub fn each_is_drawn() -> bool {
    EACH.load(Ordering::Relaxed)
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

static SOFTWARE: OnceLock<bool> = OnceLock::new();

/// The least time between two frames of what the scene moves alone ([`super::looped`]): 60 a second, less what they come
/// early by, as smooth as a browser's; 9 where the processor draws them, as each frame then
/// draws the window whole, some 25 ms of it, or twice that with Althar's light in view.
pub fn pace(window: &Window) -> Duration {
    Duration::from_millis(if software(window) { 110 } else { 14 })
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

/// Asks for the next frame of a loop that is drawn anew for each, its view and those round it with it: 60 a second, or 30
/// where the processor draws the window.
pub fn ask(window: &Window, cx: &App) {
    let view = window.current_view();
    // Less what a frame comes early by.
    let every = Duration::from_millis(if software(window) { 28 } else { 14 });
    let due = cx.background_executor().now() + every;
    wait(window, view, due);
}

fn wait(window: &Window, view: EntityId, due: Instant) {
    // It never ends, so nothing waits for its end.
    crate::observe::moves_by_script();
    crate::observe::on_endless_frame(window, move |window, cx| {
        match cx.background_executor().now() < due {
            true => wait(window, view, due),
            false => cx.notify(view),
        }
    });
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

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui_kit::{IntoElement as _, div};

    use crate::{
        harness::{app, open},
        observe::awaited_for_ever,
    };

    /// What a spec waits for to end leaves out a loop's frames, however many go by, and keeps any other's.
    #[test]
    fn a_loops_frame_is_told_from_one_of_what_ends() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            super::ask(window, cx);
            div().into_any_element()
        });
        for _ in 0..3 {
            cx.update(|window, cx| {
                let id = window.window_handle().window_id();
                assert!(awaited_for_ever(id) > 0);
                window.on_next_frame(|_, _| {});
                let all = awaited_for_ever(id);
                assert_eq!(window.simulate_next_frame(cx), all + 1);
            });
        }
    }
}
