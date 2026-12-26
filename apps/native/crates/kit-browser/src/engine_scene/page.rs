//! The page the scene makes: what stands on it, as shapes and as the halftone they are first printed in, and where each dot
//! is as the engine comes. Pure numbers, in the units the drawing is designed in ([`WIDE`] by [`HIGH`]), so what draws it
//! only draws what they say.

use std::{sync::LazyLock, time::Duration};

use althar_kit::foundations::halftone_mark::{BORE, POINT_RADIUS, halftone, jitter_of};

/// The page inside its window, under the bar.
pub const WIDE: f32 = 420.;
pub const HIGH: f32 = 262.;
/// The window's bar, over the page.
pub const BAR: f32 = 34.;
/// The whole window.
pub const TALL: f32 = HIGH + BAR;

/// What a dot, or the shape it is part of, is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ink,
    /// The ink of smaller words.
    Quiet,
    /// Althar's cobalt.
    Live,
}

/// A line of words, a button or a picture's tile, round at its ends.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
    pub tone: Tone,
    /// How many rows of dots it is printed in.
    rows: usize,
}

const fn shape(x: f32, y: f32, w: f32, h: f32, tone: Tone, rows: usize) -> Shape {
    Shape {
        x,
        y,
        w,
        h,
        r: h / 2.,
        tone,
        rows,
    }
}

/// The page's words and buttons, top to bottom.
pub const SHAPES: [Shape; 10] = [
    shape(28., 19., 13., 13., Tone::Ink, 3),
    shape(258., 23., 30., 5., Tone::Quiet, 1),
    shape(298., 23., 30., 5., Tone::Quiet, 1),
    shape(342., 17., 50., 17., Tone::Ink, 4),
    shape(28., 62., 150., 13., Tone::Ink, 3),
    shape(28., 83., 112., 13., Tone::Ink, 3),
    shape(28., 111., 138., 5., Tone::Quiet, 1),
    shape(28., 123., 126., 5., Tone::Quiet, 1),
    shape(28., 135., 84., 5., Tone::Quiet, 1),
    shape(28., 153., 70., 20., Tone::Live, 5),
];

/// The three small pictures at the page's foot: where each is, and how round. They stay in halftone, as printed ones do.
pub const TILES: [(f32, f32, f32, f32); 3] = [
    (28., 192., 114., 50.),
    (153., 192., 114., 50.),
    (278., 192., 114., 50.),
];
pub const TILE_RADIUS: f32 = 8.;

/// Where the mark stands on the page: its middle, and px for each unit of its grid.
pub const MARK: (f32, f32) = (300., 110.);
pub const MARK_SCALE: f32 = 8.4;
/// The middle of the mark's section, in its own grid.
const MARK_MIDDLE: (f32, f32) = (12., 12.4);

/// Where a point of the mark's grid is on the page.
pub fn on_page(x: f64, y: f64) -> (f32, f32) {
    (
        MARK.0 + (x as f32 - MARK_MIDDLE.0) * MARK_SCALE,
        MARK.1 + (y as f32 - MARK_MIDDLE.1) * MARK_SCALE,
    )
}

/// What a dot is part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Shape,
    Tile,
    Mark,
    /// The point in the mark's bore, the last to come.
    Point,
}

#[derive(Clone, Copy, Debug)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub tone: Tone,
    pub of: Of,
    /// When it leaves the light, as a share of the download, and how far aside of its place, -1 to 1.
    at: f32,
    aside: f32,
}

/// How much of the download a dot is on its way for.
const WAY: f32 = 0.085;

/// How dark the picture of tile `n` is at `u`, `v` across and down it: hills, a sun over water, and a slope of light.
fn tone_of_tile(n: usize, u: f32, v: f32) -> f32 {
    match n {
        0 => {
            let far = 0.52 - 0.2 * (u * 5.2 + 0.4).sin();
            let near = 0.78 - 0.16 * (u * 6.4 + 2.6).sin();
            if v > near {
                1.
            } else if v > far {
                0.5
            } else {
                0.08
            }
        }
        1 => {
            let sun = ((u - 0.5) * 2.28).hypot(v - 0.42);
            if sun < 0.3 {
                0.95
            } else if v > 0.7 {
                0.62 - 0.4 * (u - 0.5).abs()
            } else {
                0.1
            }
        }
        _ => {
            let wave = ((u * 1.5 - v) * 6.6).sin() * 0.5 + 0.5;
            0.1 + 0.75 * wave * (0.45 + 0.55 * u)
        }
    }
}

/// Every dot of the page.
pub static DOTS: LazyLock<Vec<Dot>> = LazyLock::new(|| {
    let mut dots: Vec<(f32, f32, f32, Tone, Of)> = Vec::new();
    for one in &SHAPES {
        let step = one.h / one.rows as f32;
        // The least room between two dots of a single row, so words are lines of dots and not a bar.
        let step = step.max(4.4);
        let along = ((one.w - one.r * 0.6) / step).round().max(1.) as usize;
        for row in 0..one.rows {
            for col in 0..along {
                let x = one.x + (col as f32 + 0.5) * one.w / along as f32;
                let y = one.y + (row as f32 + 0.5) * one.h / one.rows as f32;
                // Round at its ends, as the shape is.
                let off = (one.x + one.r - x).max(x - (one.x + one.w - one.r)).max(0.);
                let up = (y - one.y - one.h / 2.).abs();
                if one.rows > 1 && off.hypot(up) > one.r {
                    continue;
                }
                let r = if one.rows == 1 { 1.75 } else { step * 0.41 };
                dots.push((x, y, r, one.tone, Of::Shape));
            }
        }
    }
    const PITCH: f32 = 4.6;
    for (n, (x, y, w, h)) in TILES.iter().enumerate() {
        let (cols, rows) = ((w / PITCH) as usize, (h / PITCH) as usize);
        for row in 0..rows {
            for col in 0..cols {
                let (u, v) = (
                    (col as f32 + 0.5) / cols as f32,
                    (row as f32 + 0.5) / rows as f32,
                );
                // Inside the tile's corners.
                let into = |at: f32, size: f32| (TILE_RADIUS - at.min(size - at)).max(0.);
                let (off, up) = (into(u * w, *w), into(v * h, *h));
                if off.hypot(up) > TILE_RADIUS - 1. {
                    continue;
                }
                let tone = tone_of_tile(n, u, v).clamp(0.04, 1.);
                let r = PITCH * 0.46 * tone.sqrt();
                dots.push((x + u * w, y + v * h, r, Tone::Ink, Of::Tile));
            }
        }
    }
    for dot in halftone(0.62) {
        let (x, y) = on_page(dot.x, dot.y);
        dots.push((x, y, dot.r as f32 * MARK_SCALE, Tone::Ink, Of::Mark));
    }
    let (x, y) = on_page(BORE.x, BORE.y);
    dots.push((
        x,
        y,
        POINT_RADIUS as f32 * MARK_SCALE,
        Tone::Live,
        Of::Point,
    ));
    (dots.into_iter().enumerate())
        .map(|(i, (x, y, r, tone, of))| {
            // The foot of the page first, its head last, each a little out of step with its neighbours; then the point.
            let last = 1. - WAY;
            let at = match of {
                Of::Point => last,
                _ => {
                    let up = 1. - (y / HIGH).clamp(0., 1.);
                    (up * 0.72 + jitter_of(i, 0) as f32 * 0.24 - 0.09).clamp(0., last - 0.03)
                }
            };
            Dot {
                x,
                y,
                r,
                tone,
                of,
                at,
                aside: jitter_of(i, 1) as f32 * 2. - 1.,
            }
        })
        .collect()
});

fn ease_out(x: f32) -> f32 {
    1. - (1. - x).powi(3)
}

/// Where a dot is once `share` of the engine is here, 0 to 1; none while it is in the light still.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Set {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub alpha: f32,
    /// How much of the light it has on it still, 1 as it leaves and 0 in its place.
    pub lit: f32,
}

impl Dot {
    /// With less motion it comes up where it is.
    pub fn set(&self, share: f32, still: bool) -> Option<Set> {
        let way = ((share - self.at) / WAY).min(1.);
        if way <= 0. {
            return None;
        }
        let eased = ease_out(way);
        let left = if still { 0. } else { 1. - eased };
        // It leaves the light at the page's foot, under its place, or comes from close below where that is high.
        let foot = (HIGH + 6. - self.y).min(96.);
        Some(Set {
            x: self.x + self.aside * 16. * left,
            y: self.y + foot * left,
            r: self.r * (1. - 0.3 * left),
            alpha: (way * 3.).min(1.),
            lit: 1. - eased,
        })
    }
}

/// How often the page is drawn again while it goes `speed` of its way a second: as often as a dot on its way has moved a point
/// or two, or a shape come up by a shade, and no more than each `least`; where the processor draws, a third as finely.
pub fn every(speed: f32, least: Duration) -> Duration {
    // A dot goes some 100 points in `WAY` of the download.
    let seen = if least > Duration::from_millis(50) {
        0.0045
    } else {
        0.0015
    };
    let every = Duration::from_secs_f32((seen / speed.max(1e-6)).min(0.6));
    every.max(least)
}

/// How whole what stands at `y` is once `share` of the engine is unpacked: from the page's head down, dots run together
/// into the words and the buttons they print.
pub fn whole(share: f32, y: f32) -> f32 {
    let down = (y / HIGH).clamp(0., 1.) * 0.6;
    let along = ((share - down) / 0.4).clamp(0., 1.);
    along * along * (3. - 2. * along)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there(share: f32) -> usize {
        (DOTS.iter())
            .filter(|dot| dot.set(share, false).is_some())
            .count()
    }

    #[test]
    fn it_comes_together_as_the_engine_does() {
        assert_eq!(there(0.), 0, "nothing before the first byte");
        let all = DOTS.len();
        assert!((400..1600).contains(&all), "{all} dots to paint in a frame");
        // A tenth in, some of it is there to see, and never less of it as more comes.
        assert!(there(0.11) * 20 > all, "{} of {all}", there(0.11));
        let mut before = 0;
        for percent in 0..=100 {
            let now = there(percent as f32 / 100.);
            assert!(now >= before);
            before = now;
        }
        assert_eq!(before, all);
        for dot in DOTS.iter() {
            let set = dot.set(1., false).expect("there");
            assert!((set.x - dot.x).abs() < 0.01 && (set.y - dot.y).abs() < 0.01);
            assert!(set.lit < 0.01 && set.r <= dot.r);
        }
    }

    #[test]
    fn the_point_is_the_last_to_come() {
        let point = DOTS.last().expect("the point");
        assert_eq!(point.of, Of::Point);
        assert!(DOTS[..DOTS.len() - 1].iter().all(|dot| dot.at < point.at));
    }

    #[test]
    fn with_less_motion_no_dot_travels() {
        for dot in DOTS.iter() {
            if let Some(set) = dot.set(dot.at + WAY / 3., true) {
                assert_eq!((set.x, set.y), (dot.x, dot.y));
            }
        }
    }

    #[test]
    fn everything_stands_on_the_page() {
        for dot in DOTS.iter() {
            assert!(dot.x - dot.r > 0. && dot.x + dot.r < WIDE);
            assert!(dot.y - dot.r > 0. && dot.y + dot.r < HIGH);
        }
    }

    #[test]
    fn it_is_drawn_as_often_as_it_is_seen_to_move() {
        let (card, none) = (Duration::from_millis(28), Duration::from_millis(110));
        let ms = |seconds: f32, least| (every(1. / seconds, least).as_secs_f32() * 1e3).round();
        // A download of a second, of a minute and of ten.
        assert_eq!(ms(1., card), 28.);
        assert_eq!(ms(60., card), 90.);
        assert_eq!(ms(60., none), 270.);
        assert_eq!(ms(600., none), 600.);
    }

    #[test]
    fn it_is_made_whole_from_its_head_down() {
        assert_eq!((whole(0., 0.), whole(0., HIGH)), (0., 0.));
        assert_eq!((whole(1., 0.), whole(1., HIGH)), (1., 1.));
        assert!(whole(0.5, 20.) > whole(0.5, 200.));
    }
}
