//! `AutomationAsk`: the coordinator asking the person to resume an automation or run it now, in its conversation: one
//! button; once said, one line.

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    dom::Rhythm,
    foundations::IconName,
    primitives::{AskAnswered, AskCard, AskFoot, AskNote, Button, ButtonVariant},
};
use althar_words::{Part, types::AutomationAskText, words};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, Refineable as _, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::{Act, STYLES, named};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationAskKind {
    #[default]
    Resume,
    Run,
}

/// What a story's JSON gives the ask beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationAskProps {
    pub name: SharedString,
    pub project: SharedString,
    pub ask: AutomationAskKind,
    /// When it runs, in words: Every weekday at 9:00.
    pub schedule: SharedString,
    /// The person said yes: it folds to a line.
    pub done: bool,
    /// It changed since it was asked, so nothing is: the way to it is offered instead.
    pub changed: bool,
    pub busy: bool,
}

#[derive(IntoElement)]
pub struct AutomationAsk {
    id: ElementId,
    props: AutomationAskProps,
    text: Option<AutomationAskText>,
    on_answer: Option<Act>,
    on_open: Option<Act>,
    style: StyleRefinement,
}

impl AutomationAsk {
    pub fn new(id: impl Into<ElementId>, props: AutomationAskProps) -> AutomationAsk {
        AutomationAsk {
            id: id.into(),
            props,
            text: None,
            on_answer: None,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn text(mut self, text: AutomationAskText) -> AutomationAsk {
        self.text = Some(text);
        self
    }

    pub fn on_answer(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationAsk {
        self.on_answer = Some(Rc::new(on));
        self
    }

    /// Opens it in the project's Automations.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AutomationAsk {
        self.on_open = Some(Rc::new(on));
        self
    }
}

impl Styled for AutomationAsk {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for AutomationAsk {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = self.text.unwrap_or(words().kit.coordinator.automation_ask);
        let (id, props) = (self.id, self.props);
        // Answered here, focus goes on to the line it folds to.
        let answered = window.use_keyed_state(named(&id, "answered"), cx, |_, _| false);
        let resume = props.ask == AutomationAskKind::Resume;
        if props.done {
            let mut line = AskAnswered::new(
                named(&id, "line"),
                if resume { t.resumed } else { t.started },
            )
            .focus_on_mount(*answered.read(cx))
            .child(AskNote::new(format!("{} · {}", props.name, props.schedule)));
            line.style().refine(&self.style);
            return El::new()
                .attr("data-rhythm", Rhythm::Fold.name())
                .element(line);
        }
        let named_el = El::new().tag("b").text(props.name.clone());
        let parts = if resume {
            t.resume(named_el)
        } else {
            t.run(named_el)
        };
        let what = parts
            .into_iter()
            .fold(El::new().tag("p"), |what, part| match part {
                Part::Words(words) => what.text(words.into_owned()),
                Part::Item(item) => what.child(item),
            });
        let busy = props.busy;
        let opens = self.on_open.filter(|_| props.changed).map(|on| {
            AskFoot::new().child(
                Button::new(named(&id, "open"), t.open)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, window, cx| on(window, cx)),
            )
        });
        let foot = self.on_answer.filter(|_| !props.changed).map(|on| {
            AskFoot::new().child(
                Button::new(
                    named(&id, "answer"),
                    if resume {
                        t.resume_button
                    } else {
                        t.run_button
                    },
                )
                .variant(ButtonVariant::Signal)
                .busy(busy)
                .on_click(move |_, window, cx| {
                    answered.update(cx, |answered, _| *answered = true);
                    on(window, cx);
                }),
            )
        });
        let mut card = AskCard::new(
            named(&id, "card"),
            IconName::Automation,
            t.kicker(&props.project),
        )
        .what(what)
        .quiet(props.changed)
        .child(el(&STYLES, "askWhen").tag("p").text(match props.changed {
            true => t.changed.into(),
            false => props.schedule.clone(),
        }))
        .when_some(opens.or(foot), |card, foot| card.child(foot));
        card.style().refine(&self.style);
        El::new()
            .attr("data-rhythm", Rhythm::Card.name())
            .element(card)
    }
}
