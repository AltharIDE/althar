//! `foundations/Light/columns.ts`: Althar's light, a row of tall columns standing off the window's bottom, highest in
//! the middle, Althar's cobalt there and paler out to warm at the edges. Each is a little uneven, the same every time,
//! so the light has a profile of its own.

use std::{fmt::Write as _, sync::LazyLock};

/// One column of the light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub i: usize,
    /// How far from the middle, 0 there to 1 at the edges.
    pub d: f64,
    /// Where its middle stands, and how wide it is, in % of the light's width.
    pub left: f64,
    pub width: f64,
    /// How tall it stands once up, as a share of the light's height.
    pub height: f64,
    /// Bottom to top: its colour, paler as it goes up, and gone at its top.
    pub tones: [&'static str; 3],
}

pub const COLUMN_COUNT: usize = 23;

/// Bottom to top, by how far a column is from the middle. The middle is `--live`.
pub fn tone_of(d: f64) -> [&'static str; 3] {
    if d < 0.16 {
        ["#2b3bff", "#5162ff", "#a9b3ff"]
    } else if d < 0.36 {
        ["#3a5dff", "#6e9bff", "#cddfff"]
    } else if d < 0.6 {
        ["#5aa2ff", "#a2cfff", "#e6f1ff"]
    } else if d < 0.8 {
        ["#9fc6ff", "#d4e6ff", "#f3f7ff"]
    } else {
        ["#ffb995", "#ffd8c0", "#fff3ea"]
    }
}

/// The same small unevenness every time, 0 to 1.
pub fn jitter(i: usize) -> f64 {
    let x = (i as f64 * 12.9898 + 4.1).sin() * 43758.5453;
    x - x.floor()
}

pub static COLUMNS: LazyLock<[Column; COLUMN_COUNT]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let u = i as f64 / (COLUMN_COUNT - 1) as f64;
        let d = (u - 0.5).abs() * 2.;
        Column {
            i,
            d,
            left: u * 100.,
            width: 8.5 - 2. * d,
            height: (0.2 + 0.46 * (-d * d * 3.2).exp()) * (0.8 + 0.2 * jitter(i)),
            tones: tone_of(d),
        }
    })
});

/// A column's picture: how many px wide and high, how wide the column itself is in it, and how soft.
pub mod picture {
    pub const WIDTH: i32 = 64;
    pub const HEIGHT: i32 = 256;
    pub const COLUMN: i32 = 30;
    pub const BLUR: i32 = 5;
}

/// A column's picture (`drawColumn`), soft already, small: the window stretches it to the column's place, so it is
/// blurred once, not on every frame. Its picture is wider than the column by the blur's reach either side. `live` is
/// the window's `--live`, for the middle. On dark the light glows rather than pales: each column keeps a saturated foot
/// (the ladder's own, the deep cobalt in the middle; the outer ones a clear blue and a warm orange, since their pale
/// tones would mix to grey) and thins it out to nothing as it rises, the outer ones fainter, so the cobalt middle leads
/// and light words over it still read.
///
/// The canvas's `blur()` is a Gaussian blur of the drawing in sRGB, as `feGaussianBlur` is told to here.
pub fn column_svg(column: &Column, live: Option<&str>, dark: bool) -> String {
    use picture::{BLUR, COLUMN, HEIGHT, WIDTH};
    let left = f64::from(WIDTH - COLUMN) / 2.;
    let height = f64::from(HEIGHT);
    let cap = height * 0.22;
    let [first, middle, high] = column.tones;
    // The middle's foot is --live, as the mark's dots are, when the window says what that is.
    let low = match live {
        Some(live) if first == tone_of(0.)[0] => live,
        _ => first,
    };
    let stops: [(f64, &str, f64); 4] = if dark {
        let foot = if column.d >= 0.8 {
            "#ff9466"
        } else if column.d >= 0.6 {
            "#5aa2ff"
        } else {
            first
        };
        let strength = if column.d >= 0.8 {
            0.4
        } else if column.d >= 0.6 {
            0.5
        } else if column.d >= 0.36 {
            0.8
        } else {
            1.
        };
        [
            (0., foot, strength),
            (0.34, foot, 0.6 * strength),
            (0.66, foot, 0.18 * strength),
            (1., foot, 0.),
        ]
    } else {
        [
            (0., low, 1.),
            (0.34, middle, 1.),
            (0.66, high, 1.),
            (1., "#ffffff", 0.),
        ]
    };
    let mut gradient = String::new();
    for (offset, colour, alpha) in stops {
        let _ = write!(
            gradient,
            r#"<stop offset="{offset}" stop-color="{colour}" stop-opacity="{alpha}"/>"#
        );
    }
    let blur = f64::from(BLUR);
    let inner = f64::from(COLUMN);
    // Past the bottom, so the blur doesn't lift it off the floor; round at the top.
    let foot = height + blur * 3.;
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#,
            r#"<defs><linearGradient id="fill" gradientUnits="userSpaceOnUse" x1="0" y1="{h}" x2="0" y2="0">{gradient}</linearGradient>"#,
            r#"<filter id="soft" filterUnits="userSpaceOnUse" x="{fx}" y="{fx}" width="{fw}" height="{fh}" color-interpolation-filters="sRGB">"#,
            r#"<feGaussianBlur stdDeviation="{blur}"/></filter></defs>"#,
            r#"<path d="M{left} {foot}L{left} {cap}A{r} {cap} 0 0 1 {right} {cap}L{right} {foot}Z" fill="url(#fill)" filter="url(#soft)"/>"#,
            "</svg>"
        ),
        w = WIDTH,
        h = HEIGHT,
        gradient = gradient,
        fx = -WIDTH,
        fw = WIDTH * 3,
        fh = HEIGHT * 2,
        blur = blur,
        left = left,
        foot = foot,
        cap = cap,
        r = inner / 2.,
        right = left + inner,
    )
}

/// The side of the grain's tile, in px.
pub const GRAIN: usize = 128;

/// A tile of fine grain (`drawGrain`), faint dark and light specks, for over the light: each pixel's grey (black or
/// white) and alpha, row by row. The web's draws it from `Math.random`, so each page's differs; this one is the same
/// every time, from Mulberry32.
pub fn grain() -> Vec<(u8, u8)> {
    let mut state: u32 = 0x9e37_79b9;
    let mut random = move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let t = (state ^ (state >> 15)).wrapping_mul(1 | state);
        let t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.
    };
    (0..GRAIN * GRAIN)
        .map(|_| {
            let v = if random() < 0.5 { 0 } else { 255 };
            (v, (random() * 22.).round() as u8)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, GRAIN, column_svg, grain, jitter, tone_of};

    /// What columns.ts makes, from Node.
    #[test]
    fn stand_as_the_web_s() {
        assert_eq!(COLUMNS.len(), 23);
        let middle = COLUMNS[11];
        assert_eq!((middle.d, middle.left, middle.width), (0., 50., 8.5));
        assert!((jitter(0) - 0.38396753487177193).abs() < 1e-9);
        assert!((jitter(5) - 0.35653844820444647).abs() < 1e-9);
        assert!((COLUMNS[3].height - 0.2734046254263645).abs() < 1e-9);
        assert!((COLUMNS[12].height - 0.5890050920785332).abs() < 1e-9);
        let edge = COLUMNS[0];
        assert_eq!((edge.d, edge.width, edge.tones[0]), (1., 6.5, "#ffb995"));
        assert_eq!(tone_of(0.2)[1], "#6e9bff");
    }

    #[test]
    fn the_middle_s_foot_is_live() {
        let svg = column_svg(&COLUMNS[11], Some("#1f35c8"), false);
        assert!(svg.contains(r##"stop-color="#1f35c8""##));
        let edge = column_svg(&COLUMNS[0], Some("#1f35c8"), false);
        assert!(edge.contains(r##"stop-color="#ffb995""##));
    }

    #[test]
    fn grain_is_faint_and_the_same_every_time() {
        let tile = grain();
        assert_eq!(tile.len(), GRAIN * GRAIN);
        assert!(tile.iter().all(|(v, a)| (*v == 0 || *v == 255) && *a <= 22));
        assert_eq!(tile, grain());
    }
}
