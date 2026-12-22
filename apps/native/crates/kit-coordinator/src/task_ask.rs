//! `coordinator/TaskAsk`: the coordinator asking the person to move a task on, in its conversation, where nothing they
//! said in that turn asked it to: news, a lead or a pull request made it think so. One button does it, as the task's own
//! would; Not now leaves it. Once answered, one line: what was done, not now, or that there was nothing to do any more.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    foundations::{IconName, device::device},
    primitives::{AskAnswered, AskCard, AskFoot, AskNote, Button, ButtonVariant, LinkButton},
};
use althar_words::{Part, words};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("coordinator/TaskAsk/TaskAsk.module.css");

/// What the coordinator asks to do to a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskMove {
    Stop,
    StopTurn,
    Hold,
    Restart,
    Done,
    Keep,
    Discard,
    MergeHere,
    PushHere,
    AsIs,
    SkipReview,
    Again,
    HandOn,
}

/// Where the ask stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskAskState {
    #[default]
    Open,
    Done,
    Declined,
    Moot,
}

/// What a story's JSON gives the ask beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskAskProps {
    pub title: SharedString,
    #[serde(rename = "move")]
    pub step: TaskMove,
    /// Where it goes, where the move names it.
    #[serde(default)]
    pub to: Option<SharedString>,
    /// Why the coordinator asks, in a line.
    #[serde(default)]
    pub why: Option<SharedString>,
    #[serde(default)]
    pub state: TaskAskState,
    /// Where there was nothing to do, why.
    #[serde(default)]
    pub said: Option<SharedString>,
    /// The answer is on its way.
    #[serde(default)]
    pub busy: bool,
}

type OnAnswer = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnOpen = Rc<dyn Fn(&mut Window, &mut App)>;

/// The ask.
#[derive(IntoElement)]
pub struct TaskAsk {
    id: ElementId,
    props: TaskAskProps,
    on_answer: Option<OnAnswer>,
    on_open: Option<OnOpen>,
}

impl TaskAsk {
    pub fn new(id: impl Into<ElementId>, props: TaskAskProps) -> TaskAsk {
        TaskAsk {
            id: id.into(),
            props,
            on_answer: None,
            on_open: None,
        }
    }

    /// Yes does it; no leaves the task as it is. Without it, no buttons.
    pub fn on_answer(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> TaskAsk {
        self.on_answer = Some(Rc::new(on));
        self
    }

    /// Opens the task. Without it, its title is plain text.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TaskAsk {
        self.on_open = Some(Rc::new(on));
        self
    }
}

fn icon(step: TaskMove) -> IconName {
    match step {
        TaskMove::Stop | TaskMove::StopTurn => IconName::Stop,
        TaskMove::Hold => IconName::Hold,
        TaskMove::Restart | TaskMove::Again => IconName::Play,
        TaskMove::Done | TaskMove::AsIs | TaskMove::SkipReview => IconName::Check,
        TaskMove::Keep => IconName::Pin,
        TaskMove::Discard => IconName::Remove,
        TaskMove::MergeHere => IconName::Branch,
        TaskMove::PushHere => IconName::Up,
        TaskMove::HandOn => IconName::Agents,
    }
}

impl RenderOnce for TaskAsk {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.task_ask;
        let id = self.id;
        let props = self.props;
        // Answered here, focus goes on to the line it folds to.
        let answered = window.use_keyed_state((id.clone(), "answered"), cx, |_, _| false);
        let did = match props.step {
            TaskMove::Stop => text.did.stop,
            TaskMove::StopTurn => text.did.stop_turn,
            TaskMove::Hold => text.did.hold,
            TaskMove::Restart => text.did.restart,
            TaskMove::Done => text.did.done,
            TaskMove::Keep => text.did.keep,
            TaskMove::Discard => text.did.discard,
            TaskMove::MergeHere => text.did.merge_here,
            TaskMove::PushHere => text.did.push_here,
            TaskMove::AsIs => text.did.as_is,
            TaskMove::SkipReview => text.did.skip_review,
            TaskMove::Again => text.did.again,
            TaskMove::HandOn => text.did.hand_on,
        };
        if props.state != TaskAskState::Open {
            let said = match props.state {
                TaskAskState::Done => did,
                TaskAskState::Declined => text.declined,
                _ => text.moot,
            };
            let note = match (props.state, props.said) {
                (TaskAskState::Moot, Some(said)) => said,
                _ => props.title,
            };
            return El::new()
                .attr("data-rhythm", Rhythm::Fold.name())
                .element(
                    AskAnswered::new((id.clone(), "line"), said)
                        .denied(props.state == TaskAskState::Declined)
                        .wrap(props.state == TaskAskState::Moot)
                        .focus_on_mount(*answered.read(cx))
                        .child(AskNote::new(note)),
                )
                .into_any_element();
        }
        let named = || -> El {
            match self.on_open.clone() {
                Some(open) => El::new().tag("span").element(
                    LinkButton::new((id.clone(), "title"), props.title.clone())
                        .aria_label(text.open_label(&props.title))
                        .class(&STYLES, "title")
                        .on_click(move |_, window, cx| open(window, cx)),
                ),
                None => El::new().tag("b").text(props.title.clone()),
            }
        };
        let here = device().this;
        let to = props.to.as_deref();
        let parts: Vec<Part<El>> = match props.step {
            TaskMove::Stop => text.ask.stop(named(), to, here),
            TaskMove::StopTurn => text.ask.stop_turn(named(), to, here),
            TaskMove::Hold => text.ask.hold(named(), to, here),
            TaskMove::Restart => text.ask.restart(named(), to, here),
            TaskMove::Done => text.ask.done(named(), to, here),
            TaskMove::Keep => text.ask.keep(named(), to, here),
            TaskMove::Discard => text.ask.discard(named(), to, here),
            TaskMove::MergeHere => text.ask.merge_here(named(), to, here),
            TaskMove::PushHere => text.ask.push_here(named(), to, here),
            TaskMove::AsIs => text.ask.as_is(named(), to, here),
            TaskMove::SkipReview => text.ask.skip_review(named(), to, here),
            TaskMove::Again => text.ask.again(named(), to, here),
            TaskMove::HandOn => text.ask.hand_on(named(), to, here),
        };
        let what = parts
            .into_iter()
            .fold(El::new().tag("p"), |what, part| match part {
                Part::Words(words) => what.text(words.into_owned()),
                Part::Item(item) => what.child(item),
            });
        let button = match props.step {
            TaskMove::Stop => text.button.stop,
            TaskMove::StopTurn => text.button.stop_turn,
            TaskMove::Hold => text.button.hold,
            TaskMove::Restart => text.button.restart,
            TaskMove::Done => text.button.done,
            TaskMove::Keep => text.button.keep,
            TaskMove::Discard => text.button.discard,
            TaskMove::MergeHere => text.button.merge_here,
            TaskMove::PushHere => text.button.push_here,
            TaskMove::AsIs => text.button.as_is,
            TaskMove::SkipReview => text.button.skip_review,
            TaskMove::Again => text.button.again,
            TaskMove::HandOn => text.button.hand_on,
        };
        let foot = self.on_answer.map(|on| {
            let (no, yes) = (on.clone(), on);
            let (first, second) = (answered.clone(), answered.clone());
            AskFoot::new()
                .child(
                    Button::new((id.clone(), "not-now"), text.not_now)
                        .variant(ButtonVariant::Quiet)
                        .disabled(props.busy)
                        .on_click(move |_, window, cx| {
                            first.update(cx, |answered, _| *answered = true);
                            no(false, window, cx);
                        }),
                )
                .child(
                    Button::new((id.clone(), "yes"), button)
                        .variant(if props.step == TaskMove::Discard {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Signal
                        })
                        .busy(props.busy)
                        .on_click(move |_, window, cx| {
                            second.update(cx, |answered, _| *answered = true);
                            yes(true, window, cx);
                        }),
                )
        });
        El::new()
            .attr("data-rhythm", Rhythm::Card.name())
            .element(
                AskCard::new((id.clone(), "card"), icon(props.step), text.kicker)
                    .what(what)
                    .when_some(props.why, |card, why| {
                        card.child(el(&STYLES, "why").tag("p").text(why))
                    })
                    .when_some(foot, |card, foot| card.child(foot)),
            )
            .into_any_element()
    }
}
