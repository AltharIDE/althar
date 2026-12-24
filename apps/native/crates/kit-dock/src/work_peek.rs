//! `dock/WorkPeek`: a task's work in the dock: its steps, each with its mark and what it did, or what a task not
//! started waits for; and at its foot who leads it. [`SettledPeek`]: settled work, what it came to.

use althar_kit::{
    css::{El, Module, el},
    foundations::{
        Icon, IconName,
        vocabulary::{TaskStatus, TrackStep},
    },
    primitives::{Model, ModelInfo, TaskGlyph, VisuallyHidden},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{peek_detail, peek_foot, peek_head_words, peek_section};

static STYLES: Module = Module::new("dock/WorkPeek/WorkPeek.module.css");

/// A done step's check's size, as its `<Icon size={10}>` says it.
const CHECK: f32 = 10.;

/// One step of the work.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PeekStep {
    pub label: SharedString,
    pub state: TrackStep,
    /// What it did, or is doing: 3 findings · Sonnet 5.
    #[serde(default)]
    pub meta: Option<SharedString>,
    /// A project rule added it.
    #[serde(default)]
    pub added: bool,
}

/// What a story's JSON gives the peek.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WorkPeekProps {
    pub title: SharedString,
    /// A line on it: why a step was added, what it produces.
    pub note: Option<SharedString>,
    pub status: Option<TaskStatus>,
    /// Its steps. Without them it hasn't started, and `waiting` says for what.
    pub steps: Vec<PeekStep>,
    /// What a task not started waits for: Starts when 419 merges.
    pub waiting: Option<SharedString>,
    pub lead: Option<ModelInfo>,
}

/// A task's work in the dock.
#[derive(IntoElement)]
pub struct WorkPeek {
    id: ElementId,
    props: WorkPeekProps,
}

impl WorkPeek {
    pub fn new(id: impl Into<ElementId>, props: WorkPeekProps) -> WorkPeek {
        WorkPeek {
            id: id.into(),
            props,
        }
    }
}

fn step_class(state: TrackStep) -> &'static str {
    match state {
        TrackStep::Done => "step done",
        TrackStep::Now => "step now",
        TrackStep::Seen => "step seen",
        TrackStep::Next => "step next",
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

impl RenderOnce for WorkPeek {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.dock.work_peek;
        let id = self.id;
        let WorkPeekProps {
            title,
            note,
            status,
            steps,
            waiting,
            lead,
        } = self.props;
        let status = status.unwrap_or(TaskStatus::Running);
        let said = |state: TrackStep| match state {
            TrackStep::Done => text.state.done,
            TrackStep::Now => text.state.now,
            TrackStep::Seen => text.state.seen,
            TrackStep::Next => text.state.next,
        };
        let body = match (steps.is_empty(), waiting) {
            (false, _) => Some(peek_section(
                &id,
                text.steps.into(),
                [el(&STYLES, "steps")
                    .maybe_class(&STYLES, status_class(status))
                    .tag("ol")
                    .on(div().id((id.clone(), "steps")).role(Role::List))
                    .observed()
                    .children(steps.into_iter().enumerate().map(|(at, step)| {
                        let mark = el(&STYLES, "mark")
                            .tag("span")
                            .map(|mark| match step.state {
                                TrackStep::Done => {
                                    mark.glyph(Icon::new(IconName::Check).size(CHECK))
                                }
                                TrackStep::Now => mark.element(TaskGlyph::new(
                                    (id.clone(), SharedString::from(format!("step-{at}"))),
                                    status,
                                )),
                                TrackStep::Seen | TrackStep::Next => mark,
                            });
                        el(&STYLES, step_class(step.state))
                            .tag("li")
                            .on(div()
                                .id((id.clone(), SharedString::from(format!("item-{at}"))))
                                .role(Role::ListItem))
                            .observed()
                            .child(mark)
                            .child(
                                el(&STYLES, "text")
                                    .tag("span")
                                    .child(
                                        el(&STYLES, "label")
                                            .tag("span")
                                            .text(step.label)
                                            .inline(VisuallyHidden::new(
                                                text.after(said(step.state)),
                                            ))
                                            .when(step.added, |label| {
                                                label.child(
                                                    el(&STYLES, "added")
                                                        .tag("span")
                                                        .text(text.added),
                                                )
                                            }),
                                    )
                                    .when_some(step.meta, |line, meta| {
                                        line.child(el(&STYLES, "meta").tag("span").text(meta))
                                    }),
                            )
                    }))],
            )),
            (true, Some(waiting)) => Some(peek_section(
                &id,
                text.waiting.into(),
                [peek_detail(text.waiting_says(&waiting).into())],
            )),
            (true, None) => None,
        };
        let foot = match lead {
            Some(lead) => peek_foot([el(&STYLES, "lead")
                .tag("span")
                .text(format!("{} ", text.lead))
                .child(
                    el(&STYLES, "model")
                        .tag("span")
                        .element(Model::new((id.clone(), "lead"), lead).inherits(true)),
                )]),
            None => peek_foot([]).text(text.chosen_later),
        };
        El::new()
            .style("display", "contents")
            .children(peek_head_words(&id, title, note))
            .when_some(body, |peek, body| peek.child(body))
            .child(foot)
    }
}

/// Settled work in the dock: what it came to.
#[derive(IntoElement)]
pub struct SettledPeek {
    id: ElementId,
    title: SharedString,
    meta: Option<SharedString>,
}

impl SettledPeek {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        meta: Option<SharedString>,
    ) -> SettledPeek {
        SettledPeek {
            id: id.into(),
            title: title.into(),
            meta,
        }
    }
}

impl RenderOnce for SettledPeek {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        El::new()
            .style("display", "contents")
            .children(peek_head_words(&self.id, self.title, self.meta))
            .child(peek_foot([]).text(words().kit.dock.settled_peek.kept))
    }
}
