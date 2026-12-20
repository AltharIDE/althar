//! `foundations/brands`: the marks of the products Althar names (model labs, agent runtimes, the places work comes
//! from), monochrome on their own grids, drawn in the ink around them by [`BrandMark`](super::marks::BrandMark); and
//! which mark stands for a lab or a source ([`resolve`]). The drawings are brands.ts' and tools.ts', made into
//! `drawings.rs` by `scripts/foundations.ts`.

#[rustfmt::skip]
mod drawings;
mod resolve;

pub use drawings::Brand;
pub use resolve::{lab_brand, source_brand};

/// One path of a mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrandPath {
    pub d: &'static str,
    /// Where a two-tone mark draws a part fainter.
    pub opacity: Option<f64>,
}

/// How a product's mark is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrandDrawing {
    /// The product's name, for stories and tooltips. The mark itself is decoration.
    pub name: &'static str,
    /// Lobe marks cut their holes with the even-odd rule; Simple Icons use nonzero.
    pub even_odd: bool,
    pub paths: &'static [BrandPath],
    /// Its own grid, for a mark drawn from a tool's own source (tools.ts); else the 24px one.
    pub view_box: Option<&'static str>,
    /// An outline as its source draws one, in its own units.
    pub stroke: Option<f64>,
    /// An outline in screen pixels whatever the size, for a fine-lined mark that would vanish small.
    pub weight: Option<f64>,
}
