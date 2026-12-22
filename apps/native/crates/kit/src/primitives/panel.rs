//! `primitives/Panel`: a sheet of settings on the page, named by its title.

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, div, prelude::FluentBuilder as _, px, relative,
};

use crate::{
    ActiveTheme,
    control::edge,
    observe::Observe as _,
    primitives::{Heading, HeadingLevel},
    text::{
        Tracking, Typed as _,
        inline::{Inline, Span},
    },
    theme::colour,
};

/// The root's `line-height: 1.45`, which the head's lines inherit.
const LINE: f32 = 1.45;
/// The root's 13px, whose line a head's smaller words sit in.
const ROOT: f32 = 13.;

/// A sheet of settings on the page: a kicker, a title and a line under it, then its rows
/// ([`crate::primitives::FormRow`]), then a foot. Named by its title: a region where you read and change it in place,
/// a form ([`Panel::form`]) where you submit it, whose head and foot are then its banner and its content info.
///
/// Its rows stack when it is narrow: a row reads its own width, which is the panel's, since GPUI has no container
/// queries (`FormRow`'s doc).
#[derive(IntoElement)]
pub struct Panel {
    id: ElementId,
    title: SharedString,
    kicker: Option<SharedString>,
    lede: Option<SharedString>,
    foot: Vec<AnyElement>,
    children: Vec<AnyElement>,
    heading_level: HeadingLevel,
    form: bool,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Panel {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Panel {
        Panel {
            id: id.into(),
            title: title.into(),
            kicker: None,
            lede: None,
            foot: Vec::new(),
            children: Vec::new(),
            heading_level: HeadingLevel::H2,
            form: false,
            style: StyleRefinement::default(),
        }
    }

    /// Whose it is, above the title: Kestrel · project rules.
    pub fn kicker(mut self, kicker: impl Into<SharedString>) -> Panel {
        self.kicker = Some(kicker.into());
        self
    }

    /// A line under the title.
    pub fn lede(mut self, lede: impl Into<SharedString>) -> Panel {
        self.lede = Some(lede.into());
        self
    }

    /// A last line, or the buttons that submit it: each laid in the foot's row.
    pub fn foot(mut self, foot: impl IntoIterator<Item = AnyElement>) -> Panel {
        self.foot.extend(foot);
        self
    }

    /// The title's rank in the page's outline: 2 unless told.
    pub fn heading_level(mut self, level: HeadingLevel) -> Panel {
        self.heading_level = level;
        self
    }

    /// A panel you submit rather than change in place (`as="form"`).
    pub fn form(mut self, form: bool) -> Panel {
        self.form = form;
        self
    }
}

impl ParentElement for Panel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Panel {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Panel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let id = self.id.clone();
        let form = self.form;
        let mut panel = div()
            .id(self.id)
            .role(if form { Role::Form } else { Role::Region })
            .aria_label(self.title.clone())
            .rounded(px(tokens::R_LG))
            .bg(colour(theme.n_1))
            .shadow(vec![edge(1., colour(theme.line_2))]);
        panel.style().refine(&self.style);

        // `<header>`: a banner only in a form; in a section it is a group of no role.
        let head = div()
            .id((id.clone(), "head"))
            .when(form, |head| head.role(Role::Banner))
            .pt(px(20.))
            .px(px(22.))
            .pb(px(18.))
            .when_some(self.kicker, |head, kicker| {
                head.child(
                    // A span in the head's line: its words in the root's line box.
                    div().line_height(relative(LINE)).text_size(px(ROOT)).child(
                        Inline::new().span(
                            Span::new()
                                .text_size(px(11.5))
                                .text_color(colour(theme.t_3)),
                            |words| words.text(kicker),
                        ),
                    ),
                )
            })
            .child(
                Heading::new((id.clone(), "title"), self.heading_level, self.title)
                    .mt(px(4.))
                    .mb(px(0.))
                    .text_size(px(17.))
                    .line_height(relative(LINE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .tracking(Tracking::Em(-0.01))
                    .text_color(colour(theme.t_1)),
            )
            .when_some(self.lede, |head, lede| {
                head.child(
                    div()
                        .mt(px(4.))
                        .text_size(px(12.5))
                        .line_height(relative(LINE))
                        .text_color(colour(theme.t_3))
                        .child(lede),
                )
            });

        let foot = (!self.foot.is_empty()).then(|| {
            div()
                .id((id, "foot"))
                .when(form, |foot| foot.role(Role::ContentInfo))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .pt(px(12.))
                .px(px(22.))
                .pb(px(14.))
                .border_t_1()
                .border_color(colour(theme.line))
                .text_size(px(11.5))
                .line_height(relative(1.5))
                .text_color(colour(theme.t_3))
                .children(self.foot)
        });

        panel
            .child(head.observe())
            .children(self.children)
            .when_some(foot, |panel, foot| panel.child(foot.observe()))
            .observe()
    }
}
