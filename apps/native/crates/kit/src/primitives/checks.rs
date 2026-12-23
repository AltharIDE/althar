//! `primitives/Checks`: what a change was checked by, in order.

use althar_tokens as tokens;
use gpui_kit::{
    App, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Refineable,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::{eased_over, edge},
    foundations::{CheckState, Icon, IconName},
    observe::Observe as _,
    primitives::{LiveDot, ModelInfo, ModelList, VisuallyHidden},
    theme::colour,
};

/// One check of a change.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChangeCheck {
    pub id: SharedString,
    pub name: SharedString,
    pub state: CheckState,
    /// What it found, or where it is: 216 passed, reading the diff · 6m.
    #[serde(default)]
    pub detail: Option<SharedString>,
    /// Who ran it, for a review.
    #[serde(default)]
    pub by: Option<Vec<ModelInfo>>,
    /// A project rule added it.
    #[serde(default)]
    pub added: bool,
}

/// What a change was checked by, in order: tests, reviews, anything a rule added. A review names who did it. One
/// running is cobalt, one held on your call violet, one that failed red; the rest are ink. A check that settles turns,
/// rather than flips, to how it ended.
#[derive(IntoElement)]
pub struct Checks {
    id: ElementId,
    checks: Vec<ChangeCheck>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Checks {
    pub fn new(id: impl Into<ElementId>, checks: Vec<ChangeCheck>) -> Checks {
        Checks {
            id: id.into(),
            checks,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for Checks {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Skipped ones last, the rest in the order given.
pub fn skipped_last(checks: &[ChangeCheck]) -> Vec<ChangeCheck> {
    let (skipped, rest): (Vec<_>, Vec<_>) = checks
        .iter()
        .cloned()
        .partition(|check| check.state == CheckState::Skipped);
    rest.into_iter().chain(skipped).collect()
}

/// How many passed, for a heading: 3 of 4.
pub fn passed_of(checks: &[ChangeCheck]) -> usize {
    checks
        .iter()
        .filter(|check| check.state == CheckState::Passed)
        .count()
}

impl RenderOnce for Checks {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let words = &althar_words::words().kit.primitives.checks;
        let mut list = div().id(self.id.clone()).role(Role::List).flex().flex_col();
        list.style().refine(&self.style);
        let rows = self.checks.into_iter().enumerate().map(|(i, check)| {
            let row_id = ElementId::from((self.id.clone(), check.id.clone()));
            let state = check.state;
            let quiet = matches!(state, CheckState::Queued | CheckState::Skipped);
            // `transition: background var(--enter) var(--ease-out), color var(--enter) var(--ease-out)`.
            let (wash, ink) = match state {
                CheckState::Passed => (colour(theme.chip), colour(theme.t_1)),
                CheckState::Failed => (colour(theme.danger).opacity(0.12), colour(theme.danger)),
                _ => (Hsla::transparent_black(), colour(theme.t_1)),
            };
            let wash = eased_over(
                (row_id.clone(), "wash"),
                wash,
                tokens::ENTER,
                tokens::EASE_OUT,
                window,
                cx,
            );
            let ink = eased_over(
                (row_id.clone(), "ink"),
                ink,
                tokens::ENTER,
                tokens::EASE_OUT,
                window,
                cx,
            );
            let mark = div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(16.))
                .mt(px(1.))
                .rounded_full()
                .bg(wash)
                .text_color(ink)
                .map(|mark| match state {
                    CheckState::Queued => mark.shadow(vec![edge(1.5, colour(theme.n_5))]),
                    CheckState::Skipped => mark
                        .border(px(1.5))
                        .border_dashed()
                        .border_color(colour(theme.n_5))
                        .opacity(0.6),
                    _ => mark,
                })
                .map(|mark| match state {
                    CheckState::Passed => mark.child(Icon::new(IconName::Check).size(10.)),
                    CheckState::Failed => mark.child(Icon::new(IconName::Close).size(10.)),
                    CheckState::Running => {
                        mark.child(LiveDot::new((row_id.clone(), "live")).ping(true))
                    }
                    CheckState::Held => {
                        mark.child(div().size(px(7.)).rounded_full().bg(colour(theme.signal)))
                    }
                    CheckState::Queued | CheckState::Skipped => mark,
                });
            let state_words = match state {
                CheckState::Passed => words.state.passed,
                CheckState::Running => words.state.running,
                CheckState::Held => words.state.held,
                CheckState::Queued => words.state.queued,
                CheckState::Failed => words.state.failed,
                CheckState::Skipped => words.state.skipped,
            };
            let name = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(8.))
                .gap_y(px(4.))
                .text_size(px(12.5))
                .font_weight(if quiet {
                    FontWeight::NORMAL
                } else {
                    FontWeight(550.)
                })
                .text_color(colour(if quiet { theme.t_3 } else { theme.t_1 }))
                .child(
                    div()
                        .relative()
                        .child(check.name.clone())
                        .child(VisuallyHidden::new(format!(", {state_words}"))),
                )
                .when_some(check.by.filter(|by| !by.is_empty()), |name, by| {
                    name.child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(colour(theme.t_2))
                            .child(ModelList::new((row_id.clone(), "by"), by).short(true)),
                    )
                })
                .when(check.added, |name| {
                    name.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(colour(theme.t_3))
                            .child(Icon::new(IconName::Plus).size(9.))
                            .child(words.added),
                    )
                });
            let detail = check.detail.map(|detail| {
                let title = detail.clone();
                let ink = match state {
                    CheckState::Running => theme.live,
                    CheckState::Held => theme.signal,
                    CheckState::Failed => theme.danger,
                    _ => theme.t_3,
                };
                let detail = div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(11.5))
                    .text_color(colour(ink))
                    .child(detail);
                crate::css::titled::titled(detail, (row_id.clone(), "detail").into(), &title)
            });
            div()
                .id(row_id.clone())
                .role(Role::ListItem)
                .flex()
                .items_start()
                .gap(px(10.))
                .py(px(7.))
                .when(i > 0, |row| {
                    row.border_t_1().border_color(colour(theme.line))
                })
                .child(mark)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .min_w(px(0.))
                        .child(name)
                        .children(detail),
                )
                .observe()
        });
        list.children(rows.collect::<Vec<_>>()).observe()
    }
}
