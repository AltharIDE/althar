//! `primitives/Problem`: something that failed, said where it failed.

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, OverflowWrap, ParentElement,
    Refineable, RenderOnce, Role, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt, Live},
    foundations::{Icon, IconName},
    observe::Observe,
    theme::colour,
};

/// `line-height: 1.45`.
const LINE: f32 = 1.45;
/// `.banner:has(> .action) { --beside: 26px }`: the height of the button beside it.
const BESIDE: f32 = 26.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProblemSize {
    #[default]
    Default,
    /// In a row, a card or under a field.
    Small,
}

/// What a story's JSON gives a problem beside its words and its fix.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProblemProps {
    pub size: ProblemSize,
    /// Standing on its own, where it is the only thing to say: on a faint wash of the danger colour.
    pub banner: bool,
}

/// Something that failed, said where it failed: a mark and the words in the danger colour, so it reads as an error by
/// its shape as well as its colour, and what fixes it beside them. Announced as it appears (`role="alert"`, which is
/// assertive).
///
/// CSS's `text-wrap: pretty` has no counterpart in GPUI: its lines break where they fill. A long path breaks anywhere
/// rather than running past the edge (`overflow-wrap: anywhere`).
#[derive(IntoElement)]
pub struct Problem {
    id: ElementId,
    words: AnyElement,
    action: Option<AnyElement>,
    props: ProblemProps,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Problem {
    /// What went wrong, in plain words: "Claude Code is signed out.", not "Authentication required".
    pub fn new(id: impl Into<ElementId>, words: impl IntoElement) -> Problem {
        Problem {
            id: id.into(),
            words: words.into_any_element(),
            action: None,
            props: ProblemProps::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: ProblemProps) -> Problem {
        self.props = props;
        self
    }

    pub fn size(mut self, size: ProblemSize) -> Problem {
        self.props.size = size;
        self
    }

    pub fn banner(mut self, banner: bool) -> Problem {
        self.props.banner = banner;
        self
    }

    /// What fixes it, beside the words: Sign in again, Try again, Choose another folder.
    pub fn action(mut self, action: impl IntoElement) -> Problem {
        self.action = Some(action.into_any_element());
        self
    }
}

impl Styled for Problem {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Problem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let small = self.props.size == ProblemSize::Small;
        let banner = self.props.banner;
        let (size, mark) = if small { (11.5, 12.) } else { (12.5, 13.) };
        let line = size * LINE;
        let beside = banner && self.action.is_some();
        // The mark sits on the first line, in its middle; with its fix beside it on a banner, in the middle of the
        // button's height, and the words' first line too.
        let mark_top = if beside {
            (BESIDE - mark) / 2.
        } else {
            (line - mark) / 2.
        };
        let mut problem = div()
            .id(self.id)
            .role(Role::Alert)
            .flex()
            .items_start()
            .gap(px(match (banner, small) {
                (true, _) => 8.,
                (false, true) => 5.,
                (false, false) => 6.,
            }))
            .min_w(px(0.))
            .text_size(px(size))
            .line_height(px(line))
            .text_color(colour(theme.danger))
            .overflow_wrap(OverflowWrap::Anywhere)
            .when(banner, |problem| {
                problem
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(tokens::R_LG))
                    .bg(colour(theme.danger_dim))
            });
        problem.style().refine(&self.style);
        problem
            .child(
                Icon::new(IconName::Problem)
                    .size(mark)
                    .mt(px(mark_top))
                    .when(banner, |mark| mark.text_color(colour(theme.danger))),
            )
            .child(
                div()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .min_w(px(0.))
                    .when(banner, |words| words.text_color(colour(theme.t_1)))
                    .when(beside, |words| words.py(px((BESIDE - line) / 2.)))
                    .child(self.words),
            )
            .when_some(self.action, |problem, action| {
                problem.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.))
                        .text_color(colour(theme.t_1))
                        .map(|fix| match beside {
                            true => fix.self_start(),
                            false => fix.self_center().my(px(-2.)),
                        })
                        .child(action),
                )
            })
            .aria(Aria {
                live: Some(Live::Assertive),
                ..Aria::default()
            })
            .observe()
    }
}
