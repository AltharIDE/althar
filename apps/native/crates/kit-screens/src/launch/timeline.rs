//! When each part of the opening moves, as pure functions of time (`screens/Launch/timeline.ts`), so what draws it only
//! draws what they say.
//!
//! A light rises off the window's bottom, from the middle out, on a slow spring, and sways a little while it stands. The
//! mark comes up out of it as a halftone: its dots rise out of the light, the base first, each on its own spring, and
//! settle in place. Then a few particles close in on the bore one after another, and the point grows there as they
//! arrive. The mark holds a moment, to be seen. Once what it opens onto is ready, the light sinks back from the edges in,
//! the dots fall back into it, the veil's paper goes, and what is behind arrives piece by piece
//! ([`arrive`](althar_kit::motion::arrive)).

use std::f64::consts::TAU;
use std::sync::LazyLock;

use althar_kit::foundations::halftone_mark::{BORE, Dot, POINT_RADIUS, jitter_of};
use althar_kit::foundations::light::COLUMNS;
use althar_tokens::motion::spring;

/// The light: when its middle starts up, how much later its edges do, and its spring.
const LIGHT: (f64, f64, f64, f64) = (40., 300., 1.05, 0.86);

/// The mark's dots: each starts at `START`, later by up to `SPREAD` the higher it sits and by up to `JITTER` more, from
/// `RISE` to `RISE + RISE_JITTER` units below its place and up to half `DRIFT` aside, and settles on its spring.
mod dots {
    pub const START: f64 = 160.;
    pub const SPREAD: f64 = 420.;
    pub const JITTER: f64 = 220.;
    pub const RISE: f64 = 8.;
    pub const RISE_JITTER: f64 = 6.;
    pub const DRIFT: f64 = 4.;
    pub const RESPONSE: f64 = 0.95;
    pub const DAMPING: f64 = 0.84;
}

/// The point's particles close in on the bore, one every `APART`, each over `LENGTH`; the point grows as they arrive.
mod particles {
    pub const START: f64 = 760.;
    pub const APART: f64 = 34.;
    pub const LENGTH: f64 = 420.;
}
const POINT_START: f64 = 1180.;
const POINT_LENGTH: f64 = 320.;

/// The earliest it opens: the mark set, and held a moment to be seen.
pub const SET: f64 = 1750.;
/// How long what it opens onto is ready before it opens, so it is drawn under the veil first.
pub const SETTLE: f64 = 120.;
/// How long the veil stays once it opens: the light, the mark and the paper are gone.
pub const THROUGH: f64 = 900.;
/// A time by which the mark is set, for drawing it so at once.
pub const SETTLED: f64 = 10_000.;

/// Opening.
mod open {
    /// The light sinks, the edges at once and the middle `SPREAD` later, each over `SINK`; then it is gone.
    pub const SPREAD: f64 = 140.;
    pub const SINK: f64 = 640.;
    pub const FADE_START: f64 = 360.;
    pub const FADE_LENGTH: f64 = 520.;
    /// The mark's dots fall back into the light, `DEPTH` units, the base first and the tip `FALL_SPREAD` later.
    pub const FALL_SPREAD: f64 = 180.;
    pub const FALL_LENGTH: f64 = 420.;
    pub const DEPTH: f64 = 9.;
    /// The veil's paper goes, and what is behind shows through it.
    pub const PAPER_START: f64 = 120.;
    pub const PAPER_LENGTH: f64 = 320.;
}

/// Opening at once, as with projects or with motion reduced: how long the mark stays, and how long it fades.
pub mod quick {
    pub const HOLD: f64 = 160.;
    pub const FADE: f64 = 220.;
}

/// How far along `[start, start + length]` time `t` is, from 0 to 1.
fn progress(t: f64, start: f64, length: f64) -> f64 {
    ((t - start) / length).clamp(0., 1.)
}

fn lerp(from: f64, to: f64, x: f64) -> f64 {
    from + (to - from) * x
}

fn ease_in_cubic(x: f64) -> f64 {
    x * x * x
}

fn ease_in_out_cubic(x: f64) -> f64 {
    match x < 0.5 {
        true => 4. * x * x * x,
        false => 1. - (-2. * x + 2.).powi(3) / 2.,
    }
}

/// How long since the opening began, `-1` where it hasn't.
fn since(t: f64, opened: Option<f64>) -> f64 {
    opened.map_or(-1., |opened| t - opened)
}

/// The light at a time: each column's height as a share of the light's and how far it has drifted aside in px, and how
/// strongly the light shows, and its grain.
pub struct LightAt {
    pub columns: Vec<(f64, f64)>,
    pub strength: f64,
    pub grain: f64,
}

/// The light at `t`, `opened` being when the opening began.
pub fn light_at(t: f64, opened: Option<f64>) -> LightAt {
    let since = since(t, opened);
    let (start, spread, response, damping) = LIGHT;
    let columns = (COLUMNS.iter())
        .map(|column| {
            let i = column.i as f64;
            let sunk =
                ease_in_out_cubic(progress(since, (1. - column.d) * open::SPREAD, open::SINK));
            let up = spring(t - (start + column.d * spread), response, damping);
            let sways = 1. + 0.04 * (t / 640. + i * 1.7).sin();
            (
                column.height * up * sways * (1. - sunk),
                9. * (t / 930. + i * 2.3).sin(),
            )
        })
        .collect();
    LightAt {
        columns,
        strength: 1. - ease_in_cubic(progress(since, open::FADE_START, open::FADE_LENGTH)),
        grain: 0.5
            * spring(t - 200., 1., 1.)
            * (1. - ease_in_out_cubic(progress(since, 80., 700.))),
    }
}

/// How strongly the veil's paper shows, on `cubic-bezier(0.33, 0, 0.67, 1)`.
pub fn paper_at(t: f64, opened: Option<f64>) -> f64 {
    1. - fading(progress(
        since(t, opened),
        open::PAPER_START,
        open::PAPER_LENGTH,
    ))
}

/// How strongly the veil shows `since` it opened at once.
pub fn quick_at(since: f64) -> f64 {
    1. - fading(progress(since, 0., quick::FADE))
}

fn fading(x: f64) -> f64 {
    static EASING: LazyLock<althar_tokens::CubicBezier> =
        LazyLock::new(|| althar_tokens::CubicBezier::new(0.33, 0., 0.67, 1.));
    f64::from(EASING.sample(x as f32))
}

/// Something of the mark to draw, in the mark's grid: where, how big, how strongly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speck {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub alpha: f64,
}

/// How far a part of the mark `down` the section (0 the tip, 1 the base) has fallen back into the light.
fn fall_of(down: f64, since: f64) -> f64 {
    ease_in_cubic(progress(
        since,
        (1. - down) * open::FALL_SPREAD,
        open::FALL_LENGTH,
    ))
}

/// A dot of the mark at `t`: none before it starts and once it is gone.
pub fn dot_at(dot: &Dot, t: f64, opened: Option<f64>) -> Option<Speck> {
    let after = dots::START + (1. - dot.down) * dots::SPREAD + dot.jitter[0] * dots::JITTER;
    let settled = spring(t - after, dots::RESPONSE, dots::DAMPING);
    if settled <= 0. {
        return None;
    }
    let fall = fall_of(dot.down, since(t, opened));
    let alpha = (settled * 2.5).clamp(0., 1.) * (1. - fall.sqrt());
    (alpha > 0.).then(|| Speck {
        x: dot.x + (1. - settled) * (dot.jitter[1] - 0.5) * dots::DRIFT,
        y: dot.y
            + (1. - settled) * (dots::RISE + dot.jitter[2] * dots::RISE_JITTER)
            + fall * open::DEPTH,
        r: dot.r * (0.35 + settled * 0.65).clamp(0., 1.),
        alpha,
    })
}

/// The point's particles: where each starts, round the bore, by its angle and how far.
pub static PARTICLES: LazyLock<Vec<(f64, f64)>> = LazyLock::new(|| {
    (0..11)
        .map(|i| (jitter_of(i, 5) * TAU, 3.2 + jitter_of(i, 6) * 2.4))
        .collect()
});

/// The point's particle `i` at `t`, closing in on the bore: none before it sets out and once it has arrived.
pub fn particle_at(i: usize, t: f64) -> Option<Speck> {
    let along = progress(
        t,
        particles::START + i as f64 * particles::APART,
        particles::LENGTH,
    );
    let (angle, far) = *PARTICLES.get(i)?;
    if along <= 0. || along >= 1. {
        return None;
    }
    let left = far * (1. - ease_in_out_cubic(along));
    Some(Speck {
        x: BORE.x + angle.cos() * left,
        y: BORE.y + angle.sin() * left,
        r: lerp(0.26, 0.12, along),
        alpha: (along * 4.).clamp(0., 1.),
    })
}

/// The point at `t`, grown as its particles arrive, falling with the dots about it once it opens.
pub fn point_at(t: f64, opened: Option<f64>) -> Option<Speck> {
    let grown = progress(t, POINT_START, POINT_LENGTH);
    if grown <= 0. {
        return None;
    }
    let fall = fall_of((BORE.y - 5.5) / 13.7, since(t, opened));
    Some(Speck {
        x: BORE.x,
        y: BORE.y + fall * open::DEPTH,
        r: POINT_RADIUS * grown,
        alpha: 1. - fall.sqrt(),
    })
}

#[cfg(test)]
mod tests {
    //! `tests/screens/Launch/launch.test.tsx`'s cases of the timeline.

    use althar_kit::foundations::halftone_mark::DOTS;

    use super::*;

    fn ends() -> (Dot, Dot) {
        let by = |one: &&Dot, other: &&Dot| one.down.total_cmp(&other.down);
        let base = DOTS.iter().max_by(by).expect("a dot");
        let tip = DOTS.iter().min_by(by).expect("a dot");
        (*base, *tip)
    }

    #[test]
    fn it_starts_with_no_light_and_no_mark() {
        assert!(
            light_at(0., None)
                .columns
                .iter()
                .all(|(height, _)| *height == 0.)
        );
        assert!(DOTS.iter().all(|dot| dot_at(dot, 0., None).is_none()));
        assert!((0..PARTICLES.len()).all(|i| particle_at(i, 0.).is_none()));
        assert_eq!(point_at(0., None), None);
    }

    #[test]
    fn its_dots_rise_out_of_the_light_the_base_first_and_are_set_before_it_may_open() {
        let (base, tip) = ends();
        let starts = dots::START + (1. - base.down) * dots::SPREAD + base.jitter[0] * dots::JITTER;
        let rising = dot_at(&base, starts + 60., None).expect("the base, rising");
        assert!(rising.y > base.y && rising.r < base.r);
        assert_eq!(dot_at(&tip, dots::START + 40., None), None);
        for dot in DOTS.iter() {
            let at = dot_at(dot, SET - 100., None).expect("a dot in place");
            assert_eq!(at.alpha, 1.);
            assert!((at.x - dot.x).abs() < 0.1 && (at.y - dot.y).abs() < 0.1);
        }
        let point = point_at(SET - 100., None).expect("the point");
        assert_eq!((point.x, point.y, point.r), (BORE.x, BORE.y, POINT_RADIUS));
    }

    #[test]
    fn its_particles_close_in_one_after_another_and_the_point_grows_as_they_arrive() {
        let far = |speck: Speck| (speck.x - BORE.x).hypot(speck.y - BORE.y);
        let early = particle_at(0, particles::START + 60.).expect("setting out");
        let later = particle_at(0, particles::START + 360.).expect("closing in");
        assert!(far(later) < far(early));
        assert_eq!(particle_at(0, particles::START + particles::LENGTH), None);
        let half = particles::START + particles::LENGTH / 2.;
        assert_eq!(particle_at(PARTICLES.len() - 1, half), None);
        assert_eq!(particle_at(PARTICLES.len(), particles::START + 200.), None);
        let growing = point_at(POINT_START + POINT_LENGTH / 2., None).expect("the point");
        assert!((growing.r - POINT_RADIUS / 2.).abs() < 1e-6);
    }

    #[test]
    fn opening_the_light_sinks_from_the_edges_in_and_the_dots_fall_back_into_it() {
        let (open, (base, tip)) = (2000., ends());
        let edge = |opened| light_at(open + 100., opened).columns[0].0;
        assert!(edge(Some(open)) < edge(None));
        let gone = open + THROUGH;
        let sunk = light_at(gone, Some(open));
        assert!(sunk.columns.iter().all(|(height, _)| height.abs() < 1e-9));
        assert_eq!((sunk.strength, paper_at(gone, Some(open))), (0., 0.));
        let fallen = |dot: &Dot| dot_at(dot, open + 200., Some(open)).map(|at| at.y - dot.y);
        assert!(fallen(&base).expect("falling") > fallen(&tip).expect("falling"));
        assert!(
            DOTS.iter()
                .all(|dot| dot_at(dot, gone, Some(open)).is_none())
        );
    }

    #[test]
    fn opening_at_once_only_the_veil_goes() {
        assert_eq!(quick_at(0.), 1.);
        assert!((quick_at(quick::FADE / 2.) - 0.5).abs() < 0.01);
        assert_eq!(quick_at(quick::FADE), 0.);
    }
}
