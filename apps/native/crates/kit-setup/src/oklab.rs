//! `color-mix(in oklab)`, for what is drawn as a picture beside the CSS engine, which mixes its own.

use althar_tokens::oklab::{from_oklab_f32, to_oklab_f32};
use gpui_kit::{Hsla, Rgba};

/// `color-mix(in oklab, a share, b)`.
pub(crate) fn mix_oklab(a: Hsla, share: f32, b: Rgba) -> Hsla {
    let lab = |c: Rgba| to_oklab_f32([c.r, c.g, c.b]);
    let (from, to) = (lab(a.to_rgb()), lab(b));
    let [r, g, b] = from_oklab_f32([0, 1, 2].map(|at| from[at] * share + to[at] * (1. - share)));
    Rgba { r, g, b, a: 1. }.into()
}

#[cfg(test)]
mod tests {
    use gpui_kit::rgb;

    use super::*;

    #[test]
    fn a_mix_of_all_of_one_is_that_one() {
        let live: Hsla = rgb(0x2f5bea).into();
        let mixed = mix_oklab(live, 1., rgb(0xffd2b0)).to_rgb();
        assert!((mixed.b - rgb(0x2f5bea).b).abs() < 0.002);
    }
}
