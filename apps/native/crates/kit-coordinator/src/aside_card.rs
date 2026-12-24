//! `coordinator/AsideCard`: an aside the coordinator started, in its thread: a quick job on Scratch, off the board.
//! Lighter than a task's card, and plainly not one: a line round it rather than a sheet, no steps, no lead, no pull
//! request. It says it is an aside on Scratch, where it stands, its result or what it is at, and opens it beside the
//! coordinator.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    foundations::{Icon, IconName, vocabulary::TaskStatus},
    primitives::{NextStep, NextSteps, TaskGlyph},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("coordinator/AsideCard/AsideCard.module.css");

/// Where an aside stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AsideState {
    Running,
    /// Something in it waits on the person.
    Yours,
    /// Waiting to begin: for a free agent, or for the checkout it works in.
    Waiting,
    /// Begun, held up: a usage limit, or a lost connection it retries.
    Paused,
    Ready,
    /// Done, and kept for later by the person: its result stands.
    Kept,
    /// Its lead ended before it finished, not by the person.
    Failed,
    /// The person stopped it.
    Stopped,
}

impl AsideState {
    fn class(self) -> &'static str {
        match self {
            AsideState::Running => "running",
            AsideState::Yours => "yours",
            AsideState::Waiting => "waiting",
            AsideState::Paused => "paused",
            AsideState::Ready => "ready",
            AsideState::Kept => "kept",
            AsideState::Failed => "failed",
            AsideState::Stopped => "stopped",
        }
    }

    /// The glyph beside it, as a task's: a failure is its own mark.
    fn glyph(self) -> Option<TaskStatus> {
        match self {
            AsideState::Running => Some(TaskStatus::Running),
            AsideState::Yours => Some(TaskStatus::Yours),
            AsideState::Waiting => Some(TaskStatus::Queued),
            AsideState::Paused => Some(TaskStatus::Paused),
            AsideState::Ready | AsideState::Kept => Some(TaskStatus::Done),
            AsideState::Stopped => Some(TaskStatus::Stopped),
            AsideState::Failed => None,
        }
    }
}

/// What a story's JSON gives the card beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsideCardProps {
    pub task: SharedString,
    pub title: SharedString,
    pub state: AsideState,
    /// What it came to, or, while it runs, what it is at: its lead's latest words.
    #[serde(default)]
    pub result: Option<SharedString>,
}

type OnOpen = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The card of an aside.
#[derive(IntoElement)]
pub struct AsideCard {
    id: ElementId,
    props: AsideCardProps,
    on_open: Option<OnOpen>,
}

impl AsideCard {
    pub fn new(id: impl Into<ElementId>, props: AsideCardProps) -> AsideCard {
        AsideCard {
            id: id.into(),
            props,
            on_open: None,
        }
    }

    /// Opens the aside, by its task. Without it, no way in.
    pub fn on_open(mut self, open: impl Fn(&str, &mut Window, &mut App) + 'static) -> AsideCard {
        self.on_open = Some(Rc::new(open));
        self
    }
}

impl RenderOnce for AsideCard {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.aside_card;
        let id = self.id;
        let state = self.props.state;
        let yours = state == AsideState::Yours;
        let said = self
            .props
            .result
            .as_deref()
            .map(str::trim)
            .filter(|result| !result.is_empty())
            .map(|result| SharedString::from(result.to_owned()))
            .or_else(|| {
                let none = &text.no_result;
                match state {
                    AsideState::Running => none.running,
                    AsideState::Yours => none.yours,
                    AsideState::Waiting => none.waiting,
                    AsideState::Paused => none.paused,
                    AsideState::Ready => none.ready,
                    AsideState::Kept => none.kept,
                    AsideState::Failed => none.failed,
                    AsideState::Stopped => none.stopped,
                }
                .map(SharedString::from)
            });
        let label = match state {
            AsideState::Running => text.state.running,
            AsideState::Yours => text.state.yours,
            AsideState::Waiting => text.state.waiting,
            AsideState::Paused => text.state.paused,
            AsideState::Ready => text.state.ready,
            AsideState::Kept => text.state.kept,
            AsideState::Failed => text.state.failed,
            AsideState::Stopped => text.state.stopped,
        };
        let top = el(&STYLES, "top")
            .child(
                el(&STYLES, "kicker")
                    .tag("span")
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Comment).size(12.)),
                    )
                    .text(text.kicker),
            )
            .child(
                el(&STYLES, "state")
                    .tag("span")
                    .child(match state.glyph() {
                        Some(glyph) => El::new()
                            .tag("span")
                            .style("display", "contents")
                            .element(TaskGlyph::new((id.clone(), "glyph"), glyph)),
                        None => El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Problem).size(11.)),
                    })
                    .text(label),
            );
        let open = self.on_open.map(|open| {
            let task = self.props.task.clone();
            el(&STYLES, "next").element(
                NextSteps::new().child(
                    NextStep::new(
                        (id.clone(), "open"),
                        if yours { text.answer } else { text.open },
                    )
                    .signal(yours)
                    .arrow(true)
                    .on_press(move |window, cx| open(&task, window, cx)),
                ),
            )
        });
        el(&STYLES, "card")
            .tag("article")
            .maybe_class(&STYLES, state.class())
            .attr("data-rhythm", Rhythm::Card.name())
            .on(div()
                .id(id.clone())
                .role(Role::Article)
                .aria_label(self.props.title.clone()))
            .observed()
            .child(top)
            .child(
                el(&STYLES, "title")
                    .tag("p")
                    .attr("title", self.props.title.clone())
                    .text(self.props.title.clone()),
            )
            .when_some(said, |card, said| {
                card.child(el(&STYLES, "result").tag("p").text(said))
            })
            .when_some(open, |card, open| card.child(open))
    }
}
