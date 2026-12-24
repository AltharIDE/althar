//! OKLab, as Björn Ottosson gives it and CSS Color 4 mixes in it: the one place its numbers are written. Channels are
//! sRGB's, from 0 to 1.

/// An sRGB channel, linear.
pub fn to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A linear channel, as sRGB writes it.
pub fn to_gamma(c: f64) -> f64 {
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// A colour's lightness and its two axes, from its sRGB channels.
pub fn to_oklab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(to_linear);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
}

/// Its sRGB channels, out of 0 to 1 where sRGB can't show it.
pub fn from_oklab([lightness, a, b]: [f64; 3]) -> [f64; 3] {
    let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (lightness - 0.0894841775 * a - 1.291485548 * b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ]
    .map(to_gamma)
}

/// [`to_oklab`] of channels kept as `f32`.
pub fn to_oklab_f32(rgb: [f32; 3]) -> [f32; 3] {
    to_oklab(rgb.map(f64::from)).map(|c| c as f32)
}

/// [`from_oklab`] for channels kept as `f32`, each within 0 and 1.
pub fn from_oklab_f32(lab: [f32; 3]) -> [f32; 3] {
    from_oklab(lab.map(f64::from)).map(|c| c.clamp(0.0, 1.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_there_and_back() {
        for rgb in [
            [1., 0., 0.],
            [0.93, 0.36, 0.],
            [0.2, 0.5, 0.9],
            [1., 1., 1.],
            [0., 0., 0.],
        ] {
            for (was, is) in rgb.iter().zip(from_oklab(to_oklab(rgb))) {
                assert!((was - is).abs() < 1e-4, "{rgb:?}: {was} is {is}");
            }
        }
        // White's lightness is 1, with no hue.
        let white = to_oklab([1., 1., 1.]);
        assert!((white[0] - 1.).abs() < 1e-3 && white[1].abs() < 1e-3 && white[2].abs() < 1e-3);
    }
}
