//! The review seal (`packages/ui/src/seal`, `@althar/ui/seal`): the mark Althar sets in the corner of a pull request it
//! opens, as an SVG document drawn from what it says ([`seal`]), its words outlines of the kit's faces ([`glyphs`]).

#[rustfmt::skip]
pub mod glyphs;
#[allow(clippy::module_inception)]
mod seal;

pub use seal::{
    MODEL_MAX, PASSES_MAX, SEAL_STYLES, SealFacts, SealInk, SealStyle, Unsealable, passes_of,
    seal_line, seal_svg, sealable,
};
