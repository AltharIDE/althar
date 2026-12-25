//! `coordinator/TaskCard`: a task the coordinator has in its thread, where it stands: its status, its title, why it
//! needs the person, its steps, who leads it, what it came from, and the way in. [`TaskMark`] is the line that marks
//! where it changed, later in the thread.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    foundations::{Icon, IconName, vocabulary::TaskStatus, vocabulary_text::task_status_text},
    primitives::{
        ActionButton, ActionSize, Align, Flush, Model, ModelInfo, NextStep, NextSteps, StepTrack,
        TaskGlyph, Tooltip, track_of,
    },
};
use althar_kit_thread::part::IntoEl;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{IssueRef, IssueRefProps};

static STYLES: Module = Module::new("coordinator/TaskCard/TaskCard.module.css");

/// What a story's JSON gives a task's card beside its handlers and slots.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskCardProps {
    pub task: SharedString,
    #[serde(default)]
    pub errands: Vec<SharedString>,
    pub title: SharedString,
    pub status: TaskStatus,
    #[serde(default)]
    pub steps: Vec<SharedString>,
    #[serde(default)]
    pub at: usize,
    #[serde(default)]
    pub seen: Option<usize>,
    #[serde(default)]
    pub now: Option<SharedString>,
    #[serde(default)]
    pub why: Option<SharedString>,
    #[serde(default)]
    pub started: SharedString,
    pub lead: ModelInfo,
    #[serde(default)]
    pub effort: Option<SharedString>,
    #[serde(default)]
    pub question: bool,
    #[serde(default)]
    pub asks: Option<bool>,
    #[serde(default)]
    pub from: Option<IssueRefProps>,
    #[serde(default)]
    pub pr: Option<SharedString>,
    /// Just made: it lands.
    #[serde(default)]
    pub fresh: bool,
    /// Found by a search: its edge flashes.
    #[serde(default)]
    pub found: bool,
    /// Words given in place of the kit's.
    #[serde(default)]
    pub text: TaskCardWords,
}

/// What a consumer says in place of the kit's words: here, a status's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct TaskCardWords {
    #[serde(default)]
    pub status: std::collections::BTreeMap<String, SharedString>,
}

type OnOpen = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The card.
#[derive(IntoElement)]
pub struct TaskCard {
    id: ElementId,
    props: TaskCardProps,
    meta: Option<AnyElement>,
    foot_note: Option<AnyElement>,
    on_open: Option<OnOpen>,
}

impl TaskCard {
    pub fn new(id: impl Into<ElementId>, props: TaskCardProps) -> TaskCard {
        TaskCard {
            id: id.into(),
            props,
            meta: None,
            foot_note: None,
            on_open: None,
        }
    }

    pub fn meta(mut self, meta: impl IntoElement) -> TaskCard {
        self.meta = Some(meta.into_any_element());
        self
    }

    pub fn foot_note(mut self, note: impl IntoElement) -> TaskCard {
        self.foot_note = Some(note.into_any_element());
        self
    }

    /// Opens the task.
    pub fn on_open(mut self, open: impl Fn(&str, &mut Window, &mut App) + 'static) -> TaskCard {
        self.on_open = Some(Rc::new(open));
        self
    }
}

/// Where a spec has said so: each card of a task that isn't at work stands 40px taller, as one does when a line comes
/// under its title (the specs' `grow cards`).
#[cfg(feature = "test-hooks")]
pub struct GrownCards;

#[cfg(feature = "test-hooks")]
impl gpui_kit::Global for GrownCards {}

/// The card as a spec needs it: said to be at work while its task runs, and grown where asked.
#[cfg(feature = "test-hooks")]
fn hooked(
    card: althar_kit::css::el::El,
    task: &SharedString,
    status: TaskStatus,
    cx: &App,
) -> althar_kit::css::el::El {
    if status == TaskStatus::Running {
        card.attr("data-at-work", task.clone())
    } else if cx.has_global::<GrownCards>() {
        card.style("padding-bottom", "40px")
    } else {
        card
    }
}

fn status_class(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Running => "running",
        TaskStatus::Yours => "you",
        TaskStatus::Done => "done",
        TaskStatus::Paused => "paused",
        TaskStatus::Queued => "queued",
        TaskStatus::Stopped => "stopped",
    }
}

impl RenderOnce for TaskCard {
    #[cfg_attr(not(feature = "test-hooks"), allow(unused_variables))]
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.task_card;
        let id = self.id;
        let props = self.props;
        let status = props.status;
        let yours = status == TaskStatus::Yours;
        let answers = props.asks.unwrap_or(yours);
        let label: SharedString = props
            .text
            .status
            .get(status_class(status))
            .cloned()
            .unwrap_or_else(|| {
                match status {
                    TaskStatus::Stopped => words().kit.foundations.stopped_by_you,
                    _ => task_status_text(status),
                }
                .into()
            });
        let why = props.why.filter(|why| !why.is_empty());
        let now = props.now.filter(|now| !now.is_empty());
        let top = el(&STYLES, "top")
            .child(
                el(&STYLES, "status")
                    .tag("span")
                    .child(
                        El::new()
                            .tag("span")
                            .style("display", "contents")
                            .element(TaskGlyph::new((id.clone(), "glyph"), status)),
                    )
                    .text(label),
            )
            .when_some(now, |top, now| {
                top.child(
                    el(&STYLES, "nowText")
                        .attr("dir", "auto")
                        .tag("span")
                        .attr("dir", "auto")
                        .attr("title", now.clone())
                        .text(now),
                )
            })
            .when(!props.started.is_empty(), |top| {
                top.child(el(&STYLES, "at").tag("span").text(props.started.clone()))
            });
        let crowd = usize::from(props.from.is_some())
            + usize::from(props.pr.is_some() || self.meta.is_some());
        let lead = el(&STYLES, "lead")
            .tag("span")
            .child(
                el(&STYLES, "leadLabel")
                    .tag("span")
                    .text(if props.question {
                        text.answered_by
                    } else {
                        text.lead
                    }),
            )
            .child(
                Model::new((id.clone(), "lead"), props.lead)
                    .short(true)
                    .class(&STYLES, "leadModel")
                    .el(),
            )
            .when_some(props.effort, |lead, effort| {
                lead.child(el(&STYLES, "effort").tag("span").text(effort))
            });
        let facts = el(&STYLES, "facts")
            .attr("data-crowd", crowd.to_string())
            .child(lead)
            .when_some(self.meta, |facts, meta| {
                facts.child(el(&STYLES, "pr").tag("span").element(meta))
            })
            .when_some(props.from, |facts, from| {
                facts.child(IssueRef::new(from).el())
            })
            .when_some(props.pr, |facts, pr| {
                facts.child(
                    el(&STYLES, "pr")
                        .tag("span")
                        .attr("title", pr.clone())
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Pr).size(11.)),
                        )
                        .child(el(&STYLES, "prName").tag("span").text(pr)),
                )
            })
            .when_some(self.foot_note, |facts, note| facts.element(note));
        let open = self.on_open.map(|open| {
            let task = props.task.clone();
            el(&STYLES, "next").element(
                NextSteps::new().child(
                    NextStep::new(
                        (id.clone(), "open"),
                        if answers { text.answer } else { text.open },
                    )
                    .signal(yours)
                    .arrow(true)
                    .on_press(move |window, cx| open(&task, window, cx)),
                ),
            )
        });
        let steps: Vec<&str> = props.steps.iter().map(SharedString::as_ref).collect();
        let track = (!steps.is_empty()).then(|| {
            el(&STYLES, "track").element(
                StepTrack::new(
                    (id.clone(), "track"),
                    track_of(
                        &steps,
                        props.at,
                        props.seen.unwrap_or(props.at),
                        status == TaskStatus::Done,
                    ),
                )
                .status(status)
                .labels(true)
                .fresh(props.fresh),
            )
        });
        let card = el(&STYLES, "card");
        #[cfg(feature = "test-hooks")]
        let card = hooked(card, &props.task, status, cx);
        card.tag("article")
            .maybe_class(&STYLES, status_class(status))
            .when(props.fresh, |card| card.class(&STYLES, "fresh"))
            .when(props.found, |card| card.class(&STYLES, "found"))
            .attr("data-task", props.task.clone())
            .attr("data-rhythm", Rhythm::Card.name())
            .on(div()
                .id(id.clone())
                .role(Role::Article)
                .aria_label(props.title.clone()))
            .observed()
            .child(top)
            .child(
                el(&STYLES, "title")
                    .tag("p")
                    .attr("dir", "auto")
                    .text(props.title.clone()),
            )
            .when_some(why, |card, why| {
                card.child(
                    el(&STYLES, "why")
                        .tag("p")
                        .attr("title", why.clone())
                        .text(why),
                )
            })
            .children(props.errands.into_iter().map(|line| {
                el(&STYLES, "errand")
                    .tag("p")
                    .attr("title", line.clone())
                    .text(line)
            }))
            .when_some(track, |card, track| card.child(track))
            .child(
                el(&STYLES, "foot")
                    // The card's `overflow: hidden` rounds what is painted to its corners; the engine clips to the
                    // box alone, so the band at its foot says the card's corners itself.
                    .style("border-bottom-left-radius", "var(--r-lg)")
                    .style("border-bottom-right-radius", "var(--r-lg)")
                    .child(facts)
                    .when_some(open, |foot, open| foot.child(open)),
            )
    }
}

/// What a story's JSON gives a task's mark beside its handler.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskMarkProps {
    pub task: SharedString,
    pub verb: SharedString,
    #[serde(default)]
    pub detail: Option<SharedString>,
    pub at: SharedString,
    pub steps: Vec<SharedString>,
    pub step: usize,
    #[serde(default)]
    pub seen: Option<usize>,
    pub now: SharedString,
    #[serde(default)]
    pub last: bool,
}

impl TaskCardWords {
    /// The status in another word than the kit's: Ready, where the board says it so.
    pub fn status(status: TaskStatus, word: impl Into<SharedString>) -> TaskCardWords {
        TaskCardWords {
            status: [(status_class(status).to_owned(), word.into())].into(),
        }
    }
}

type OnJump = Rc<dyn Fn(&mut Window, &mut App)>;

/// The line that marks where a task changed.
#[derive(IntoElement)]
pub struct TaskMark {
    id: ElementId,
    props: TaskMarkProps,
    on_jump: Option<OnJump>,
}

impl TaskMark {
    pub fn new(id: impl Into<ElementId>, props: TaskMarkProps) -> TaskMark {
        TaskMark {
            id: id.into(),
            props,
            on_jump: None,
        }
    }

    pub fn on_jump(mut self, jump: impl Fn(&mut Window, &mut App) + 'static) -> TaskMark {
        self.on_jump = Some(Rc::new(jump));
        self
    }
}

impl RenderOnce for TaskMark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// A part of a thread's flow: the thread spaces a run of marks closer by the rhythm each says.
impl IntoEl for TaskMark {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let text = &words().kit.coordinator.task_mark;
        let id = self.id;
        let props = self.props;
        let steps: Vec<&str> = props.steps.iter().map(SharedString::as_ref).collect();
        let track = track_of(&steps, props.step, props.seen.unwrap_or(props.step), false);
        let pips = el(&STYLES, "pips").tag("span").children(
            track
                .iter()
                .map(|item| El::new().tag("i").maybe_class(&STYLES, item.state.as_str())),
        );
        let go = self.on_jump.map(|jump| {
            let button = ActionButton::new((id.clone(), "go"), text.now(&props.now))
                .size(ActionSize::Small)
                .flush(Flush::End)
                .trailing_icon(IconName::Down)
                .on_click(move |_, window, cx| jump(window, cx));
            el(&STYLES, "go").tag("span").element(
                Tooltip::new((id.clone(), "jump"), button.into_any_element(), text.jump)
                    .align(Align::End),
            )
        });
        el(&STYLES, "mark")
            .when(props.last, |mark| mark.class(&STYLES, "last"))
            .attr("data-rhythm", Rhythm::Mark.name())
            .child(pips)
            .child(
                el(&STYLES, "markLabel")
                    .tag("span")
                    .child(El::new().tag("b").text(text.task(&props.task)))
                    .text(format!(" {}", props.verb)),
            )
            .when_some(props.detail, |mark, detail| {
                mark.child(el(&STYLES, "detail").tag("span").text(detail))
            })
            .child(el(&STYLES, "rule").tag("span"))
            .child(el(&STYLES, "markAt").tag("span").text(props.at))
            .when_some(go, |mark, go| mark.child(go))
    }
}
