//! `primitives/Notice`: a short note at the head of a dialog or a section, about what is there as a whole.

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Refineable, RenderOnce, Role, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::edge,
    foundations::{Icon, IconName},
    observe::Observe,
    theme::colour,
};

/// `.notice`'s `font-size: 12.5px; line-height: 1.45`, and its glyph's size (`--mark`).
const SIZE: f32 = 12.5;
const LINE: f32 = 1.45;
const MARK: f32 = 14.;

/// What a story's JSON gives a notice beside its words.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NoticeProps {
    pub icon: IconName,
}

impl Default for NoticeProps {
    fn default() -> NoticeProps {
        NoticeProps {
            icon: IconName::Info,
        }
    }
}

/// A short note at the head of a dialog or a section, about what is there as a whole rather than any one field: that
/// something is still experimental, or not out yet. A quiet wash with a glyph, a line in ink and, where it helps, a
/// line under it. Not a problem: a problem says what went wrong ([`crate::primitives::Problem`]).
///
/// CSS's `text-wrap: pretty` (no line left with one word) has no counterpart in GPUI: its lines break where they fill.
#[derive(IntoElement)]
pub struct Notice {
    id: ElementId,
    title: AnyElement,
    body: Option<AnyElement>,
    props: NoticeProps,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Notice {
    /// A notice whose line says `title`: words, or what holds them.
    pub fn new(id: impl Into<ElementId>, title: impl IntoElement) -> Notice {
        Notice {
            id: id.into(),
            title: title.into_any_element(),
            body: None,
            props: NoticeProps::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: NoticeProps) -> Notice {
        self.props = props;
        self
    }

    pub fn icon(mut self, icon: IconName) -> Notice {
        self.props.icon = icon;
        self
    }

    /// What the person can do with it, where they need more than the line.
    pub fn body(mut self, body: impl IntoElement) -> Notice {
        self.body = Some(body.into_any_element());
        self
    }
}

impl Styled for Notice {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let mut notice = div()
            .id(self.id)
            .role(Role::Note)
            .flex()
            .items_start()
            .gap(px(9.))
            .min_w(px(0.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(tokens::R_LG))
            .bg(colour(theme.well))
            .shadow(vec![edge(1., colour(theme.line_2))])
            .text_size(px(SIZE))
            .line_height(px(SIZE * LINE));
        notice.style().refine(&self.style);
        notice
            .child(
                // `margin-top: calc((1lh - var(--mark)) / 2)`: on the first line, in its middle.
                Icon::new(self.props.icon)
                    .size(MARK)
                    .mt(px((SIZE * LINE - MARK) / 2.))
                    .text_color(colour(theme.t_3)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w(px(0.))
                    .child(
                        div()
                            .font_weight(FontWeight(550.))
                            .text_color(colour(theme.t_1))
                            .child(self.title),
                    )
                    .when_some(self.body, |words, body| {
                        words.child(div().text_color(colour(theme.t_2)).child(body))
                    }),
            )
            .observe()
    }
}
