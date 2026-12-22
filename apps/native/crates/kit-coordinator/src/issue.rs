//! `coordinator/Issue`: an issue a task works from. [`IssueRef`] is the short reference a task's card carries: the
//! tracker's mark and the issue's id, and the others it also works from.

use althar_kit::{
    css::{El, Module, el},
    foundations::{Brand, BrandMark},
};
use gpui_kit::{App, IntoElement, RenderOnce, SharedString, Window, prelude::FluentBuilder as _};
use serde::Deserialize;

static STYLES: Module = Module::new("coordinator/Issue/Issue.module.css");

/// A reference to one issue.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueRefProps {
    #[serde(default)]
    pub mark: Option<Brand>,
    pub id: SharedString,
    #[serde(default)]
    pub linear: Option<bool>,
    #[serde(default)]
    pub also: Vec<IssueRefProps>,
}

/// A task's issue, short: its mark and id, and any others it works from too.
#[derive(IntoElement)]
pub struct IssueRef {
    props: IssueRefProps,
}

impl IssueRef {
    pub fn new(props: IssueRefProps) -> IssueRef {
        IssueRef { props }
    }

    /// As an element of the consumer's tree, so its selectors reach it.
    pub fn el(self) -> El {
        let props = self.props;
        let one = |issue: &IssueRefProps| {
            el(&STYLES, "from")
                .tag("span")
                .when_some(issue.mark, |from, mark| {
                    from.child(
                        El::new()
                            .tag("svg")
                            .when(issue.linear == Some(true), |mark| {
                                mark.class(&STYLES, "fromLinear")
                            })
                            .styling(BrandMark::new(mark).size(11.)),
                    )
                })
                .child(el(&STYLES, "fromId").tag("span").text(issue.id.clone()))
        };
        let first = one(&props);
        if props.also.is_empty() {
            return first;
        }
        el(&STYLES, "froms")
            .tag("span")
            .child(first)
            .children(props.also.iter().map(one))
    }
}

impl RenderOnce for IssueRef {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.el()
    }
}
