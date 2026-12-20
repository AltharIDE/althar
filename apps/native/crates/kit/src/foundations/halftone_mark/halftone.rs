//! `foundations/HalftoneMark/halftone.ts`: the mark as a halftone, as the README prints it (brand/banners/printed.html):
//! a lattice turned 15° about the section's middle, a dot wherever the lattice falls in the section and out of the
//! bore, each as big as the section is dark there, lit from the upper left, so the top tip is pale and the base heavy.
//! The lattice is coarser than the README's, so it holds at the launch's size. In the mark's 24 grid
//! ([`Logo`](crate::foundations::Logo)).

use std::sync::LazyLock;

/// A point of the grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

const fn at(x: f64, y: f64) -> Point {
    Point { x, y }
}

/// The section's corners, going round as `LOGO_SECTION` draws it; its faces run 0→1, 2→3 and 4→5, hollowed.
pub const CORNERS: [Point; 6] = [
    at(12.42, 5.53),
    at(19.89, 18.47),
    at(19.47, 19.2),
    at(4.53, 19.2),
    at(4.11, 18.47),
    at(11.58, 5.53),
];
pub const BORE: Point = at(12., 14.4);
pub const BORE_RADIUS: f64 = 1.8;
/// The point, solid in the bore, as large as the README prints it.
pub const POINT_RADIUS: f64 = 1.05;
pub const FACE_RADIUS: f64 = 15.36;

/// The middle of the circle that hollows the face from `from` to `to`: beyond it, away from the bore.
fn hollow_of(from: Point, to: Point) -> Point {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let length = dx.hypot(dy);
    let middle = at((from.x + to.x) / 2., (from.y + to.y) / 2.);
    let mut normal = at(-dy / length, dx / length);
    if normal.x * (middle.x - BORE.x) + normal.y * (middle.y - BORE.y) < 0. {
        normal = at(-normal.x, -normal.y);
    }
    let off = (FACE_RADIUS * FACE_RADIUS - (length / 2.).powi(2)).sqrt();
    at(middle.x + normal.x * off, middle.y + normal.y * off)
}

static HOLLOWS: LazyLock<[Point; 3]> =
    LazyLock::new(|| [0, 2, 4].map(|i| hollow_of(CORNERS[i], CORNERS[i + 1])));

/// Whether a point of the grid is in the section: in its corners' outline, out of each face's hollow, and out of the
/// bore.
pub fn in_section(x: f64, y: f64) -> bool {
    for i in 0..CORNERS.len() {
        let a = CORNERS[i];
        let b = CORNERS[(i + 1) % CORNERS.len()];
        // The corners go round clockwise on screen: inside is to the right of each edge.
        if (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x) < 0. {
            return false;
        }
    }
    if HOLLOWS
        .iter()
        .any(|o| (x - o.x).hypot(y - o.y) < FACE_RADIUS)
    {
        return false;
    }
    (x - BORE.x).hypot(y - BORE.y) > BORE_RADIUS
}

/// One dot of the halftone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    /// Its radius once set, in grid units.
    pub r: f64,
    /// How far down the section it is, 0 at the top tip to 1 at the base.
    pub down: f64,
    /// The same small unevenness every time, three ways, 0 to 1.
    pub jitter: [f64; 3],
}

/// 0 to 1, the same every time, for `i` and a stream `n`.
pub fn jitter_of(i: usize, n: usize) -> f64 {
    let v = ((i as f64) * 12.9898 + (n as f64) * 78.233 + 4.1).sin() * 43758.5453;
    v - v.floor()
}

/// The dots of a lattice `pitch` apart.
pub fn halftone(pitch: f64) -> Vec<Dot> {
    let angle = 15f64.to_radians();
    let (sa, ca) = angle.sin_cos();
    let reach = (10.5 / pitch).ceil() as i64 + 2;
    let mut dots = Vec::new();
    for a in -reach..reach {
        for b in -reach..reach {
            let (a, b) = (a as f64, b as f64);
            let x = 12. + (a * ca - b * sa) * pitch;
            let y = 12.9 + (a * sa + b * ca) * pitch;
            if !in_section(x, y) {
                continue;
            }
            let tone = (((y - 5.5) / 13.7) * 0.78
                + ((x - 12.).abs() / 8.) * 0.18
                + ((x - 12.) / 8.) * 0.1)
                .clamp(0.06, 1.);
            let i = dots.len();
            dots.push(Dot {
                x,
                y,
                r: (pitch / 2.) * tone.sqrt() * 1.08,
                down: ((y - 5.5) / 13.7).clamp(0., 1.),
                jitter: [jitter_of(i, 0), jitter_of(i, 1), jitter_of(i, 2)],
            });
        }
    }
    dots
}

/// The mark's dots, at the launch's pitch.
pub static DOTS: LazyLock<Vec<Dot>> = LazyLock::new(|| halftone(0.5));

#[cfg(test)]
mod tests {
    use super::{BORE, DOTS, in_section};

    /// What the web kit's `DOTS` has (halftone.ts, in Bun): how many, and the first and last.
    #[test]
    fn lays_the_dots_the_web_lays() {
        assert_eq!(DOTS.len(), WEB.0);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let first = DOTS[0];
        let last = DOTS[DOTS.len() - 1];
        assert!(close(first.x, WEB.1[0]) && close(first.y, WEB.1[1]) && close(first.r, WEB.1[2]));
        assert!(close(last.x, WEB.2[0]) && close(last.y, WEB.2[1]) && close(last.r, WEB.2[2]));
    }

    #[test]
    fn leaves_the_bore_and_the_hollows_empty() {
        assert!(!in_section(BORE.x, BORE.y));
        assert!(!in_section(12., 20.));
        assert!(in_section(DOTS[0].x, DOTS[0].y));
    }

    const WEB: (usize, [f64; 3], [f64; 3]) = (
        198,
        [4.263302203996684, 18.59152942655289, 0.24490118194101804],
        [19.787465778742792, 18.610111797934426, 0.27],
    );
}
