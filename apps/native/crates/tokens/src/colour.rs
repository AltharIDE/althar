/// A colour in sRGB, each channel from 0 to 1 and not premultiplied: as CSS writes one, and as GPUI's `Rgba` takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const TRANSPARENT: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        Rgba { r, g, b, a }
    }

    /// `#rrggbb`, opaque.
    pub const fn hex(rgb: u32) -> Rgba {
        Rgba {
            r: ((rgb >> 16) & 0xff) as f32 / 255.0,
            g: ((rgb >> 8) & 0xff) as f32 / 255.0,
            b: (rgb & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    /// The same colour at another alpha, as `rgba()` writes a wash of it.
    pub const fn alpha(self, a: f32) -> Rgba {
        Rgba { a, ..self }
    }

    /// Each channel as a byte, 0 to 255, the way a page paints it.
    pub fn bytes(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
            .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hex_as_css_does() {
        assert_eq!(Rgba::hex(0xffffff), Rgba::new(1.0, 1.0, 1.0, 1.0));
        assert_eq!(Rgba::hex(0xdcd8cd).bytes(), [0xdc, 0xd8, 0xcd, 0xff]);
        assert_eq!(Rgba::hex(0x14141c).alpha(0.07).a, 0.07);
    }
}
