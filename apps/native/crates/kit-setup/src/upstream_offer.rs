//! `setup/UpstreamOffer`: the one offer made to someone working from a fork, once its host says they can push to the
//! repository it forks: to send new tasks' branches there. Nothing waits on it, so it is drawn quiet, and either
//! answer is final: it isn't made again, and the choice stays in the project's settings.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    foundations::IconName,
    primitives::{AskCard, AskFoot, Button, ButtonSize, ButtonVariant, Problem, ProblemSize},
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, ParentElement, Refineable as _, RenderOnce,
    SharedString, StyleRefinement, Styled, Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/UpstreamOffer/UpstreamOffer.module.css");

/// What a story's JSON gives the offer beside its answers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpstreamOfferProps {
    /// The repository it forks, by its path on its host.
    pub upstream: SharedString,
    /// Why the last answer didn't go through.
    pub error: Option<SharedString>,
}

type Press = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The offer to push new tasks' branches to the repository a fork forks.
#[derive(IntoElement)]
pub struct UpstreamOffer {
    id: ElementId,
    props: UpstreamOfferProps,
    on_accept: Option<Press>,
    on_not_now: Option<Press>,
    style: StyleRefinement,
}

impl UpstreamOffer {
    pub fn new(id: impl Into<ElementId>, upstream: impl Into<SharedString>) -> UpstreamOffer {
        UpstreamOffer {
            id: id.into(),
            props: UpstreamOfferProps {
                upstream: upstream.into(),
                error: None,
            },
            on_accept: None,
            on_not_now: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: UpstreamOfferProps) -> UpstreamOffer {
        self.props = props;
        self
    }

    pub fn error(mut self, error: impl Into<SharedString>) -> UpstreamOffer {
        self.props.error = Some(error.into());
        self
    }

    pub fn on_accept(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> UpstreamOffer {
        self.on_accept = Some(Rc::new(on));
        self
    }

    pub fn on_not_now(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> UpstreamOffer {
        self.on_not_now = Some(Rc::new(on));
        self
    }
}

impl Styled for UpstreamOffer {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for UpstreamOffer {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.upstream_offer;
        let id = self.id;
        let mut card = AskCard::new(id.clone(), IconName::Branch, t.kicker)
            .what(SharedString::from(t.what(&self.props.upstream)))
            .quiet(true)
            .child(el(&STYLES, "stays").tag("p").text(t.stays))
            .when_some(self.props.error, |card, error| {
                card.child(Problem::new((id.clone(), "error"), error).size(ProblemSize::Small))
            })
            .child(
                AskFoot::new()
                    .child(
                        Button::new((id.clone(), "not-now"), t.not_now)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .when_some(self.on_not_now, |button, on| {
                                button.on_click(move |event, window, cx| on(event, window, cx))
                            }),
                    )
                    .child(
                        Button::new((id.clone(), "accept"), t.accept)
                            .size(ButtonSize::Small)
                            .when_some(self.on_accept, |button, on| {
                                button.on_click(move |event, window, cx| on(event, window, cx))
                            }),
                    ),
            );
        card.style().refine(&self.style);
        card
    }
}
