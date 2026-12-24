//! `board/CallCard`: a call only you can make, on the board: a decision, an approval, a contradiction the project
//! can't settle alone. Its choices are on the card, so you can see what you are being asked before you open it, and so
//! can anyone glancing at the lane. It says which tasks it holds, and ends, as every card does, in a strip that says
//! what to do: Decide, in violet. A stuck step says what went wrong as a problem, and its strip offers what fixes it,
//! where a press can.
//!
//! The web's `title` on its reason (the whole of it on hover) has no counterpart in GPUI.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{NextStep, NextSteps, Problem, ProblemSize},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{BOARD, Open, Shape, card, card_title};

static STYLES: Module = Module::new("board/CallCard/CallCard.module.css");

/// The words a caller says in its own (`text`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CallCardWords {
    pub decide: Option<SharedString>,
    pub holds: Option<SharedString>,
}

/// What a story's JSON gives a call card beside its slot and handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CallCardProps {
    /// What kind of call, in a word: Decision, Approval.
    pub kind: SharedString,
    pub title: SharedString,
    /// Why it came to you.
    pub because: Option<SharedString>,
    /// What went wrong, for a step that is stuck: said as a problem, in place of `because`.
    pub problem: Option<SharedString>,
    /// The choices, as they will be offered.
    pub options: Vec<SharedString>,
    /// The tasks it holds until you answer, by number.
    pub holds: Vec<SharedString>,
    /// Where it came from, when it holds nothing: Repair · task 418.
    pub from: Option<SharedString>,
    /// When it was raised: 18m ago.
    pub at: Option<SharedString>,
    /// Open beside the board.
    pub current: bool,
    pub text: CallCardWords,
}

/// A call only the person can make.
#[derive(IntoElement)]
pub struct CallCard {
    id: ElementId,
    props: CallCardProps,
    next: Option<AnyElement>,
    on_open: Option<Open>,
    style: StyleRefinement,
}

impl CallCard {
    pub fn new(id: impl Into<ElementId>, props: CallCardProps) -> CallCard {
        CallCard {
            id: id.into(),
            props,
            next: None,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    /// What its strip offers in place of Decide: one next step, or two, the violet one last.
    pub fn next(mut self, next: impl IntoElement) -> CallCard {
        self.next = Some(next.into_any_element());
        self
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> CallCard {
        self.on_open = Some(Rc::new(open));
        self
    }
}

impl Styled for CallCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CallCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.call_card;
        let id = self.id;
        let props = self.props;
        let decide = props
            .text
            .decide
            .clone()
            .unwrap_or_else(|| SharedString::from(text.decide));
        let holds_word = props
            .text
            .holds
            .clone()
            .unwrap_or_else(|| SharedString::from(text.holds));
        let shell = card(&id, Shape::Card, props.current, self.on_open.clone())
            .class(&STYLES, "call")
            .refine(&self.style);
        let title = card_title(&id, props.title.clone(), self.on_open.clone(), window, cx)
            .class(&STYLES, "title");
        let top = el(&BOARD, "top")
            .child(el(&STYLES, "kind").tag("span").text(props.kind.clone()))
            .when_some(props.at.filter(|at| !at.is_empty()), |top, at| {
                top.child(el(&BOARD, "at").tag("span").text(at))
            });
        let said = match (
            props.problem.filter(|p| !p.is_empty()),
            props.because.filter(|b| !b.is_empty()),
        ) {
            (Some(problem), _) => Some(
                El::new().element(
                    Problem::new(
                        (id.clone(), "problem"),
                        el(&STYLES, "clamp")
                            .tag("span")
                            .attr("title", problem.clone())
                            .text(problem),
                    )
                    .size(ProblemSize::Small),
                ),
            ),
            (None, Some(because)) => Some(
                el(&STYLES, "because")
                    .tag("p")
                    .attr("title", because.clone())
                    .text(because),
            ),
            (None, None) => None,
        };
        let options = (!props.options.is_empty()).then(|| {
            el(&STYLES, "options")
                .tag("ol")
                .on(div().id((id.clone(), "options")).role(Role::List))
                .observed()
                .children(props.options.iter().enumerate().map(|(at, option)| {
                    el(&STYLES, "option")
                        .tag("li")
                        .on(div()
                            .id((id.clone(), SharedString::from(format!("option-{at}"))))
                            .role(Role::ListItem))
                        .observed()
                        .child(el(&STYLES, "key").tag("span").text(text.key(at as f64)))
                        .text(option.clone())
                }))
        });
        let foot = if props.holds.is_empty() {
            props
                .from
                .filter(|from| !from.is_empty())
                .map(|from| el(&BOARD, "foot").child(El::new().tag("span").text(from)))
        } else {
            Some(
                el(&BOARD, "foot").child(
                    el(&STYLES, "holds").tag("span").text(holds_word).children(
                        props
                            .holds
                            .iter()
                            .map(|hold| el(&BOARD, "ref").tag("span").text(hold.clone())),
                    ),
                ),
            )
        };
        let strip = match self.next {
            Some(next) => el(&BOARD, "strip")
                .holding()
                .styling(NextSteps::new().child(next)),
            None => el(&BOARD, "strip").styling(
                NextSteps::new().child(NextStep::new((id.clone(), "decide"), decide).signal(true)),
            ),
        };
        shell
            .child(top)
            .child(title)
            .when_some(said, |card, said| card.child(said))
            .when_some(options, |card, options| card.child(options))
            .when_some(foot, |card, foot| card.child(foot))
            .child(strip)
    }
}
