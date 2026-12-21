//! `SettingFigures`: how often something happened, as a few numbers in a line: a tally, never a chart.

use althar_kit::css::el;
use gpui_kit::{App, IntoElement, RenderOnce, SharedString, Window, prelude::FluentBuilder as _};
use serde::Deserialize;

use super::PARTS;
use crate::said::Said;

/// One number and what it counts.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SettingFigure {
    #[serde(deserialize_with = "figure")]
    pub figure: SharedString,
    pub name: SharedString,
}

/// A figure as the web takes it: a number or a string.
fn figure<'de, D: serde::Deserializer<'de>>(from: D) -> Result<SharedString, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Figure {
        Number(f64),
        Words(String),
    }
    Ok(match Figure::deserialize(from)? {
        // As JavaScript prints a number: a whole one with no point.
        Figure::Number(number) if number.fract() == 0. => format!("{number:.0}").into(),
        Figure::Number(number) => number.to_string().into(),
        Figure::Words(words) => words.into(),
    })
}

/// What a story's JSON gives the figures.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SettingFiguresProps {
    pub items: Vec<SettingFigure>,
}

/// A few numbers in a line.
#[derive(IntoElement)]
pub struct SettingFigures {
    items: Vec<SettingFigure>,
    foot: Option<Said>,
}

impl SettingFigures {
    pub fn new(items: Vec<SettingFigure>) -> SettingFigures {
        SettingFigures { items, foot: None }
    }

    /// A line under them.
    pub fn foot(mut self, foot: impl Into<Said>) -> SettingFigures {
        self.foot = Some(foot.into());
        self
    }
}

impl RenderOnce for SettingFigures {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&PARTS, "figures")
            .children(self.items.into_iter().map(|one| {
                el(&PARTS, "figure")
                    .tag("span")
                    .child(althar_kit::css::El::new().tag("b").text(one.figure))
                    .text(format!(" {}", one.name))
            }))
            .when_some(self.foot, |figures, foot| {
                figures.child(foot.into(el(&PARTS, "figuresFoot").tag("span")))
            })
    }
}
