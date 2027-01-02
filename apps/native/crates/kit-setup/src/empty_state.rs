//! `setup/EmptyState`: what a part of the settings will hold, while it holds nothing: its mark in a round glyph,
//! what will be here as its title, one line on how it gets here, and what to press, where there is something.

use althar_kit::{
    css::{Module, el},
    foundations::{Icon, IconName},
    primitives::{Heading, HeadingLevel},
};
use gpui_kit::{
    AnyElement, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/EmptyState/EmptyState.module.css");

/// `card` stands alone where a section's content would be; `flush` sits inside a sheet or a list already drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EmptyStateVariant {
    #[default]
    Card,
    Flush,
}

/// A designed empty state: a mark, what will be here, how it gets here, and what to press.
#[derive(IntoElement)]
pub struct EmptyState {
    id: ElementId,
    title: SharedString,
    line: SharedString,
    icon: Option<IconName>,
    mark: Option<AnyElement>,
    actions: Vec<AnyElement>,
    variant: EmptyStateVariant,
    heading_level: HeadingLevel,
    style: StyleRefinement,
}

impl EmptyState {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        line: impl Into<SharedString>,
    ) -> EmptyState {
        EmptyState {
            id: id.into(),
            title: title.into(),
            line: line.into(),
            icon: None,
            mark: None,
            actions: Vec::new(),
            variant: EmptyStateVariant::Card,
            heading_level: HeadingLevel::H3,
            style: StyleRefinement::default(),
        }
    }

    /// The section's mark, drawn in the round glyph.
    pub fn icon(mut self, icon: IconName) -> EmptyState {
        self.icon = Some(icon);
        self
    }

    /// A mark of its own in the glyph's place; wins over `icon`.
    pub fn mark(mut self, mark: impl IntoElement) -> EmptyState {
        self.mark = Some(mark.into_any_element());
        self
    }

    /// What to press.
    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> EmptyState {
        self.actions = actions.into_iter().collect();
        self
    }

    pub fn variant(mut self, variant: EmptyStateVariant) -> EmptyState {
        self.variant = variant;
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> EmptyState {
        self.heading_level = level;
        self
    }
}

impl Styled for EmptyState {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, _: &mut gpui_kit::App) -> impl IntoElement {
        let card = self.variant == EmptyStateVariant::Card;
        let glyph = match (self.mark, self.icon) {
            (Some(mark), _) => Some(mark),
            (None, Some(icon)) => Some(
                Icon::new(icon)
                    .size(if card { 17. } else { 15. })
                    .into_any_element(),
            ),
            (None, None) => None,
        };
        let tag = match self.heading_level {
            HeadingLevel::H1 => "h1",
            HeadingLevel::H2 => "h2",
            HeadingLevel::H3 => "h3",
            HeadingLevel::H4 => "h4",
            HeadingLevel::H5 => "h5",
            HeadingLevel::H6 => "h6",
        };
        let id = self.id;
        el(&STYLES, if card { "empty card" } else { "empty flush" })
            .tag("section")
            .on(div()
                .id(id.clone())
                .role(Role::Region)
                .aria_label(self.title.clone()))
            .observed()
            .refine(&self.style)
            .when_some(glyph, |empty, glyph| {
                empty.child(
                    el(&STYLES, "glyph")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .element(glyph),
                )
            })
            .child(
                el(&STYLES, "words")
                    .child(el(&STYLES, "title").tag(tag).styling(Heading::new(
                        (id, "title"),
                        self.heading_level,
                        self.title,
                    )))
                    .child(el(&STYLES, "line").tag("p").text(self.line))
                    .when(!self.actions.is_empty(), |words| {
                        words.child(
                            self.actions
                                .into_iter()
                                .fold(el(&STYLES, "actions"), |actions, action| {
                                    actions.element(action)
                                }),
                        )
                    }),
            )
    }
}
