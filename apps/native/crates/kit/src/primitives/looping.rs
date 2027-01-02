//! A CSS animation that runs for ever (`animation: <name> <period> infinite`): where it is in its round, from when the
//! part was first drawn, as a CSS animation starts when its element appears, on the app's clock so a test steps it
//! (`foundations::loops`, which holds it at its start while the gallery captures). A part that loops asks for the next
//! frame while it's drawn. With less motion nothing loops, and the part shows the still form its module gives.

use std::time::Duration;

use gpui_kit::{App, ElementId, LoopPose, Window, point};

use crate::foundations::loops;

/// How far through its round the loop `id` is, from 0 to 1; `None` with less motion.
pub(crate) fn looping(
    id: &ElementId,
    period: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Option<f32> {
    if cx.reduce_motion() {
        return None;
    }
    // Held at its start while the gallery captures, as the web's capture leaves an infinite animation.
    Some(loops::phase(id.clone(), period, window, cx))
}

/// A loop scaled and faded about its middle, `at` giving both at a share of a round, as the scene moves it.
pub(crate) fn posed(
    at: impl Fn(f32) -> (f32, f32) + 'static,
) -> impl Fn(f32) -> LoopPose + 'static {
    move |share| {
        let (scale, opacity) = at(share);
        LoopPose {
            scale: point(scale, scale),
            opacity,
            ..LoopPose::default()
        }
    }
}

/// A keyframe's value at `at` (0 to 1) between keyframes at the offsets given, each stretch eased by `ease` as CSS's
/// `animation-timing-function` eases each keyframe's.
pub(crate) fn keyframes(at: f32, frames: &[(f32, f32)], ease: impl Fn(f32) -> f32) -> f32 {
    let mut before = frames[0];
    for &after in &frames[1..] {
        if at <= after.0 {
            let span = after.0 - before.0;
            let progress = if span <= 0. {
                1.
            } else {
                (at - before.0) / span
            };
            return before.1 + (after.1 - before.1) * ease(progress);
        }
        before = after;
    }
    before.1
}

#[cfg(test)]
mod tests {
    use super::keyframes;

    #[test]
    fn eases_each_stretch_between_its_keyframes() {
        let frames = [(0., 0.6), (0.7, 1.7), (1., 1.7)];
        let linear = |progress: f32| progress;
        assert_eq!(keyframes(0., &frames, linear), 0.6);
        assert!((keyframes(0.35, &frames, linear) - 1.15).abs() < 1e-6);
        assert_eq!(keyframes(0.7, &frames, linear), 1.7);
        assert_eq!(keyframes(0.9, &frames, linear), 1.7);
    }
}
