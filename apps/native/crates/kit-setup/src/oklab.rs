//! `color-mix(in oklab)`, for what is drawn as a picture beside the CSS engine, which mixes its own.

use gpui_kit::{Hsla, Rgba};

/// A colour's channels in OKLab, from sRGB.
fn oklab(colour: Rgba) -> [f32; 3] {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (linear(colour.r), linear(colour.g), linear(colour.b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// sRGB from OKLab.
fn from_oklab([l, a, b]: [f32; 3]) -> Rgba {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let encoded = |c: f32| {
        let c = c.clamp(0., 1.);
        if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1. / 2.4) - 0.055
        }
    };
    Rgba {
        r: encoded(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        g: encoded(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_),
        b: encoded(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
        a: 1.,
    }
}

/// `color-mix(in oklab, a share, b)`.
pub(crate) fn mix_oklab(a: Hsla, share: f32, b: Rgba) -> Hsla {
    let (from, to) = (oklab(a.to_rgb()), oklab(b));
    from_oklab([
        from[0] * share + to[0] * (1. - share),
        from[1] * share + to[1] * (1. - share),
        from[2] * share + to[2] * (1. - share),
    ])
    .into()
}

#[cfg(test)]
mod tests {
    use gpui_kit::rgb;

    use super::*;

    #[test]
    fn a_colour_goes_to_oklab_and_back() {
        let colour = rgb(0x2f5bea);
        let back = from_oklab(oklab(colour));
        assert!((back.r - colour.r).abs() < 0.002);
        assert!((back.g - colour.g).abs() < 0.002);
        assert!((back.b - colour.b).abs() < 0.002);
    }

    #[test]
    fn a_mix_of_all_of_one_is_that_one() {
        let live: Hsla = rgb(0x2f5bea).into();
        let mixed = mix_oklab(live, 1., rgb(0xffd2b0)).to_rgb();
        assert!((mixed.b - rgb(0x2f5bea).b).abs() < 0.002);
    }
}
