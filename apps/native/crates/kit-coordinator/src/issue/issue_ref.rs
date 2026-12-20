//! `IssueRef` (`coordinator/Issue/Issue.tsx`): where a task came from, inline, as the tracker's mark and the issue's
//! key; for several, each.

use althar_kit::{
    ActiveTheme,
    fonts::Family,
    foundations::{Brand, BrandMark},
    text::{Line, Type, Typed},
    theme::colour,
};
use gpui_kit::{
    App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, prelude::*, px,
};
use serde::Deserialize;

/// `.fromId`'s `font: 11px var(--mono)`: the shorthand puts the line height back to `normal`, which for JetBrains Mono
/// is its ascent and descent, 1.32 times its size.
const ID: Type = Type::new(400., 11., Line::Times(1.32), Family::Mono);

/// One issue a task came from, as `IssueRefProps` has it without `also`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IssueRefOne {
    /// The tracker's mark.
    pub mark: Option<Brand>,
    /// The issue's key: KES-231.
    pub id: SharedString,
    /// Draw the mark in Linear's colour.
    pub linear: bool,
}

/// `IssueRefProps`: the issue a task came from, and the others after it, each on its own tracker.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IssueRefProps {
    #[serde(flatten)]
    pub first: IssueRefOne,
    pub also: Vec<IssueRefOne>,
}

/// Where a task came from, inline: the tracker's mark and the issue's key (`.from`); for several, each, 8px apart
/// (`.froms`).
///
/// On the web it is `inline-flex` with `vertical-align: -1px`, set in the line of the text around it; here it is a
/// row of its own, which the part holding it sets beside its words.
#[derive(IntoElement)]
pub struct IssueRef {
    props: IssueRefProps,
}

impl IssueRef {
    pub fn new(props: IssueRefProps) -> IssueRef {
        IssueRef { props }
    }
}

impl RenderOnce for IssueRef {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let linear = colour(cx.theme().tokens.linear);
        let one = |issue: IssueRefOne| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .when_some(issue.mark, |from, mark| {
                    from.child(
                        BrandMark::new(mark)
                            .size(11.)
                            .when(issue.linear, |mark| mark.text_color(linear)),
                    )
                })
                .child(div().type_style(ID).child(issue.id))
        };
        let IssueRefProps { first, also } = self.props;
        match also.is_empty() {
            true => one(first),
            false => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(one(first))
                .children(also.into_iter().map(one)),
        }
    }
}
