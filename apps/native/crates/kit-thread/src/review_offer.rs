//! `thread/ReviewOffer`: a review a lead or the coordinator offered a task as its work turned real with none, as a
//! quiet line of the thread, by its reviewer.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    primitives::{LinkButton, Problem, ProblemSize},
    text::Line,
    theme::colour,
};
use althar_words::{types::ReviewOfferText, words};
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement, Refineable,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
    px, relative,
};
use serde::{Deserialize, Deserializer};

/// `.line`'s `font-size: 12px; line-height: 1.4`.
const SIZE: f32 = 12.;
const LINE: f32 = 1.4;

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What a story's JSON gives an offer beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewOfferProps {
    /// Who would review it: the model, as its picker names it.
    pub who: String,
    /// What it asks, where it names the task: Add a review of “Context ring card”?
    pub ask: Option<String>,
    /// One of the two is under way.
    pub busy: bool,
    /// Why the last press didn't go through, in a line.
    pub error: Option<String>,
    /// Answered: who reviews it now (`Some(Some(who))`), or nobody (`Some(None)`, the web's `null`). Left out
    /// (`None`) while the offer stands.
    #[serde(deserialize_with = "answered")]
    pub answered: Option<Option<String>>,
}

/// `answered` there and `null` is turned down; not there at all, the offer stands.
fn answered<'de, D: Deserializer<'de>>(de: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(de).map(Some)
}

/// A review a lead or the coordinator offered a task as its work turned real with none (a skipped review can be added
/// back until merge): a quiet line of the thread, by its reviewer. It adds nothing by itself: Add puts that reviewer
/// on, and where the work is up, its review starts at once; No thanks turns it down, and it isn't offered again.
/// Answered, the line says what came of it.
///
/// The line is small and grey, the reviewer's name the only thing that reads as pressable; while busy the whole
/// offer is drawn at 70% (`data-busy`) and both presses are disabled.
#[derive(IntoElement)]
pub struct ReviewOffer {
    id: ElementId,
    props: ReviewOfferProps,
    on_add: Option<Handler>,
    on_decline: Option<Handler>,
    text: ReviewOfferText,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl ReviewOffer {
    /// An offer of `who`'s review.
    pub fn new(id: impl Into<ElementId>, who: impl Into<String>) -> ReviewOffer {
        ReviewOffer {
            id: id.into(),
            props: ReviewOfferProps {
                who: who.into(),
                ..ReviewOfferProps::default()
            },
            on_add: None,
            on_decline: None,
            text: words().kit.thread.review_offer,
            style: StyleRefinement::default(),
        }
    }

    /// Everything a story's JSON gives it at once.
    pub fn props(mut self, props: ReviewOfferProps) -> ReviewOffer {
        self.props = props;
        self
    }

    pub fn ask(mut self, ask: impl Into<String>) -> ReviewOffer {
        self.props.ask = Some(ask.into());
        self
    }

    pub fn busy(mut self, busy: bool) -> ReviewOffer {
        self.props.busy = busy;
        self
    }

    pub fn error(mut self, error: Option<impl Into<String>>) -> ReviewOffer {
        self.props.error = error.map(Into::into);
        self
    }

    /// Answered: who reviews it now, or `None` where nobody does.
    pub fn answered(mut self, answered: Option<impl Into<String>>) -> ReviewOffer {
        self.props.answered = Some(answered.map(Into::into));
        self
    }

    /// Its words, where a consumer says them otherwise (the web's `text`).
    pub fn text(mut self, text: ReviewOfferText) -> ReviewOffer {
        self.text = text;
        self
    }

    pub fn on_add(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ReviewOffer {
        self.on_add = Some(Rc::new(handler));
        self
    }

    pub fn on_decline(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ReviewOffer {
        self.on_decline = Some(Rc::new(handler));
        self
    }
}

impl Styled for ReviewOffer {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ReviewOffer {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let t = self.text;
        let props = self.props;
        let busy = props.busy;
        let id = self.id;
        let ask: SharedString = props.ask.unwrap_or_else(|| t.ask.to_owned()).into();

        let line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.))
            .gap_y(px(4.))
            .text_size(px(SIZE))
            .line_height(Line::Times(LINE))
            .text_color(colour(theme.t_3))
            .child(div().text_color(colour(theme.t_2)).child(ask))
            .map(|line| match props.answered {
                None => {
                    let mut add = LinkButton::new((id.clone(), "add"), t.add(&props.who))
                        .disabled(busy)
                        // `.add`: the reviewer's name cut with "…" rather than wrapping.
                        .min_w(px(0.))
                        .max_w(relative(1.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis();
                    if let Some(on_add) = self.on_add {
                        add = add.on_click(move |event, window, cx| on_add(event, window, cx));
                    }
                    let mut decline =
                        LinkButton::new((id.clone(), "decline"), t.decline).disabled(busy);
                    if let Some(on_decline) = self.on_decline {
                        decline =
                            decline.on_click(move |event, window, cx| on_decline(event, window, cx));
                    }
                    line.child(add).child(decline)
                }
                Some(answered) => line.child(div().child(match answered {
                    None => SharedString::from(t.declined),
                    Some(who) => t.added(&who).into(),
                })),
            });

        let mut offer = div()
            .id(id.clone())
            .flex()
            .flex_col()
            .gap(px(4.))
            .min_w(px(0.))
            .when(busy, |offer| offer.opacity(0.7));
        offer.style().refine(&self.style);
        offer.child(line).when_some(
            props.error.filter(|error| !error.is_empty()),
            |offer, error| {
                offer.child(Problem::new((id, "error"), error).size(ProblemSize::Small))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_window::{Count, app, click, nodes, open};
    use gpui_kit::accesskit::Role;

    fn names(cx: &mut gpui_kit::VisualTestContext) -> Vec<(Role, String)> {
        nodes(cx)
            .into_iter()
            .map(|node| {
                (
                    node.node.role(),
                    node.node.label().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn offered_has_its_two_presses() {
        let mut app = app();
        let added = Count::default();
        let declined = Count::default();
        let (a, d) = (added.clone(), declined.clone());
        let cx = open(&mut app, move |_, _| {
            let (a, d) = (a.clone(), d.clone());
            ReviewOffer::new("offer", "GPT-6.1 Sol")
                .on_add(move |_, _, _| a.bump())
                .on_decline(move |_, _, _| d.bump())
                .into_any_element()
        });
        let found = nodes(cx);
        let buttons: Vec<_> = found
            .iter()
            .filter(|node| node.node.role() == Role::Button)
            .collect();
        assert_eq!(
            buttons
                .iter()
                .map(|node| node.node.label().unwrap_or_default().to_owned())
                .collect::<Vec<_>>(),
            ["Add GPT-6.1 Sol", "No thanks"]
        );
        let add = buttons[0].bounds.center();
        let decline = buttons[1].bounds.center();
        click(add, cx);
        assert_eq!(added.get(), 1);
        click(decline, cx);
        assert_eq!(declined.get(), 1);
    }

    #[test]
    fn answered_has_no_presses() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ReviewOffer::new("offer", "GPT-6.1 Sol")
                .answered(Some("GPT-6.1 Sol"))
                .into_any_element()
        });
        assert!(names(cx).iter().all(|(role, _)| *role != Role::Button));
    }
}
