//! `thread/Round`: a round of a task's thread, as its lead (or a reviewer) answers what was asked: one name, then what
//! it said first, the line of its work, and what it said last, each a breath apart, so the work sits back between the
//! words. A picture set it shows stands wider than the words. Copy, where there is something to copy, waits for the
//! round to be hovered or reached by keyboard. Words selected in what it said can be quoted (`SelectedWords`).

use althar_kit::{
    css::{self, El, Module, State, el},
    forced::{self, Kind},
    motion::Transform,
    primitives::{CopyButton, CopyText, Model, ModelInfo},
};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};

use crate::part::{Held, IntoEl, Landing, holding, rising};

static STYLES: Module = Module::new("thread/Round/Round.module.css");

/// Who signs a round in place of its model, with its mark: the coordinator, in an aside.
pub struct Signed {
    pub voice: SharedString,
    pub mark: AnyElement,
}

/// A round of a task's thread.
#[derive(IntoElement)]
pub struct Round {
    id: ElementId,
    model: ModelInfo,
    signed: Option<Signed>,
    at: Option<SharedString>,
    part: Option<SharedString>,
    children: Vec<Held>,
    landing: Landing,
    copy: Option<SharedString>,
}

impl Round {
    /// Who answers: the task's lead, or a reviewer.
    pub fn new(id: impl Into<ElementId>, model: ModelInfo) -> Round {
        Round {
            id: id.into(),
            model,
            signed: None,
            at: None,
            part: None,
            children: Vec::new(),
            landing: Landing::default(),
            copy: None,
        }
    }

    /// Signed by a voice with its mark, in place of the model.
    pub fn signed(mut self, voice: impl Into<SharedString>, mark: impl IntoElement) -> Round {
        self.signed = Some(Signed {
            voice: voice.into(),
            mark: mark.into_any_element(),
        });
        self
    }

    /// When it started, as the thread says it: 4m ago.
    pub fn at(mut self, at: impl Into<SharedString>) -> Round {
        self.at = Some(at.into());
        self
    }

    /// The part it plays, where that isn't leading: Review.
    pub fn part(mut self, part: impl Into<SharedString>) -> Round {
        self.part = Some(part.into());
        self
    }

    /// What Copy puts on the clipboard: what it said. Without it, there is no Copy.
    pub fn copy(mut self, copy: impl Into<SharedString>) -> Round {
        self.copy = Some(copy.into());
        self
    }

    /// What it holds, each part of which rises into its place where it comes in later.
    pub fn landing(mut self, landing: Landing) -> Round {
        self.landing = landing;
        self
    }

    /// Its acknowledgement, its work in one line, and its result, as they apply: each a part of the flow.
    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> Round {
        self.children.extend(held);
        self
    }
}

impl ParentElement for Round {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements.into_iter().map(Held::Any));
    }
}

impl RenderOnce for Round {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Round {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id.clone();
        let name: SharedString = match &self.signed {
            Some(signed) => signed.voice.clone(),
            None => self.model.name.clone(),
        };
        // A story's forced hover, which shows its actions as the pointer over it does.
        let forced = forced::take(Kind::new("article").attr("aria-label", &name));
        let round = el(&STYLES, "round")
            .tag("article")
            .when(forced.hover, |round| round.state(State::Hover, true))
            .attr("data-arrivals", "")
            .attr("data-turn", "")
            .on(div().id(self.id).role(Role::Article).aria_label(name))
            .observed();

        let who: El = match self.signed {
            // `.model` is a flex row of its own, which the element it is drawn as would otherwise lay out as a block.
            None => El::new()
                .style("display", "inline-flex")
                .styling(Model::new((id.clone(), "model"), self.model).strong(true)),
            Some(Signed { voice, mark }) => {
                el(&STYLES, "signed").tag("span").element(mark).text(voice)
            }
        };
        let mut head = el(&STYLES, "head").tag("header").child(who);
        if let Some(part) = self.part {
            head = head.child(el(&STYLES, "part").tag("span").text(part));
        }
        if let Some(at) = self.at.filter(|at| !at.is_empty()) {
            head = head.child(el(&STYLES, "at").tag("span").text(at));
        }
        let mut round = holding(round.child(head), self.children);
        let copy = self.copy.filter(|copy| !copy.is_empty());
        let mut rise = Transform::NONE;
        if !self.landing.is_empty() {
            let landed;
            (landed, rise) = self.landing.landed(&id, copy.is_some(), window, cx);
            round = holding(round, landed);
        }
        if let Some(copy) = copy {
            // Copy, and beside it the live region the web says its result through: empty, and an item of the row.
            // Drawn alone as they come and go with the pointer over the round, and not all it says with them.
            let actions = || el(&STYLES, "actions").attr("data-turn-actions", "");
            let row = {
                let (id, copy) = (id.clone(), copy.clone());
                move || {
                    let copy = CopyButton::new((id.clone(), "copy"), copy.clone());
                    actions()
                        .element(copy.text(CopyText::default()))
                        .child(El::new().tag("span"))
                }
            };
            round = match rise.is_none() {
                true => round.element_like(
                    actions(),
                    css::kept((id, "actions-kept"), copy, move |_, _| row()),
                ),
                false => round.child(rising(row(), rise)),
            };
        }
        round
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement as _, Role};

    use super::Round;
    use crate::{
        flow_test::{app, named, names, open, opus, says},
        part::Held,
        turn::prose,
    };

    #[test]
    fn it_names_who_answers_once_with_what_it_is_there_as_and_when() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Round::new("round", opus())
                .part("Review")
                .at("3m ago")
                .held([Held::El(prose(false).text("Looks good to me."))])
                .into_any_element()
        });
        assert!(named(Role::Article, "Claude Opus 5", cx).is_some());
        assert!(says("Review", cx));
        assert!(says("3m ago", cx));
    }

    #[test]
    fn it_copies_what_it_said_where_it_is_given_something_to_copy() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Round::new("round", opus())
                .copy("Done: it retries once.")
                .held([Held::El(prose(false).text("Done: it retries once."))])
                .into_any_element()
        });
        assert!(named(Role::Button, "Copy", cx).is_some());

        let mut app = self::app();
        let cx = open(&mut app, |_, _| {
            Round::new("round", opus())
                .copy("")
                .held([Held::El(prose(false).text("Nothing."))])
                .into_any_element()
        });
        assert!(names(Role::Button, cx).is_empty());
    }

    #[test]
    fn it_leaves_out_what_it_isnt_told() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Round::new("round", opus())
                .at("")
                .held([Held::El(prose(false).text("Said."))])
                .into_any_element()
        });
        assert!(!says("Review", cx));
    }
}
