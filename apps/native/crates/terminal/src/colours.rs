//! What colour a cell is: the theme's sixteen, the 216 and the greys every terminal has past them, a program's own, and
//! what a program changed (OSC 4, 10 and 11); then how it is worn: turned about, dimmed, and kept readable on what is
//! behind it, as xterm.js keeps it (`minimumContrastRatio`).

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use althar_tokens::{Rgba, Theme};

/// The least contrast words have with what is behind them (WCAG's AA), as the kit's terminal asks of xterm.js.
const CONTRAST: f32 = 4.5;

/// The colours a terminal is drawn in, from the kit's tokens (`themeOf`).
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub ansi: [Rgb; 16],
    pub paper: Rgb,
    pub ink: Rgb,
    pub selection: Rgba,
    pub selection_away: Rgba,
    pub matched: Rgba,
    pub matched_chosen: Rgba,
    pub thumb: Rgba,
    pub thumb_held: Rgba,
}

fn solid(colour: Rgba) -> Rgb {
    let [r, g, b, _] = colour.bytes();
    Rgb { r, g, b }
}

impl Palette {
    pub fn of(t: &Theme) -> Palette {
        Palette {
            ansi: [
                t.ansi_black,
                t.ansi_red,
                t.ansi_green,
                t.ansi_yellow,
                t.ansi_blue,
                t.ansi_magenta,
                t.ansi_cyan,
                t.ansi_white,
                t.ansi_bright_black,
                t.ansi_bright_red,
                t.ansi_bright_green,
                t.ansi_bright_yellow,
                t.ansi_bright_blue,
                t.ansi_bright_magenta,
                t.ansi_bright_cyan,
                t.ansi_bright_white,
            ]
            .map(solid),
            paper: solid(t.terminal_paper),
            ink: solid(t.t_1),
            selection: t.terminal_selection,
            selection_away: t.terminal_selection_away,
            matched: t.terminal_match,
            matched_chosen: t.terminal_match_chosen,
            thumb: t.line_2,
            thumb_held: t.line_3,
        }
    }

    /// The colour at `index`: 0 to 255 the terminal's, and past them the named ones, as a program that asks for one is
    /// told (OSC 4, 10, 11 and 12).
    pub fn at(&self, index: usize, changed: &Colors) -> Rgb {
        if index < alacritty_terminal::term::color::COUNT
            && let Some(own) = changed[index]
        {
            return own;
        }
        match index {
            0..=15 => self.ansi[index],
            16..=231 => {
                let at = index - 16;
                let level = |n: usize| [0, 95, 135, 175, 215, 255][n % 6];
                Rgb {
                    r: level(at / 36),
                    g: level(at / 6),
                    b: level(at),
                }
            }
            232..=255 => {
                let grey = (8 + 10 * (index - 232)) as u8;
                Rgb {
                    r: grey,
                    g: grey,
                    b: grey,
                }
            }
            _ if index == NamedColor::Background as usize => self.paper,
            _ if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize)
                .contains(&index) =>
            {
                self.ansi[index - NamedColor::DimBlack as usize]
            }
            _ => self.ink,
        }
    }

    pub fn colour(&self, colour: Color, changed: &Colors) -> Rgb {
        match colour {
            Color::Spec(own) => own,
            Color::Indexed(index) => self.at(index as usize, changed),
            Color::Named(name) => self.at(name as usize, changed),
        }
    }
}

/// How light a colour is, as WCAG says (`rgb.relativeLuminance2`).
fn luminance(c: Rgb) -> f32 {
    let channel = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    channel(c.r) * 0.2126 + channel(c.g) * 0.7152 + channel(c.b) * 0.0722
}

pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    let (light, dark) = if a < b { (b, a) } else { (a, b) };
    (light + 0.05) / (dark + 0.05)
}

/// `ink` darkened, or lightened, a tenth of the way at a time until it stands out from `ground`, or can't go on.
fn towards(ground: Rgb, mut ink: Rgb, least: f32, darker: bool) -> Rgb {
    let end = if darker { 0 } else { 255 };
    while contrast(ground, ink) < least && (ink.r != end || ink.g != end || ink.b != end) {
        let step = |c: u8| {
            if darker {
                c - (c as f32 * 0.1).ceil() as u8
            } else {
                (c as u32 + ((255 - c) as f32 * 0.1).ceil() as u32).min(255) as u8
            }
        };
        ink = Rgb {
            r: step(ink.r),
            g: step(ink.g),
            b: step(ink.b),
        };
    }
    ink
}

/// `ink` as it is where it can be read on `ground`; else made to stand out by `least`, further the way it already goes
/// where that is enough (`color.ensureContrastRatio`).
fn readable(ground: Rgb, ink: Rgb, least: f32) -> Rgb {
    if contrast(ground, ink) >= least {
        return ink;
    }
    let darker = luminance(ink) < luminance(ground);
    let first = towards(ground, ink, least, darker);
    let reached = contrast(ground, first);
    if reached >= least {
        return first;
    }
    let other = towards(ground, ink, least, !darker);
    if reached > contrast(ground, other) {
        first
    } else {
        other
    }
}

/// The ink words are drawn in on `ground`: readable, and half as strong where they are dim, for which half the contrast
/// is enough.
pub fn ink_on(ground: Rgb, ink: Rgb, dim: bool) -> Rgba {
    let least = if dim { CONTRAST / 2.0 } else { CONTRAST };
    let Rgb { r, g, b } = readable(ground, ink, least);
    let alpha = if dim { 0.5 } else { 1.0 };
    Rgba::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, alpha)
}

/// A colour as it is painted.
pub fn painted(c: Rgb) -> Rgba {
    Rgba::new(
        c.r as f32 / 255.0,
        c.g as f32 / 255.0,
        c.b as f32 / 255.0,
        1.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    #[test]
    fn past_the_sixteen_are_the_cube_and_the_greys() {
        let palette = Palette::of(Theme::light());
        let changed = Colors::default();
        assert_eq!(palette.at(1, &changed), rgb(0xb8, 0x38, 0x2a));
        assert_eq!(palette.at(16, &changed), rgb(0, 0, 0));
        assert_eq!(palette.at(196, &changed), rgb(255, 0, 0));
        assert_eq!(palette.at(110, &changed), rgb(135, 175, 215));
        assert_eq!(palette.at(232, &changed), rgb(8, 8, 8));
        assert_eq!(palette.at(255, &changed), rgb(238, 238, 238));
        let named = |name| palette.colour(Color::Named(name), &changed);
        assert_eq!(named(NamedColor::Background), rgb(255, 255, 255));
        assert_eq!(named(NamedColor::Foreground), rgb(0x14, 0x14, 0x17));
    }

    #[test]
    fn what_a_program_changed_is_its_own() {
        let palette = Palette::of(Theme::light());
        let mut changed = Colors::default();
        changed[2usize] = Some(rgb(1, 2, 3));
        assert_eq!(palette.colour(Color::Indexed(2), &changed), rgb(1, 2, 3));
    }

    #[test]
    fn words_are_readable_whatever_a_program_asks() {
        let white = rgb(255, 255, 255);
        for ink in [rgb(255, 255, 0), rgb(250, 250, 250), rgb(0, 255, 0)] {
            let made = readable(white, ink, 4.5);
            assert!(contrast(white, made) >= 4.5, "{ink:?} became {made:?}");
        }
        assert_eq!(readable(white, rgb(20, 20, 23), 4.5), rgb(20, 20, 23));
        // On a middling ground neither way may be enough: the better one.
        let grey = rgb(118, 118, 118);
        let made = readable(grey, rgb(120, 120, 120), 21.0);
        assert!(contrast(grey, made) > 4.4);
    }
}
