//! Springs, for motion that settles as a thing let go does: the kit's (packages/ui/src/lib/motion/spring.ts),
//! as a value over time and as an easing. The kit's own springs are [`crate::springs`]; tokens.css carries each as
//! the `linear()` that [`spring_easing`] samples, and the tests hold the two the same.

use std::time::Duration;

/// Past this many ms a spring is taken as settled.
const SETTLED: f64 = 10_000.0;

/// A spring from 0 to 1, `ms` after it was let go, as Apple describes one: `response` is how long a swing takes in
/// seconds; `damping` 1 settles without passing the end, lower swings past it and back.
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

/// A spring as the kit writes one for the compositor: its value at `points` even steps over the time it takes to
/// settle, the last exactly 1, each rounded to four places as its `linear()` is; and that time.
pub struct SpringEasing {
    pub values: Vec<f32>,
    pub duration: Duration,
}

/// spring.ts's `springEasing`.
pub fn spring_easing(response: f64, damping: f64, points: usize) -> SpringEasing {
    let duration = settles_in(response, damping);
    let values = (0..=points)
        .map(|i| {
            if i == points {
                return 1.0;
            }
            let value = spring(
                f64::from(duration) * i as f64 / points as f64,
                response,
                damping,
            );
            ((value * 10_000.0).round() / 10_000.0) as f32
        })
        .collect();
    SpringEasing {
        values,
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

    /// Where it is `ms` after it was let go.
    pub fn at(&self, ms: f64) -> f32 {
        spring(ms, self.response, self.damping) as f32
    }

    /// How long it takes to settle, which is how long the kit runs its `linear()`.
    pub fn duration(&self) -> Duration {
        Duration::from_millis(u64::from(settles_in(self.response, self.damping)))
    }

    /// Where it is at `t` of [`Spring::duration`], from 0 to 1 and exactly 1 from the end on: the curve the kit's
    /// `linear()` samples, unsampled.
    pub fn sample(&self, t: f32) -> f32 {
        if t >= 1.0 {
            return 1.0;
        }
        self.at(f64::from(settles_in(self.response, self.damping)) * f64::from(t))
    }

    /// The kit's `linear()` of it, sampled at `points` steps.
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
        let made = spring_easing(0.314, 0.85, 24);
        assert_eq!(made.duration, Duration::from_millis(406));
        assert_eq!(made.values.len(), 25);
        assert_eq!(made.values[0], 0.0);
        assert_eq!(made.values[24], 1.0);
        let spring = Spring::new(0.314, 0.85);
        assert_eq!(spring.duration(), made.duration);
        for (i, value) in made.values.iter().enumerate() {
            assert!((spring.sample(i as f32 / 24.0) - value).abs() < 1e-4);
        }
    }
}
