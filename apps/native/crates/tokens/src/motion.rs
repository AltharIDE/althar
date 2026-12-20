//! Springs, for motion that settles as a thing let go does: the kit's (packages/ui/src/lib/motion/spring.ts). The
//! kit's own springs are [`crate::springs`], and tokens.css carries each as the `linear()` that [`spring_easing`]
//! samples ([`crate::EASE_MOVE`], [`crate::EASE_SLIDE`]); the tests hold the two the same.
//!
//! What moves on screen runs on a sampled curve, never on [`spring`] itself: Chromium runs the `linear()`, which is
//! straight between its samples and so a hundredth off the spring near its start. A spring the kit doesn't have yet
//! is made the same way, `Spring::new(response, damping).easing(points)`, and run on that.

use std::time::Duration;

use crate::LinearPoint;

/// Past this many ms a spring is taken as settled.
const SETTLED: f64 = 10_000.0;

/// A spring from 0 to 1, `ms` after it was let go, as Apple describes one: `response` is how long a swing takes in
/// seconds; `damping` 1 settles without passing the end, lower swings past it and back. This is what a curve is
/// sampled from and how long it runs is worked out from; never paint with it (see the module's doc).
pub fn spring(ms: f64, response: f64, damping: f64) -> f64 {
    if ms <= 0.0 {
        return 0.0;
    }
    if ms >= SETTLED {
        return 1.0;
    }
    let t = ms / 1000.0;
    let w = std::f64::consts::TAU / response;
    if damping >= 1.0 {
        return 1.0 - (-w * t).exp() * (1.0 + w * t);
    }
    let wd = w * (1.0 - damping * damping).sqrt();
    1.0 - (-damping * w * t).exp() * ((wd * t).cos() + (damping * w / wd) * (wd * t).sin())
}

/// How long a spring takes to settle, in ms, as the kit times its `linear()`: until its swing is a thousandth of
/// the way.
pub fn settles_in(response: f64, damping: f64) -> u32 {
    let w = std::f64::consts::TAU / response;
    (1000.0_f64.ln() / (damping.min(1.0) * w) * 1000.0).round() as u32
}

/// A spring as the kit writes one for the compositor: a `linear()` through its value at even steps over the time it
/// takes to settle, the last exactly 1, each rounded to four places as the kit writes them; and that time.
pub struct SpringEasing {
    pub points: Vec<LinearPoint>,
    pub duration: Duration,
}

impl SpringEasing {
    /// How far along the change is at `t` of its duration, as Chromium runs the `linear()`.
    pub fn sample(&self, t: f32) -> f32 {
        crate::easing::linear(&self.points, t)
    }
}

/// spring.ts's `springEasing`.
pub fn spring_easing(response: f64, damping: f64, points: usize) -> SpringEasing {
    let duration = settles_in(response, damping);
    let points = (0..=points)
        .map(|i| {
            let input = i as f64 / points as f64;
            let output = if i == points {
                1.0
            } else {
                let value = spring(f64::from(duration) * input, response, damping);
                (value * 10_000.0).round() / 10_000.0
            };
            LinearPoint::new(input as f32, output as f32)
        })
        .collect();
    SpringEasing {
        points,
        duration: Duration::from_millis(u64::from(duration)),
    }
}

/// A spring, by what makes it: how long a swing takes in seconds, and how much it is damped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub response: f64,
    pub damping: f64,
}

impl Spring {
    pub const fn new(response: f64, damping: f64) -> Spring {
        Spring { response, damping }
    }

    /// How long it takes to settle, which is how long the kit runs its `linear()`.
    pub fn duration(&self) -> Duration {
        Duration::from_millis(u64::from(settles_in(self.response, self.damping)))
    }

    /// The kit's `linear()` of it, sampled at `points` steps: what to run it on.
    pub fn easing(&self, points: usize) -> SpringEasing {
        spring_easing(self.response, self.damping, points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_still_and_settles_at_its_place() {
        assert_eq!(spring(0.0, 0.3, 0.8), 0.0);
        assert_eq!(spring(-5.0, 0.3, 0.8), 0.0);
        assert_eq!(spring(SETTLED, 0.3, 0.8), 1.0);
        // Under-damped, it passes its place and comes back; critically damped, it never passes it.
        let swing = (1..2000)
            .map(|ms| spring(f64::from(ms), 0.3, 0.6))
            .fold(0.0, f64::max);
        assert!(swing > 1.0);
        let still = (1..2000)
            .map(|ms| spring(f64::from(ms), 0.3, 1.0))
            .fold(0.0, f64::max);
        assert!(still <= 1.0);
    }

    #[test]
    fn samples_as_the_kit_does() {
        let made = Spring::new(0.314, 0.85).easing(24);
        assert_eq!(made.duration, Duration::from_millis(406));
        assert_eq!(made.points.len(), 25);
        assert_eq!(made.points[0], LinearPoint::new(0.0, 0.0));
        assert_eq!(made.points[24], LinearPoint::new(1.0, 1.0));
        // Straight between its samples, as the `linear()` is run.
        let (a, b) = (made.points[1], made.points[2]);
        let half = (a.input + b.input) / 2.0;
        assert!((made.sample(half) - (a.output + b.output) / 2.0).abs() < 1e-6);
    }
}
