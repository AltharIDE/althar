/// A colour in sRGB, each channel from 0 to 1 and not premultiplied: as CSS writes one, and as GPUI's `Rgba` takes it.
///
/// `legacy` says how it was written, which decides how it animates: hex, `rgb()`, `rgba()` and `transparent` are
/// CSS's legacy colours, and a change between two of them is drawn in sRGB; a colour `color-mix()` made is not, and a
/// change with one at either end is drawn in Oklab (CSS Color 4, as Chromium does). [`Rgba::interpolate`] does both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
    pub legacy: bool,
}

impl Rgba {
    pub const TRANSPARENT: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.0);

    /// A legacy colour, as `rgb()` writes one.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        Rgba {
            r,
            g,
            b,
            a,
            legacy: true,
        }
    }

    /// A colour `color-mix()` made.
    pub const fn mixed(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        Rgba {
            r,
            g,
            b,
            a,
            legacy: false,
        }
    }

    /// `#rrggbb`, opaque.
    pub const fn hex(rgb: u32) -> Rgba {
        Rgba::new(
            ((rgb >> 16) & 0xff) as f32 / 255.0,
            ((rgb >> 8) & 0xff) as f32 / 255.0,
            (rgb & 0xff) as f32 / 255.0,
            1.0,
        )
    }

    /// `#rrggbbaa`. Chromium keeps the alpha of a hex, `rgb()` or `rgba()` colour in a byte and paints with that, so
    /// `rgba(20, 20, 28, 0.065)` is written here as `0x14141c11`, an alpha of 17/255.
    pub const fn hexa(rgba: u32) -> Rgba {
        Rgba::hex(rgba >> 8).alpha((rgba & 0xff) as f32 / 255.0)
    }

    /// The same colour at another alpha.
    pub const fn alpha(self, a: f32) -> Rgba {
        Rgba { a, ..self }
    }

    /// Each channel as a byte, 0 to 255.
    pub fn bytes(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a].map(byte)
    }

    /// Painted over an opaque `ground`, a byte a channel: what the page shows.
    pub fn over(self, ground: Rgba) -> [u8; 3] {
        let a = self.a.clamp(0.0, 1.0);
        [(self.r, ground.r), (self.g, ground.g), (self.b, ground.b)]
            .map(|(top, under)| byte(top * a + under * (1.0 - a)))
    }

    /// Where a change from this colour to `to` is at `t`, as Chromium draws a transition: with premultiplied alpha,
    /// in sRGB if both are legacy colours and in Oklab otherwise.
    pub fn interpolate(self, to: Rgba, t: f32) -> Rgba {
        let legacy = self.legacy && to.legacy;
        let ends = if legacy {
            [[self.r, self.g, self.b], [to.r, to.g, to.b]]
        } else {
            [oklab(self), oklab(to)]
        };
        let [r, g, b, a] = blend(ends, [self.a, to.a], [1.0 - t, t]);
        let [r, g, b] = if legacy {
            [r, g, b]
        } else {
            from_oklab([r, g, b])
        };
        let [r, g, b, a] = [r, g, b, a].map(|channel| channel.clamp(0.0, 1.0));
        Rgba { r, g, b, a, legacy }
    }
}

fn byte(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Two colours' channels weighed by `weights`, with premultiplied alpha. Where the result has no alpha its channels
/// are undefined in CSS; here they keep those of the end that has some, as the generator's mixes do, so a fade to it
/// reads the same where a renderer interpolates unpremultiplied, as GPUI's gradients do.
fn blend(ends: [[f32; 3]; 2], alphas: [f32; 2], weights: [f32; 2]) -> [f32; 4] {
    let a = alphas[0] * weights[0] + alphas[1] * weights[1];
    let mut shares = [alphas[0] * weights[0], alphas[1] * weights[1]];
    if a == 0.0 {
        shares = alphas.map(|alpha| if alpha > 0.0 { 1.0 } else { 0.0 });
        if shares == [0.0, 0.0] {
            shares = weights;
        }
    }
    let total = shares[0] + shares[1];
    let channel = |i: usize| (ends[0][i] * shares[0] + ends[1][i] * shares[1]) / total;
    [channel(0), channel(1), channel(2), a]
}

fn to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_gamma(c: f64) -> f64 {
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

// Oklab as Björn Ottosson gives it, as the generator and the kit's tests/tokens.test.ts convert.
fn oklab(colour: Rgba) -> [f32; 3] {
    let [r, g, b] = [colour.r, colour.g, colour.b].map(|c| to_linear(f64::from(c)));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
    .map(|c| c as f32)
}

fn from_oklab(lab: [f32; 3]) -> [f32; 3] {
    let [lightness, a, b] = lab.map(f64::from);
    let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (lightness - 0.0894841775 * a - 1.291485548 * b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ]
    .map(|c| to_gamma(c) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hex_as_css_does() {
        assert_eq!(Rgba::hex(0xffffff), Rgba::new(1.0, 1.0, 1.0, 1.0));
        assert_eq!(Rgba::hex(0xdcd8cd).bytes(), [0xdc, 0xd8, 0xcd, 0xff]);
        assert_eq!(
            Rgba::hexa(0x14141c11),
            Rgba::hex(0x14141c).alpha(17.0 / 255.0)
        );
    }

    #[test]
    fn paints_over_a_ground() {
        let wash = Rgba::hexa(0x00000080);
        assert_eq!(wash.over(Rgba::hex(0xffffff)), [127, 127, 127]);
        assert_eq!(
            Rgba::hex(0x123456).over(Rgba::hex(0xffffff)),
            [0x12, 0x34, 0x56]
        );
    }

    #[test]
    fn interpolates_legacy_colours_in_srgb_and_any_other_in_oklab() {
        let (black, white) = (Rgba::hex(0x000000), Rgba::hex(0xffffff));
        assert_eq!(black.interpolate(white, 0.5).bytes(), [128, 128, 128, 255]);
        // Oklab's middle is darker: half its lightness is an eighth of the light, which sRGB writes as 99.
        let mixed = Rgba::mixed(0.0, 0.0, 0.0, 1.0);
        assert_eq!(mixed.interpolate(white, 0.5).bytes(), [99, 99, 99, 255]);
        assert!(!mixed.interpolate(white, 0.5).legacy);
        // A fade to transparent keeps the colour, premultiplied.
        let red = Rgba::hex(0xff0000);
        assert_eq!(red.interpolate(Rgba::TRANSPARENT, 0.5), red.alpha(0.5));
    }
}
