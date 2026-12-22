//! `coordinator/TaskCard`: a task, once it runs: where it is, who leads it, and a way in. There is one live card per
//! task. When its status changes the coordinator posts a new card, and the old one folds into a `TaskMark`, which is
//! still to port, as is `IssueRef` (`coordinator/Issue`): where a task came from is a slot until it is.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    foundations::{Icon, IconName, TaskStatus, vocabulary_text},
    primitives::{Model, ModelInfo, NextStep, NextSteps, StepTrack, TaskGlyph, track_of},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("coordinator/TaskCard/TaskCard.module.css");

/// What a story's JSON gives the card, beside its slots and its handler.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskCardProps {
    pub task: SharedString,
    #[serde(default)]
    pub errands: Vec<SharedString>,
    pub title: SharedString,
    pub status: TaskStatus,
    /// Its steps, by name, in order.
    #[serde(default)]
    pub steps: Vec<SharedString>,
    /// The step it is on, from 0.
    #[serde(default)]
    pub at: usize,
    /// The furthest step it had reached, if it was sent back.
    #[serde(default)]
    pub seen: Option<usize>,
    /// What it is doing now, in a line.
    #[serde(default)]
    pub now: Option<SharedString>,
    /// Why it stands where it does, under its title, where a word isn't enough: who stopped it, and why.
    #[serde(default)]
    pub why: Option<SharedString>,
    /// When it started, short: 12m ago.
    #[serde(default)]
    pub started: SharedString,
    pub lead: ModelInfo,
    /// How hard its lead thinks, in the picker's words (High); left out where it isn't known.
    #[serde(default)]
    pub effort: Option<SharedString>,
    /// A question, not a change: its lead is who answered it.
    #[serde(default)]
    pub question: bool,
    /// Whether its way in answers what it asks: so by default where it waits on the person. One that waits on them for
    /// something else, as failing checks its lead brought to them, opens instead: nothing asks for an answer.
    #[serde(default)]
    pub asks: Option<bool>,
    #[serde(default)]
    pub pr: Option<SharedString>,
    /// Just started: it lands, and its track fills in.
    #[serde(default)]
    pub fresh: bool,
    /// Just jumped to: it flashes once.
    #[serde(default)]
    pub found: bool,
}

type OnOpen = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// A task, once it runs.
#[derive(IntoElement)]
pub struct TaskCard {
    id: ElementId,
    props: TaskCardProps,
    from: Option<AnyElement>,
    meta: Option<AnyElement>,
    foot_note: Option<AnyElement>,
    status_word: Option<SharedString>,
    on_open: Option<OnOpen>,
    style: StyleRefinement,
}

impl TaskCard {
    pub fn new(id: impl Into<ElementId>, props: TaskCardProps) -> TaskCard {
        TaskCard {
            id: id.into(),
            props,
            from: None,
            meta: None,
            foot_note: None,
            status_word: None,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    /// Where it came from: its issue.
    pub fn from(mut self, from: impl IntoElement) -> TaskCard {
        self.from = Some(from.into_any_element());
        self
    }

    /// Anything else for the foot, in a few words.
    pub fn meta(mut self, meta: impl IntoElement) -> TaskCard {
        self.meta = Some(meta.into_any_element());
        self
    }

    /// Something offered about the task, quiet at the end of its foot's facts: keeping its parts as a preset.
    pub fn foot_note(mut self, note: impl IntoElement) -> TaskCard {
        self.foot_note = Some(note.into_any_element());
        self
    }

    /// The status in another word than the kit's (`text.status`): Ready, where the board says it so.
    pub fn status_word(mut self, word: impl Into<SharedString>) -> TaskCard {
        self.status_word = Some(word.into());
        self
    }

    pub fn on_open(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> TaskCard {
        self.on_open = Some(Rc::new(on));
        self
    }
}

impl Styled for TaskCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A task's status as this card says it: one the person stopped says who stopped it.
fn status_words(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Stopped => vocabulary_text::stopped_by_you(),
        status => vocabulary_text::task_status_text(status),
    }
}

/// The class a status gives the card (`s[status]`).
fn status_class(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Running => "running",
        TaskStatus::Yours => "you",
        TaskStatus::Paused => "paused",
        TaskStatus::Stopped => "stopped",
        // The module has no class for the others.
        _ => "",
    }
}

fn line(class: &'static str, words: SharedString) -> El {
    el(&STYLES, class)
        .tag("p")
        .attr("title", words.clone())
        .text(words)
}

impl RenderOnce for TaskCard {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.coordinator.task_card;
        let id = self.id;
        let sub = |name: &'static str| -> ElementId { (id.clone(), name).into() };
        let p = self.props;
        let yours = p.status == TaskStatus::Yours;
        let answers = p.asks.unwrap_or(yours);
        let crowd =
            usize::from(self.from.is_some()) + usize::from(p.pr.is_some() || self.meta.is_some());

        let mut top = el(&STYLES, "top").child(
            el(&STYLES, "status")
                .tag("span")
                .element(TaskGlyph::new(sub("glyph"), p.status))
                .text(
                    self.status_word
                        .unwrap_or_else(|| status_words(p.status).into()),
                ),
        );
        if let Some(now) = p.now.filter(|now| !now.is_empty()) {
            top = top.child(
                el(&STYLES, "nowText")
                    .tag("span")
                    .attr("title", now.clone())
                    .text(now),
            );
        }
        if !p.started.is_empty() {
            top = top.child(el(&STYLES, "at").tag("span").text(p.started));
        }

        let mut lead = el(&STYLES, "lead")
            .tag("span")
            .child(el(&STYLES, "leadLabel").tag("span").text(if p.question {
                t.answered_by
            } else {
                t.lead
            }))
            .child(
                Model::new(sub("lead"), p.lead)
                    .short(true)
                    .class(&STYLES, "leadModel")
                    .el(),
            );
        if let Some(effort) = p.effort {
            lead = lead.child(el(&STYLES, "effort").tag("span").text(effort));
        }
        let mut facts = el(&STYLES, "facts")
            .attr("data-crowd", crowd.to_string())
            .child(lead);
        if let Some(meta) = self.meta {
            facts = facts.child(el(&STYLES, "pr").tag("span").element(meta));
        }
        if let Some(from) = self.from {
            facts = facts.element(from);
        }
        if let Some(pr) = p.pr {
            facts = facts.child(
                el(&STYLES, "pr")
                    .tag("span")
                    .attr("title", pr.clone())
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Pr).size(11.)),
                    )
                    .child(el(&STYLES, "prName").tag("span").text(pr)),
            );
        }
        if let Some(note) = self.foot_note {
            facts = facts.element(note);
        }
        let mut foot = el(&STYLES, "foot").id(sub("foot")).child(facts);
        if let Some(on_open) = self.on_open {
            let task = p.task.clone();
            foot = foot.child(
                el(&STYLES, "next").styling(
                    NextSteps::new().child(
                        NextStep::new(sub("open"), if answers { t.answer } else { t.open })
                            .signal(yours)
                            .arrow(true)
                            .on_press(move |window, cx| on_open(&task, window, cx)),
                    ),
                ),
            );
        }

        let mut card = el(&STYLES, "card").tag("article");
        let status = status_class(p.status);
        if !status.is_empty() {
            card = card.class(&STYLES, status);
        }
        card.when(p.fresh, |card| card.class(&STYLES, "fresh"))
            .when(p.found, |card| card.class(&STYLES, "found"))
            .attr("data-task", p.task)
            .attr("data-rhythm", Rhythm::Card.name())
            .on(div()
                .id(id.clone())
                .role(Role::Article)
                .aria_label(p.title.clone()))
            .observed()
            .refine(&self.style)
            .child(top)
            .child(el(&STYLES, "title").tag("p").text(p.title))
            .children(
                p.why
                    .filter(|why| !why.is_empty())
                    .map(|why| line("why", why)),
            )
            .children(p.errands.into_iter().map(|errand| line("errand", errand)))
            .when(!p.steps.is_empty(), |card| {
                let names: Vec<&str> = p.steps.iter().map(|step| step.as_ref()).collect();
                card.element(
                    StepTrack::new(
                        sub("track"),
                        track_of(
                            &names,
                            p.at,
                            p.seen.unwrap_or(p.at),
                            p.status == TaskStatus::Done,
                        ),
                    )
                    .status(p.status)
                    .labels(true)
                    .fresh(p.fresh)
                    .class(&STYLES, "track"),
                )
            })
            .child(foot)
    }
}
