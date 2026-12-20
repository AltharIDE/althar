use std::time::Duration;

use crate::{Easing, Rgba};

/// One shadow of a `box-shadow`: its offsets, blur and spread in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub colour: Rgba,
    pub inset: bool,
}

/// A length that follows the window's width: `clamp(min, vw, max)`, in px but for `vw`, a hundredth of the width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clamp {
    pub min: f32,
    pub vw: f32,
    pub max: f32,
}

impl Clamp {
    /// Its length in a window this wide, in px. As CSS has it, the least wins where it is more than the most.
    pub fn at(&self, width: f32) -> f32 {
        self.min.max((width * self.vw / 100.0).min(self.max))
    }
}

/// One step of a CSS `filter` or `backdrop-filter`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Filter {
    /// A blur of this radius, in px.
    Blur(f32),
    /// Saturation times this.
    Saturate(f32),
    /// Opacity times this.
    Opacity(f32),
    /// A shadow of what is drawn, its shape and not its box's; it has no spread.
    DropShadow(Shadow),
}

/// A `linear-gradient()`: its angle in degrees as CSS turns one (0 up, 90 to the right), and its stops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    pub angle: f32,
    pub stops: &'static [GradientStop],
}

/// A colour of a gradient, and where it stands along it, from 0 to 1, if the CSS says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub colour: Rgba,
    pub at: Option<f32>,
}

/// Which of the window's schemes a theme is, as its `color-scheme` says: what native controls and scrollbars follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

/// A token's value, as [`crate::Theme::get`] finds it by its CSS name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Colour(Rgba),
    /// In px.
    Length(f32),
    /// A share, 35% as 0.35.
    Percent(f32),
    Number(f32),
    /// A stacking level.
    Z(i32),
    Duration(Duration),
    Easing(Easing),
    /// A font stack, the first the system has winning.
    Fonts(&'static [&'static str]),
    Shadows(&'static [Shadow]),
    Clamp(Clamp),
    Filters(&'static [Filter]),
    Gradient(Gradient),
    /// What has no type here, as the CSS writes it.
    Raw(&'static str),
}

/// What kind of value a custom property holds, as the generator read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Colour,
    /// A colour written as its channels, `255, 255, 255`, for `rgba(var(--x), alpha)`: typed as an opaque colour.
    Channels,
    Length,
    Percent,
    Number,
    Z,
    Duration,
    Easing,
    Fonts,
    Shadows,
    Clamp,
    Filters,
    Gradient,
    Raw,
}

/// Which of the kit's blocks declares a custom property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// tokens.css's `:root`: every token, as it is on paper.
    Light,
    /// dark.css's `:root[data-theme='dark']`: what changes at night, and the parts only night sets.
    Dark,
    /// base.css's `prefers-reduced-motion` block: what changes where the person asks for less motion.
    ReducedMotion,
}

/// A custom property as the kit declares it, and the kind it landed as here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declared {
    pub name: &'static str,
    pub source: Source,
    pub kind: Kind,
}

/// A custom property with no type here, kept as its CSS text so nothing is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raw {
    pub name: &'static str,
    pub source: Source,
    pub value: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_a_length_as_css_does() {
        let inline = Clamp {
            min: 16.0,
            vw: 3.0,
            max: 48.0,
        };
        assert_eq!(inline.at(320.0), 16.0);
        assert_eq!(inline.at(1000.0), 30.0);
        assert_eq!(inline.at(4000.0), 48.0);
        assert_eq!(
            Clamp {
                min: 50.0,
                vw: 3.0,
                max: 10.0
            }
            .at(1000.0),
            50.0
        );
    }
}
