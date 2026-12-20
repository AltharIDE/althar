use std::time::Duration;

use crate::{Easing, Rgba};

/// One shadow of a `box-shadow`: its offsets, blur and spread in px.
///
/// `blur` is CSS's blur radius, which is twice the standard deviation of the Gaussian the shadow is blurred with.
/// GPUI's shader takes its `BoxShadow::blur_radius` as that deviation (`prepare_blurred_rounded_rect`), so give it
/// [`Shadow::sigma`], not `blur`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub colour: Rgba,
    pub inset: bool,
}

impl Shadow {
    /// The blur as a standard deviation, in px: half CSS's blur radius, and what GPUI's `BoxShadow::blur_radius` takes.
    pub fn sigma(&self) -> f32 {
        self.blur / 2.0
    }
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
    /// A blur whose standard deviation is this, in px: CSS's `blur()` takes the deviation itself, unlike a shadow's
    /// blur radius, so it goes to a blur that takes one as it is.
    Blur(f32),
    /// Saturation times this.
    Saturate(f32),
    /// Opacity times this.
    Opacity(f32),
    /// A shadow of what is drawn, its shape and not its box's; it has no spread, and its `blur` is CSS's radius, as a
    /// box shadow's is ([`Shadow::sigma`]).
    DropShadow(Shadow),
}

/// A `linear-gradient()` of two stops, as GPUI draws one: its angle in degrees as CSS turns one (0 up, 90 to the
/// right), and where each colour stands along it, from 0 to 1, as CSS places stops the CSS leaves unplaced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    pub angle: f32,
    pub from: GradientStop,
    pub to: GradientStop,
}

/// A colour of a gradient, and where it stands along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub colour: Rgba,
    pub at: f32,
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
}

/// What kind of value a custom property holds, as the generator read it. It reads every one the kit declares, or
/// stops: there is no kind for what it can't read.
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

/// A part that only night sets, and where the kit reads it with its light look beside it: each `text` is in its
/// `module` (under packages/ui/src), so the tests can tell when a light look the generator read has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub name: &'static str,
    /// Its light look, as the kit writes it after `var(--part, `.
    pub light: &'static str,
    pub read: &'static [(&'static str, &'static str)],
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
