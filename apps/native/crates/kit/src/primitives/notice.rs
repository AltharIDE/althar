//! `primitives/Notice`: a short note at the head of a dialog or a section, about what is there as a whole.

use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, RenderOnce, Role,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    css::{Module, el},
    foundations::{Icon, IconName},
};

static STYLES: Module = Module::new("primitives/Notice/Notice.module.css");

/// Its glyph's size, as its `<Icon size={14}>` and `.notice`'s `--mark` say it.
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&STYLES, "notice")
            .on(div().id(self.id).role(Role::Note))
            .observed()
            .refine(&self.style)
            .child(
                el(&STYLES, "mark")
                    .tag("svg")
                    .styling(Icon::new(self.props.icon).size(MARK)),
            )
            .child(
                el(&STYLES, "words")
                    .tag("span")
                    .child(el(&STYLES, "title").tag("span").element(self.title))
                    .when_some(self.body, |words, body| {
                        words.child(el(&STYLES, "body").tag("span").element(body))
                    }),
            )
    }
}
