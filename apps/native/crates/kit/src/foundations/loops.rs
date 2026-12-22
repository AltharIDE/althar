//! What goes round and round for as long as it is shown (an arc round a mark, the light's drift), as a CSS animation
//! with `infinite` does: each from where it was first drawn, on the app's clock, and still with less motion.
//!
//! The web's capture leaves an infinite animation at its start (conformance/README.md, "The values"), so a case shows
//! where it settles; the gallery holds every loop at its start the same way while it captures ([`hold`]), and a loop
//! held asks for no frames, so the window can settle.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use gpui_kit::{App, ElementId, Window};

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

/// How long the loop `id` has run: since it was first drawn, on the app's clock (so a test's clock moves it); zero
/// while loops are held, or with less motion. While it runs, it asks for the next frame.
pub fn running(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Duration {
    if held() || cx.reduce_motion() {
        return Duration::ZERO;
    }
    let now: Instant = cx.background_executor().now();
    let first = window.use_keyed_state((id.into(), "loop"), cx, |_, _| now);
    if !SAMPLED.load(Ordering::Relaxed) {
        window.request_animation_frame();
    }
    now.saturating_duration_since(*first.read(cx))
}

/// How far through its round the loop `id` is, from 0 to 1, a round taking `round`.
pub fn phase(id: impl Into<ElementId>, round: Duration, window: &mut Window, cx: &mut App) -> f32 {
    let ran = running(id, window, cx);
    (ran.as_secs_f64() / round.as_secs_f64()).fract() as f32
}
