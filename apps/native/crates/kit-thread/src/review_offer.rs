//! `thread/ReviewOffer`: a review a lead or the coordinator offered a task as its work turned real with none: a quiet
//! line of the thread, by its reviewer. Add puts that reviewer on; No thanks turns it down. Answered, the line says
//! what came of it.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{LinkButton, Problem, ProblemSize},
};
use althar_words::{types::ReviewOfferText, words};
use gpui_kit::{
    App, ElementId, IntoElement, RenderOnce, SharedString, Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/ReviewOffer/ReviewOffer.module.css");

/// What a story's JSON gives an offer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewOfferProps {
    /// Who would review it: the model, as its picker names it.
    pub who: SharedString,
    /// What it asks, where it names the task.
    pub ask: Option<SharedString>,
    /// One of the two is under way.
    pub busy: bool,
    /// Why the last press didn't go through, in a line.
    pub error: Option<SharedString>,
    /// Answered: who reviews it now, `Some(None)` where nobody does; `None` while the offer stands.
    #[serde(deserialize_with = "present")]
    pub answered: Option<Option<SharedString>>,
}

/// A field that is there, even as `null`, as `Some`.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(de).map(Some)
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// A review offered, in a quiet line.
#[derive(IntoElement)]
pub struct ReviewOffer {
    id: ElementId,
    props: ReviewOfferProps,
    on_add: Option<Then>,
    on_decline: Option<Then>,
    text: ReviewOfferText,
}

impl ReviewOffer {
    pub fn new(id: impl Into<ElementId>, props: ReviewOfferProps) -> ReviewOffer {
        ReviewOffer {
            id: id.into(),
            props,
            on_add: None,
            on_decline: None,
            text: words().kit.thread.review_offer,
        }
    }

    pub fn on_add(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ReviewOffer {
        self.on_add = Some(Rc::new(on));
        self
    }

    pub fn on_decline(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ReviewOffer {
        self.on_decline = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ReviewOffer {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let ReviewOffer {
            id,
            props,
            on_add,
            on_decline,
            text: t,
        } = self;
        let child = |what: &str| {
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.to_owned().into())
        };
        let button = |name: &str, label: String, on: Option<Then>, class: &'static str| {
            let mut button = LinkButton::new(child(name), label).disabled(props.busy);
            if let Some(on) = on {
                button = button.on_click(move |_, window, cx| on(window, cx));
            }
            // a link button's disabled ink is over a consumer's (`.link:disabled` outranks `.decline`)
            match (props.busy, class) {
                (true, "decline") => El::new().tag("button").styling(button),
                _ => el(&STYLES, class).tag("button").styling(button),
            }
        };
        let mut line = el(&STYLES, "line").tag("p").child(
            el(&STYLES, "ask")
                .tag("span")
                .text(props.ask.clone().unwrap_or(t.ask.into())),
        );
        line = match &props.answered {
            None => line
                .child(button("add", t.add(&props.who), on_add, "add"))
                .child(button(
                    "decline",
                    t.decline.to_owned(),
                    on_decline,
                    "decline",
                )),
            Some(answered) => line.child(El::new().tag("span").text(match answered {
                None => t.declined.to_owned(),
                Some(who) => t.added(who),
            })),
        };
        el(&STYLES, "offer")
            .when(props.busy, |offer| offer.attr("data-busy", "true"))
            .child(line)
            .when_some(
                props.error.clone().filter(|error| !error.is_empty()),
                |offer, error| {
                    offer.element(Problem::new(child("error"), error).size(ProblemSize::Small))
                },
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_answer_apart_from_none() {
        let standing: ReviewOfferProps = serde_json::from_str(r#"{ "who": "GPT-5.2" }"#).unwrap();
        assert_eq!(standing.answered, None);
        let declined: ReviewOfferProps =
            serde_json::from_str(r#"{ "who": "GPT-5.2", "answered": null }"#).unwrap();
        assert_eq!(declined.answered, Some(None));
    }
}
