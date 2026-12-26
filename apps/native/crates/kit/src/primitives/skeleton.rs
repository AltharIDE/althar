//! `primitives/Skeleton`: the place of something still being read.

use std::time::Duration;

use althar_tokens as tokens;
use gpui_kit::{
    App, DefiniteLength, ElementId, IntoElement, Refineable, RenderOnce, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _, px, relative,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::{edge, shadows},
    foundations::Moving,
    observe::{Looped, ObservePart},
    primitives::looping::{looping, posed},
    theme::colour,
};

/// `animation: breathe 1.6s var(--ease) infinite alternate`, from whole to 0.55.
const BREATH: Duration = Duration::from_millis(1600);
const FAINTEST: f32 = 0.55;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SkeletonShape {
    /// A line of text: shade, 9px.
    #[default]
    Line,
    /// A block, for a message or a field: shade, 36px.
    Block,
    /// Raised paper, as a card is: 88px.
    Sheet,
}

/// A skeleton's width, as CSS gives it: a length or a share of the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    Px(f32),
    /// A share of the line, from 0 to 1.
    Share(f32),
}

impl Width {
    /// As a story writes it: `"60%"`, `"120px"`, or a number of px.
    pub fn parse(css: &str) -> Option<Width> {
        let css = css.trim();
        if let Some(share) = css.strip_suffix('%') {
            return share
                .trim()
                .parse::<f32>()
                .ok()
                .map(|share| Width::Share(share / 100.));
        }
        css.strip_suffix("px")
            .unwrap_or(css)
            .trim()
            .parse()
            .ok()
            .map(Width::Px)
    }
}

impl From<Width> for DefiniteLength {
    fn from(width: Width) -> DefiniteLength {
        match width {
            Width::Px(width) => px(width).into(),
            Width::Share(share) => relative(share),
        }
    }
}

/// The place of something still being read: its shape in the page's own shade, with no words, breathing slowly. A
/// screen shows it only when a read takes longer than a glance, and arranges it as what it stands for will be: a line
/// of text, a block, or a sheet like a card. Decoration: whatever holds it says what is being read. With less motion it
/// holds still.
#[derive(IntoElement)]
pub struct Skeleton {
    id: ElementId,
    width: Width,
    height: Option<f32>,
    shape: SkeletonShape,
    /// What the consumer sets on the root, as a `className` or `style` does.
    style: StyleRefinement,
}

impl Skeleton {
    pub fn new(id: impl Into<ElementId>) -> Skeleton {
        Skeleton {
            id: id.into(),
            width: Width::Share(1.),
            height: None,
            shape: SkeletonShape::Line,
            style: StyleRefinement::default(),
        }
    }

    /// How wide: a length or a share of the line; all of it unless told.
    pub fn width(mut self, width: Width) -> Skeleton {
        self.width = width;
        self
    }

    /// How tall, in px: its shape's unless told.
    pub fn height(mut self, height: f32) -> Skeleton {
        self.height = Some(height);
        self
    }

    pub fn shape(mut self, shape: SkeletonShape) -> Skeleton {
        self.shape = shape;
        self
    }
}

impl Styled for Skeleton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Skeleton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        // There and back (`alternate`): a round each way, eased on the way it's going, as CSS eases a reversed
        // round's directed progress.
        let breath = |at: f32| {
            let directed = if at < 0.5 { at * 2. } else { 2. - at * 2. };
            1. + (FAINTEST - 1.) * tokens::EASE.sample(directed)
        };
        // The scene fades it, but while the gallery captures.
        let pose = posed(move |at| (1., breath(at)));
        let moving = Moving::of(self.id.clone(), BREATH * 2, pose, window, cx);
        let looped = match &moving {
            Some(_) => None,
            None => looping(&self.id, BREATH * 2, window, cx),
        };
        let opacity = looped.map_or(1., breath);
        let height = self.height.unwrap_or(match self.shape {
            SkeletonShape::Line => 9.,
            SkeletonShape::Block => 36.,
            SkeletonShape::Sheet => 88.,
        });
        let mut skeleton = div()
            .flex_none()
            .max_w_full()
            .w(DefiniteLength::from(self.width))
            .h(px(height))
            .opacity(opacity)
            .map(|skeleton| match self.shape {
                SkeletonShape::Line => skeleton.rounded(px(tokens::R_SM)).bg(colour(theme.track)),
                SkeletonShape::Block => skeleton.rounded(px(tokens::R)).bg(colour(theme.track)),
                SkeletonShape::Sheet => {
                    let mut lift = vec![edge(1., colour(theme.line))];
                    lift.extend(shadows(theme.lift_card));
                    skeleton
                        .rounded(px(tokens::R))
                        .bg(colour(theme.n_1))
                        .shadow(lift)
                }
            });
        skeleton.style().refine(&self.style);
        // Sampled as the web samples it: a part that breathes for as long as it is shown. Its opacity is the one it is
        // painted with, which the capture reads from the part itself.
        let breathing = Looped::default();
        if let Some(moving) = moving {
            let skeleton = skeleton.looping_part("skeleton", breathing);
            return moving.draw(skeleton).into_any_element();
        }
        match looped {
            Some(_) => skeleton
                .looping_part("skeleton", breathing)
                .into_any_element(),
            None => skeleton.part("skeleton").into_any_element(),
        }
    }
}
