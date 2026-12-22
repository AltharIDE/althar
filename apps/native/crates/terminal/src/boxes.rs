//! Box-drawing and block characters, drawn to fill their cell as xterm.js draws them (its `customGlyphs`): a font's own
//! are as tall as its letters, so with room between the lines a frame drawn of them would have gaps.

/// Each line of U+2500 to U+257F: which way it goes from the middle, two bits each for left, right, up and down: none,
/// light, heavy or double. Dashes, arcs and diagonals are none here ([`shape_of`]). Made from the characters' names.
#[rustfmt::skip]
const LINES: [u8; 128] = [
    0x05, 0x0a, 0x50, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x44, 0x48, 0x84, 0x88,
    0x41, 0x42, 0x81, 0x82, 0x14, 0x18, 0x24, 0x28, 0x11, 0x12, 0x21, 0x22, 0x54, 0x58, 0x64, 0x94,
    0xa4, 0x68, 0x98, 0xa8, 0x51, 0x52, 0x61, 0x91, 0xa1, 0x62, 0x92, 0xa2, 0x45, 0x46, 0x49, 0x4a,
    0x85, 0x86, 0x89, 0x8a, 0x15, 0x16, 0x19, 0x1a, 0x25, 0x26, 0x29, 0x2a, 0x55, 0x56, 0x59, 0x5a,
    0x65, 0x95, 0xa5, 0x66, 0x69, 0x96, 0x99, 0x6a, 0x9a, 0xa6, 0xa9, 0xaa, 0x00, 0x00, 0x00, 0x00,
    0x0f, 0xf0, 0x4c, 0xc4, 0xcc, 0x43, 0xc1, 0xc3, 0x1c, 0x34, 0x3c, 0x13, 0x31, 0x33, 0x5c, 0xf4,
    0xfc, 0x53, 0xf1, 0xf3, 0x4f, 0xc5, 0xcf, 0x1f, 0x35, 0x3f, 0x5f, 0xf5, 0xff, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x01, 0x10, 0x04, 0x40, 0x02, 0x20, 0x08, 0x80, 0x09, 0x90, 0x06, 0x60,
];

/// How heavy a line from the cell's middle to an edge is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    None,
    Light,
    Heavy,
    Double,
}

impl Weight {
    fn of(bits: u8) -> Weight {
        match bits & 3 {
            0 => Weight::None,
            1 => Weight::Light,
            2 => Weight::Heavy,
            _ => Weight::Double,
        }
    }
}

/// What a character is drawn as; none for one the font draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Lines from the middle to the left, right, top and bottom edges.
    Lines([Weight; 4]),
    /// A line across (`false`) or down (`true`) in this many dashes.
    Dashes { down: bool, heavy: bool, count: u8 },
    /// A quarter circle joining the middles of two edges: towards the right (else left) and the bottom (else top).
    Arc { right: bool, down: bool },
    /// Corner to corner: rising, falling, or both.
    Diagonal { rising: bool, falling: bool },
    /// Parts of the cell, by its four quarters: upper left, upper right, lower left, lower right.
    Quarters([bool; 4]),
    /// A part of the cell, its left, top, width and height in eighths.
    Block([u8; 4]),
    /// The whole cell, at this strength.
    Shade(f32),
    /// Powerline's solid triangle, pointing right or left.
    Arrow { right: bool },
}

/// What a character is drawn as.
pub fn shape_of(c: char) -> Option<Shape> {
    let code = c as u32;
    let dashes = |down, heavy, count| Some(Shape::Dashes { down, heavy, count });
    match code {
        0x2504..=0x250b => {
            let at = code - 0x2504;
            dashes(at & 2 != 0, at & 1 != 0, if at < 4 { 3 } else { 4 })
        }
        0x254c..=0x254f => {
            let at = code - 0x254c;
            dashes(at & 2 != 0, at & 1 != 0, 2)
        }
        0x256d..=0x2570 => Some(Shape::Arc {
            right: matches!(code, 0x256d | 0x2570),
            down: matches!(code, 0x256d | 0x256e),
        }),
        0x2571..=0x2573 => Some(Shape::Diagonal {
            rising: code != 0x2572,
            falling: code != 0x2571,
        }),
        0x2500..=0x257f => {
            let bits = LINES[(code - 0x2500) as usize];
            Some(Shape::Lines(
                [bits, bits >> 2, bits >> 4, bits >> 6].map(Weight::of),
            ))
        }
        0x2580 => Some(Shape::Block([0, 0, 8, 4])),
        // Lower eighths, up to the whole cell, then left eighths, from seven down to one.
        0x2581..=0x2588 => {
            let tall = (code - 0x2580) as u8;
            Some(Shape::Block([0, 8 - tall, 8, tall]))
        }
        0x2589..=0x258f => Some(Shape::Block([0, 0, (0x2590 - code) as u8, 8])),
        0x2590 => Some(Shape::Block([4, 0, 4, 8])),
        0x2591..=0x2593 => Some(Shape::Shade((code - 0x2590) as f32 / 4.0)),
        0x2594 => Some(Shape::Block([0, 0, 8, 1])),
        0x2595 => Some(Shape::Block([7, 0, 1, 8])),
        0x2596..=0x259f => Some(Shape::Quarters(match code {
            0x2596 => [false, false, true, false],
            0x2597 => [false, false, false, true],
            0x2598 => [true, false, false, false],
            0x2599 => [true, false, true, true],
            0x259a => [true, false, false, true],
            0x259b => [true, true, true, false],
            0x259c => [true, true, false, true],
            0x259d => [false, true, false, false],
            0x259e => [false, true, true, false],
            _ => [false, true, true, true],
        })),
        0xe0b0 | 0xe0b2 => Some(Shape::Arrow {
            right: code == 0xe0b0,
        }),
        _ => None,
    }
}

/// Whether a character fills its cell as a background does, so its colour is kept as it is said rather than made to
/// stand out (`treatGlyphAsBackgroundColor`).
pub fn is_ground(c: char) -> bool {
    matches!(c as u32, 0x2500..=0x259f | 0xe0a4..=0xe0d6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_goes_where_its_name_says() {
        use Weight::*;
        let lines = |c| match shape_of(c) {
            Some(Shape::Lines(lines)) => lines,
            other => panic!("{c}: {other:?}"),
        };
        assert_eq!(lines('─'), [Light, Light, None, None]);
        assert_eq!(lines('┃'), [None, None, Heavy, Heavy]);
        assert_eq!(lines('┌'), [None, Light, None, Light]);
        assert_eq!(lines('╬'), [Double; 4]);
        assert_eq!(lines('╒'), [None, Double, None, Light]);
        assert_eq!(lines('╼'), [Light, Heavy, None, None]);
        for code in 0x2500..=0x257fu32 {
            let c = char::from_u32(code).unwrap();
            assert_ne!(shape_of(c), Some(Shape::Lines([None; 4])), "{c} is drawn");
        }
    }

    #[test]
    fn blocks_are_parts_of_the_cell() {
        assert_eq!(shape_of('█'), Some(Shape::Block([0, 0, 8, 8])));
        assert_eq!(shape_of('▄'), Some(Shape::Block([0, 4, 8, 4])));
        assert_eq!(shape_of('▌'), Some(Shape::Block([0, 0, 4, 8])));
        assert_eq!(shape_of('▏'), Some(Shape::Block([0, 0, 1, 8])));
        assert_eq!(shape_of('▒'), Some(Shape::Shade(0.5)));
        assert_eq!(shape_of('a'), None);
    }
}
