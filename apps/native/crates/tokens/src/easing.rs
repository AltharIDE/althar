/// A timing curve, as CSS's `transition-timing-function` takes one: progress through the time in, how far along
/// the change is out. The kit's springs are `linear()` curves sampled from them ([`crate::EASE_MOVE`],
/// [`crate::EASE_SLIDE`]), and what moves runs on those, as Chromium does: a spring's own curve is a hundredth off
/// them near its start (`crate::motion`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    /// `cubic-bezier(x1, y1, x2, y2)`.
    CubicBezier(CubicBezier),
    /// `linear(…)`: straight lines between its points, as CSS draws one.
    Linear(&'static [LinearPoint]),
}

impl Easing {
    /// How far along the change is at `t`, from 0 at the start to 1 at the end; a spring's curve passes 1 and comes
    /// back.
    pub fn sample(&self, t: f32) -> f32 {
        match self {
            Easing::CubicBezier(curve) => curve.sample(t),
            Easing::Linear(points) => linear(points, t),
        }
    }
}

/// A point of a `linear()` easing: `input` is progress through the time, `output` how far along the change is.
/// The generator writes them as CSS reads a `linear()` (CSS Easing 2): an input the CSS leaves out spaced evenly
/// between those around it, the first 0 and the last 1 where they are left out, and none less than one before it,
/// so two points may share an input, which jumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearPoint {
    pub input: f32,
    pub output: f32,
}

impl LinearPoint {
    pub const fn new(input: f32, output: f32) -> LinearPoint {
        LinearPoint { input, output }
    }
}

/// A `linear()` easing's output at `t`, step for step as CSS Easing 2 has it: the line through the last point at or
/// before `t` and the one after, so it goes on along its first or last line outside them.
pub(crate) fn linear(points: &[LinearPoint], t: f32) -> f32 {
    match points {
        [] => t,
        [only] => only.output,
        _ => {
            let at = points
                .iter()
                .rposition(|point| point.input <= t)
                .unwrap_or(0)
                .min(points.len() - 2);
            let (a, b) = (points[at], points[at + 1]);
            if a.input == b.input {
                return b.output;
            }
            a.output + (t - a.input) / (b.input - a.input) * (b.output - a.output)
        }
    }
}

/// A cubic Bézier from (0, 0) to (1, 1), solved for its x as Chromium solves one (ui/gfx's `CubicBezier`): a few
/// steps of Newton's method, then bisection where they stall, and past either end on along its slope there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    points: [f32; 4],
    // The polynomial's coefficients, x(t) = ((ax t + bx) t + cx) t and so for y, and its slope past each end: kept
    // beside the points they are worked out from, so neither is changed without the other.
    ax: f64,
    bx: f64,
    cx: f64,
    ay: f64,
    by: f64,
    cy: f64,
    start_slope: f64,
    end_slope: f64,
}

/// How close to x a solution must be. Chromium's.
const EPSILON: f64 = 1e-7;

impl CubicBezier {
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> CubicBezier {
        let (px1, py1, px2, py2) = (x1 as f64, y1 as f64, x2 as f64, y2 as f64);
        let cx = 3.0 * px1;
        let bx = 3.0 * (px2 - px1) - cx;
        let cy = 3.0 * py1;
        let by = 3.0 * (py2 - py1) - cy;
        let start_slope = if px1 > 0.0 {
            py1 / px1
        } else if py1 == 0.0 && px2 > 0.0 {
            py2 / px2
        } else if py1 == 0.0 && py2 == 0.0 {
            1.0
        } else {
            0.0
        };
        let end_slope = if px2 < 1.0 {
            (py2 - 1.0) / (px2 - 1.0)
        } else if py2 == 1.0 && px1 < 1.0 {
            (py1 - 1.0) / (px1 - 1.0)
        } else if py2 == 1.0 && py1 == 1.0 {
            1.0
        } else {
            0.0
        };
        CubicBezier {
            points: [x1, y1, x2, y2],
            ax: 1.0 - cx - bx,
            bx,
            cx,
            ay: 1.0 - cy - by,
            by,
            cy,
            start_slope,
            end_slope,
        }
    }

    /// Its control points, as `cubic-bezier()` takes them: x1, y1, x2, y2.
    pub const fn points(&self) -> [f32; 4] {
        self.points
    }

    pub fn sample(&self, t: f32) -> f32 {
        let x = t as f64;
        if x < 0.0 {
            return (self.start_slope * x) as f32;
        }
        if x > 1.0 {
            return (1.0 + self.end_slope * (x - 1.0)) as f32;
        }
        let along = self.solve_x(x);
        (((self.ay * along + self.by) * along + self.cy) * along) as f32
    }

    fn x_at(&self, t: f64) -> f64 {
        ((self.ax * t + self.bx) * t + self.cx) * t
    }

    fn slope_x_at(&self, t: f64) -> f64 {
        (3.0 * self.ax * t + 2.0 * self.bx) * t + self.cx
    }

    /// The t at which the curve's x is `x`.
    fn solve_x(&self, x: f64) -> f64 {
        let mut t = x;
        for _ in 0..4 {
            let off = self.x_at(t) - x;
            if off.abs() < EPSILON {
                return t;
            }
            let slope = self.slope_x_at(t);
            if slope.abs() < 1e-6 {
                break;
            }
            t -= off / slope;
        }
        // Newton's method stalled, or wandered: halve the span that holds x until it is close enough. Fifty-odd
        // halvings exhaust an f64, so the bound only guards against a curve that never gets there.
        let (mut low, mut high) = (0.0, 1.0);
        t = x;
        for _ in 0..64 {
            let at = self.x_at(t);
            if (at - x).abs() < EPSILON {
                break;
            }
            if x > at {
                low = t;
            } else {
                high = t;
            }
            t = low + (high - low) * 0.5;
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: f32, want: f64) {
        assert!((f64::from(got) - want).abs() < 1e-4, "{got} is not {want}");
    }

    // Each curve at 0.1, 0.25, 0.5, 0.75 and 0.9, found by bisecting the Bézier's x in f64 two hundred times.
    const KNOWN: [(&str, [f32; 4], [f64; 5]); 4] = [
        (
            "ease",
            [0.25, 0.1, 0.25, 1.0],
            [0.0947963, 0.4085106, 0.8024034, 0.9604590, 0.9943165],
        ),
        (
            "ease-in-out",
            [0.42, 0.0, 0.58, 1.0],
            [0.0197225, 0.1291619, 0.5, 0.8708381, 0.9802775],
        ),
        (
            "--ease-fold",
            [0.32, 0.72, 0.0, 1.0],
            [0.2698207, 0.7791312, 0.9548094, 0.9923487, 0.9989692],
        ),
        (
            "--ease-out",
            [0.23, 1.0, 0.32, 1.0],
            [0.3981241, 0.7753817, 0.9659826, 0.9973623, 0.9998654],
        ),
    ];

    #[test]
    fn solves_a_cubic_bezier_as_a_browser_does() {
        for (name, [x1, y1, x2, y2], outputs) in KNOWN {
            let curve = CubicBezier::new(x1, y1, x2, y2);
            assert_eq!(curve.points(), [x1, y1, x2, y2]);
            for (t, want) in [0.1, 0.25, 0.5, 0.75, 0.9].into_iter().zip(outputs) {
                let got = curve.sample(t);
                assert!(
                    (f64::from(got) - want).abs() < 1e-4,
                    "{name} at {t} is {got}, not {want}"
                );
            }
            close(curve.sample(0.0), 0.0);
            close(curve.sample(1.0), 1.0);
        }
    }

    #[test]
    fn goes_on_along_its_slope_past_either_end() {
        // `ease` leaves 0 at 0.1 / 0.25 and reaches 1 flat.
        let ease = CubicBezier::new(0.25, 0.1, 0.25, 1.0);
        close(ease.sample(-0.5), -0.2);
        close(ease.sample(1.5), 1.0);
        let linear = CubicBezier::new(0.0, 0.0, 1.0, 1.0);
        close(linear.sample(-0.25), -0.25);
        close(linear.sample(1.25), 1.25);
    }

    #[test]
    fn draws_a_linear_easing_between_its_points() {
        // linear(0, 0.25 75%, 1): an explicit stop at 75%.
        const STOPPED: Easing = Easing::Linear(&[
            LinearPoint::new(0.0, 0.0),
            LinearPoint::new(0.75, 0.25),
            LinearPoint::new(1.0, 1.0),
        ]);
        close(STOPPED.sample(0.0), 0.0);
        close(STOPPED.sample(0.375), 0.125);
        close(STOPPED.sample(0.75), 0.25);
        close(STOPPED.sample(0.875), 0.625);
        close(STOPPED.sample(1.0), 1.0);
        // And past its ends, on along its first and last lines.
        close(STOPPED.sample(-0.75), -0.25);
        close(STOPPED.sample(1.25), 1.75);
    }

    #[test]
    fn holds_and_jumps_where_two_points_share_an_input() {
        // linear(0, 0.3 50% 60%, 1): held at 0.3 from half way to 60%.
        const HELD: Easing = Easing::Linear(&[
            LinearPoint::new(0.0, 0.0),
            LinearPoint::new(0.5, 0.3),
            LinearPoint::new(0.6, 0.3),
            LinearPoint::new(1.0, 1.0),
        ]);
        close(HELD.sample(0.25), 0.15);
        close(HELD.sample(0.55), 0.3);
        close(HELD.sample(0.8), 0.65);
        // linear(0, 0.2 50%, 0.8 50%, 1): at 50% it has already jumped.
        const JUMP: Easing = Easing::Linear(&[
            LinearPoint::new(0.0, 0.0),
            LinearPoint::new(0.5, 0.2),
            LinearPoint::new(0.5, 0.8),
            LinearPoint::new(1.0, 1.0),
        ]);
        close(JUMP.sample(0.49), 0.196);
        close(JUMP.sample(0.5), 0.8);
        close(JUMP.sample(0.75), 0.9);
    }
}
