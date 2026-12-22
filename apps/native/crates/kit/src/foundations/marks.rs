//! `foundations/Marks`: a product's mark (a lab, a runtime, a place work comes from), drawn in the ink around it, never
//! in brand colour (Linear's issue card colours the mark itself). Like icons, marks are decoration: the text beside
//! them names the product. The drawings and the lookups live in [`brands`](super::brands).

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use gpui_kit::{
    App, IntoElement, ParentElement, Refineable, RenderOnce, SharedString, StyleRefinement, Styled,
    Window, div, px,
};

use super::{
    brands::Brand,
    icon::{Icon, IconName},
    picture::Picture,
};
use crate::{
    control::{edge, shadows},
    theme::{ActiveTheme, colour},
};

/// What a story gives a mark, as `BrandMarkProps` names it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandMarkProps {
    pub brand: Brand,
    #[serde(default = "BrandMark::default_size")]
    pub size: f32,
}

/// A product's mark, `size` px square (14 unless given), in the colour of the text around it.
#[derive(IntoElement)]
pub struct BrandMark {
    brand: Brand,
    size: f32,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl BrandMark {
    pub fn new(brand: Brand) -> BrandMark {
        BrandMark {
            brand,
            size: BrandMark::default_size(),
            style: StyleRefinement::default(),
        }
    }

    pub fn from_props(props: BrandMarkProps) -> BrandMark {
        BrandMark::new(props.brand).size(props.size)
    }

    fn default_size() -> f32 {
        14.
    }

    /// Its width and height, in px.
    pub fn size(mut self, size: f32) -> BrandMark {
        self.size = size;
        self
    }
}

impl Styled for BrandMark {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for BrandMark {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut mark = div().flex_none().size(px(self.size));
        mark.style().refine(&self.style);
        mark.child(Picture::new(drawing(self.brand, self.size)).square())
    }
}

/// A mark at a size, as the web's `<svg>` has it: its own grid laid into the square, its holes cut as its source cuts
/// them, and an outline where it has one. Each is made once and kept.
fn drawing(brand: Brand, size: f32) -> SharedString {
    static MADE: LazyLock<Mutex<HashMap<(Brand, u32), SharedString>>> =
        LazyLock::new(Mutex::default);
    let mut made = MADE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    made.entry((brand, size.to_bits()))
        .or_insert_with(|| svg(brand, size).into())
        .clone()
}

fn svg(brand: Brand, size: f32) -> String {
    let drawing = brand.drawing();
    let view_box = drawing.view_box.unwrap_or("0 0 24 24");
    let rule = if drawing.even_odd {
        "evenodd"
    } else {
        "nonzero"
    };
    // A tool's own mark may be drawn with an outline: in its units, or in screen pixels where it is fine-lined. SVG's
    // `vector-effect: non-scaling-stroke` isn't drawn here, so a weight in screen pixels is given in the grid's units,
    // through the scale the grid is laid in at.
    let outline = match (drawing.weight, drawing.stroke) {
        (Some(weight), _) => {
            let grid: Vec<f64> = view_box
                .split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect();
            let scale = match grid[..] {
                [_, _, width, height] => (f64::from(size) / width).min(f64::from(size) / height),
                _ => 1.,
            };
            Some(weight / scale)
        }
        (None, stroke) => stroke,
    };
    let outline = outline
        .map(|width| {
            format!(r#" stroke="currentColor" stroke-width="{width}" stroke-linejoin="round""#)
        })
        .unwrap_or_default();
    let paths: String = drawing
        .paths
        .iter()
        .map(|path| match path.opacity {
            Some(opacity) => format!(r#"<path d="{}" opacity="{opacity}"/>"#, path.d),
            None => format!(r#"<path d="{}"/>"#, path.d),
        })
        .collect();
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view_box}" width="{size}" height="{size}" fill="currentColor" fill-rule="{rule}"{outline}>{paths}</svg>"#
    )
}

/// What a story gives a chip, as `BrandChipProps` names it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandChipProps {
    pub brand: Option<Brand>,
    #[serde(default = "BrandChip::default_icon")]
    pub icon: IconName,
    #[serde(default = "BrandChip::default_size")]
    pub size: f32,
}

/// A mark on a small paper tile, for a product named beside it: an agent, a code host. Without a brand, a plug, as for
/// an agent of the person's own, or the icon it is given in its place.
#[derive(IntoElement)]
pub struct BrandChip {
    brand: Option<Brand>,
    icon: IconName,
    size: f32,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl BrandChip {
    pub fn new(brand: Option<Brand>) -> BrandChip {
        BrandChip {
            brand,
            icon: BrandChip::default_icon(),
            size: BrandChip::default_size(),
            style: StyleRefinement::default(),
        }
    }

    pub fn from_props(props: BrandChipProps) -> BrandChip {
        BrandChip::new(props.brand)
            .icon(props.icon)
            .size(props.size)
    }

    fn default_icon() -> IconName {
        IconName::Plug
    }

    fn default_size() -> f32 {
        32.
    }

    /// Without a brand, this in place of the plug: what the tile stands for, as a branch for git.
    pub fn icon(mut self, icon: IconName) -> BrandChip {
        self.icon = icon;
        self
    }

    /// The tile's side, in px; the mark is half of it.
    pub fn size(mut self, size: f32) -> BrandChip {
        self.size = size;
        self
    }
}

impl Styled for BrandChip {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for BrandChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let mark = (self.size / 2.).round();
        let mut lift = vec![edge(1., colour(theme.line_2))];
        lift.extend(shadows(theme.lift_card));
        let mut chip = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded(px((self.size * 0.28).round()))
            .bg(colour(theme.paper))
            .text_color(colour(theme.t_1))
            .shadow(lift);
        chip.style().refine(&self.style);
        match self.brand {
            None => chip.child(Icon::new(self.icon).size(mark)),
            Some(brand) => chip.child(BrandMark::new(brand).size(mark)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BrandChipProps, BrandMarkProps, svg};
    use crate::foundations::{brands::Brand, icon::IconName};

    #[test]
    fn draws_a_mark_on_its_own_grid_with_its_holes_cut_as_its_source_cuts_them() {
        let github = svg(Brand::GitHub, 16.);
        assert!(github.contains(r#"viewBox="0 0 24 24" width="16" height="16""#));
        assert!(github.contains(r#"fill-rule="nonzero""#));
        assert!(!github.contains("stroke"));
        assert!(svg(Brand::Anthropic, 16.).contains(r#"fill-rule="evenodd""#));
        assert!(svg(Brand::T3Code, 16.).contains(r#"viewBox="0 0 128 128""#));
    }

    /// Conductor's outline is in its own units; Orca's fine line is in screen pixels, so it is the same at any size.
    #[test]
    fn outlines_a_mark_as_its_source_does() {
        assert!(svg(Brand::Conductor, 16.).contains(r#"stroke-width="1""#));
        let orca = |size: f32| {
            let svg = svg(Brand::Orca, size);
            let at = svg.find("stroke-width=\"").unwrap() + "stroke-width=\"".len();
            svg[at..svg[at..].find('"').unwrap() + at]
                .parse::<f64>()
                .unwrap()
        };
        let grid = 318.60232;
        assert!((orca(16.) * 16. / grid - 0.9).abs() < 1e-9);
        assert!((orca(24.) * 24. / grid - 0.9).abs() < 1e-9);
    }

    #[test]
    fn a_two_tone_mark_keeps_its_faint_part() {
        assert!(
            Brand::ALL
                .iter()
                .any(|brand| svg(*brand, 16.).contains("opacity="))
        );
    }

    #[test]
    fn reads_a_story_s_props() {
        let mark: BrandMarkProps = serde_json::from_str(r#"{"brand":"claude-code"}"#).unwrap();
        assert_eq!((mark.brand, mark.size), (Brand::ClaudeCode, 14.));
        let chip: BrandChipProps = serde_json::from_str("{}").unwrap();
        assert_eq!(
            (chip.brand, chip.icon, chip.size),
            (None, IconName::Plug, 32.)
        );
    }
}
