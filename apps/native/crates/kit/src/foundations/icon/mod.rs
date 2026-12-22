//! `foundations/Icon`: an icon by what it means in Althar. One set, one optical weight: Iconoir (MIT), outlined, round
//! caps, and the kit's own dots, each drawing as React renders the web kit's component (`assets/icons`, made by
//! `scripts/foundations.ts`). Icons are decoration: whatever holds one names itself, so an icon has no node of its own for
//! a screen reader (`aria-hidden`).

#[rustfmt::skip]
mod icons;

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use gpui_kit::{
    App, IntoElement, ParentElement, Refineable, RenderOnce, SharedString, StyleRefinement, Styled,
    Window, div, px,
};

use super::picture::Picture;

pub use icons::IconName;

/// What a story or a part gives an icon, as `IconProps` names it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconProps {
    pub name: IconName,
    #[serde(default = "IconProps::default_size")]
    pub size: f32,
}

impl IconProps {
    fn default_size() -> f32 {
        Icon::SIZE
    }
}

/// An icon by what it means, `size` px square (14 unless given), in the colour of the text around it
/// (`currentColor`), as it is when painted: a part that turns its words another colour on hover turns its icon with
/// them.
#[derive(IntoElement)]
pub struct Icon {
    name: IconName,
    size: f32,
    /// Its outline filled with its colour, as the web's modules say it (`svg { fill: currentColor }`).
    filled: bool,
    /// What the consumer sets on the root, as a `className` or `style` does.
    style: StyleRefinement,
}

impl Icon {
    /// The size the web kit's `Icon` draws at unless told: 14 px.
    pub const SIZE: f32 = 14.;

    pub fn new(name: IconName) -> Icon {
        Icon {
            name,
            size: Icon::SIZE,
            filled: false,
            style: StyleRefinement::default(),
        }
    }

    /// Filled with its colour, not its outline alone: a pin that holds.
    pub fn filled(mut self, filled: bool) -> Icon {
        self.filled = filled;
        self
    }

    /// From what a story gives it.
    pub fn from_props(props: IconProps) -> Icon {
        Icon::new(props.name).size(props.size)
    }

    /// Its width and height, in px.
    pub fn size(mut self, size: f32) -> Icon {
        self.size = size;
        self
    }
}

impl Styled for Icon {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Icon {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // `flex: none`, before what the consumer sets, as the web's `style` spreads after it.
        let mut icon = div().flex_none().size(px(self.size));
        icon.style().refine(&self.style);
        let drawn = drawing(self.name.file(), self.size);
        icon.child(
            Picture::new(match self.filled {
                true => drawn
                    .replacen(r#"fill="none""#, r#"fill="currentColor""#, 1)
                    .into(),
                false => drawn,
            })
            .square(),
        )
    }
}

/// Iconoir draws on a 24 px grid at 1.5. Scaled down to 11–14 px that is a hairline, so the stroke is set to land near
/// 1.25 px at any size: in the grid's units, between 1.5 and 2.4.
pub fn stroke(size: f32) -> f64 {
    (1.25 * 24. / f64::from(size)).clamp(1.5, 2.4)
}

/// A drawing at a size, as the web's `<svg width height stroke-width>` has it. Each is made once and kept, as a set of
/// drawings at a few sizes is small.
pub fn drawing(file: &'static str, size: f32) -> SharedString {
    static MADE: LazyLock<Mutex<HashMap<(&'static str, u32), SharedString>>> =
        LazyLock::new(Mutex::default);
    let mut made = MADE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    made.entry((file, size.to_bits()))
        .or_insert_with(|| {
            let source = icons::FILES
                .iter()
                .find(|(name, _)| *name == file)
                .map(|(_, source)| *source)
                .unwrap_or_default();
            // The root's stroke alone: a part that keeps its own (the mic's capsule) keeps it, as React leaves it.
            let stroke = stroke(size);
            source
                .replacen(
                    r#"stroke-width="1.5""#,
                    &format!(r#"width="{size}" height="{size}" stroke-width="{stroke}""#),
                    1,
                )
                .into()
        })
        .clone()
}

/// The kit's drawings as an [`AssetSource`](gpui_kit::AssetSource), at `icons/<file>` (`icons/check.svg`), for an app
/// that draws one through `svg().path(…)` rather than [`Icon`]: at Iconoir's own stroke, 1.5. An app's asset source
/// is fixed when it is made, so the kit can't put it in place: an app passes it to `with_assets`, or serves its paths
/// from its own. [`Icon`] doesn't need it.
pub struct Assets;

impl gpui_kit::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(path.strip_prefix("icons/").and_then(|file| {
            icons::FILES
                .iter()
                .find(|(name, _)| *name == file)
                .map(|(_, source)| std::borrow::Cow::Borrowed(source.as_bytes()))
        }))
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        Ok(icons::FILES
            .iter()
            .map(|(file, _)| SharedString::from(format!("icons/{file}")))
            .filter(|asset| asset.starts_with(path))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{IconName, IconProps, icons::FILES, stroke};

    /// `stroke` in Icon.tsx, at the three sizes the product uses and past both ends.
    #[test]
    fn strokes_land_near_a_pixel_and_a_quarter() {
        assert_eq!(stroke(11.), 2.4);
        assert_eq!(stroke(14.), 30. / 14.);
        assert_eq!(stroke(20.), 1.5);
        assert_eq!(stroke(16.), 1.875);
        assert_eq!(stroke(48.), 1.5);
    }

    #[test]
    fn every_name_has_its_drawing() {
        assert_eq!(IconName::ALL.len(), 100);
        for name in IconName::ALL {
            assert!(
                FILES.iter().any(|(file, _)| *file == name.file()),
                "{} draws {}, which isn't in the set",
                name.name(),
                name.file()
            );
        }
        assert_eq!(IconName::Pr.file(), "git-pull-request.svg");
        assert_eq!(IconName::More.file(), "more-dots.svg");
        assert_eq!(IconName::Artifact.file(), IconName::Archive.file());
    }

    #[test]
    fn reads_a_story_s_props() {
        let props: IconProps = serde_json::from_str(r#"{"name":"chevronL"}"#).unwrap();
        assert_eq!(
            props,
            IconProps {
                name: IconName::ChevronL,
                size: 14.
            }
        );
        let props: IconProps =
            serde_json::from_str(r#"{"name":"stillPicture","size":20}"#).unwrap();
        assert_eq!(props.name, IconName::StillPicture);
        assert_eq!(props.size, 20.);
    }

    /// The root's stroke is the one the size sets; the mic's capsule keeps its own.
    #[test]
    fn sets_the_root_s_stroke_alone() {
        let svg = super::drawing(IconName::Mic.file(), 14.);
        assert!(svg.starts_with(r#"<svg width="14" height="14" stroke-width="2.142857142857143""#));
        assert!(svg.contains(r#"<rect x="9" y="2" width="6" height="12" rx="3" stroke="currentColor" stroke-width="1.5">"#));
    }
}
