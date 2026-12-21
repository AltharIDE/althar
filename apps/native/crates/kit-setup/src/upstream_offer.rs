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

#[cfg(test)]
mod tests {
    use althar_kit::observe::Node;
    use gpui_kit::{IntoElement as _, Role};

    use super::UpstreamOffer;
    use crate::harness::{Count, app, click, frame, nodes, open};

    fn painted(cx: &mut gpui_kit::VisualTestContext) -> String {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    fn button(nodes: &[Node], name: &str) -> Node {
        nodes
            .iter()
            .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("no button named {name:?}"))
            .clone()
    }

    #[test]
    fn asks_says_what_stays_and_takes_either_answer() {
        let (accept, not_now) = (Count::default(), Count::default());
        let mut app = app();
        let cx = open(&mut app, {
            let (accept, not_now) = (accept.clone(), not_now.clone());
            move |_, _| {
                let (accept, not_now) = (accept.clone(), not_now.clone());
                UpstreamOffer::new("offer", "AltharIDE/althar")
                    .on_accept(move |_, _, _| accept.bump())
                    .on_not_now(move |_, _, _| not_now.bump())
                    .into_any_element()
            }
        });
        let said = painted(cx);
        assert!(said.contains(
            "You can push to AltharIDE/althar now. Push new tasks’ branches there instead of your fork?"
        ), "{said}");
        assert!(
            said.contains("Pull requests already open stay on your fork."),
            "{said}"
        );
        let found = nodes(cx);
        assert!(!found.iter().any(|node| node.node.role() == Role::Alert));
        click(button(&found, "Not now").bounds.center(), cx);
        assert_eq!(not_now.get(), 1);
        let found = nodes(cx);
        click(button(&found, "Push there").bounds.center(), cx);
        assert_eq!(accept.get(), 1);
        assert_eq!(not_now.get(), 1);
    }

    #[test]
    fn says_why_an_answer_didnt_go_through() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            UpstreamOffer::new("offer", "AltharIDE/althar")
                .on_accept(|_, _, _| {})
                .on_not_now(|_, _, _| {})
                .error("You can’t push there yet.")
                .into_any_element()
        });
        let said = painted(cx);
        let found = nodes(cx);
        let alert = found
            .iter()
            .find(|node| node.node.role() == Role::Alert)
            .expect("the alert");
        let lines = cx.update(|window, _| althar_kit::observe::painted_text(window));
        let words: Vec<String> = lines[alert.lines.clone()]
            .iter()
            .map(|line| line.text.to_string())
            .collect();
        assert_eq!(words.join(" "), "You can’t push there yet.", "{said}");
    }
}
