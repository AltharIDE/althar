//! `board/WorkCard`: a task on the board while it runs: its steps as a track, the step it is on and how far along, and
//! who leads it. When the step it is on is someone else's, like a review, the card says whose. A step a project rule
//! added is counted at the foot, so a graph that grew on its own says so.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::{
        Icon, IconName,
        vocabulary::TaskStatus,
        vocabulary_text::{stopped_by_you, task_status_text},
    },
    primitives::{Model, ModelInfo, ModelList, StepTrack, TaskGlyph, VisuallyHidden, track_of},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled, Window,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{BOARD, Open, Shape, card, card_title};

static STYLES: Module = Module::new("board/WorkCard/WorkCard.module.css");

/// What a story's JSON gives a work card beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkCardProps {
    pub task: SharedString,
    /// What kind of work, in a word: Delivery, Session.
    pub kind: Option<SharedString>,
    pub title: SharedString,
    pub status: Option<TaskStatus>,
    /// Its steps, by name, in order.
    pub steps: Vec<SharedString>,
    /// The step it is on, from 0.
    pub at: usize,
    /// The furthest step it had reached, if it was sent back.
    pub seen: Option<usize>,
    /// How long it has run: 6m.
    pub elapsed: SharedString,
    pub lead: ModelInfo,
    /// Who is on the step now, when it is not the lead: the reviewers.
    pub on_step: Vec<ModelInfo>,
    /// How many of its steps a project rule added.
    pub added: u32,
    /// A word on why it stands still: resumes at 14:00.
    pub note: Option<SharedString>,
    pub current: bool,
}

/// A task at work.
#[derive(IntoElement)]
pub struct WorkCard {
    id: ElementId,
    props: WorkCardProps,
    on_open: Option<Open>,
    style: StyleRefinement,
}

impl WorkCard {
    pub fn new(id: impl Into<ElementId>, props: WorkCardProps) -> WorkCard {
        WorkCard {
            id: id.into(),
            props,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> WorkCard {
        self.on_open = Some(Rc::new(open));
        self
    }
}

impl Styled for WorkCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Where the task stands, as this card says it: Stopped is yours.
fn status_word(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Stopped => stopped_by_you(),
        other => task_status_text(other),
    }
}

impl RenderOnce for WorkCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.work_card;
        let id = self.id;
        let props = self.props;
        let status = props.status.unwrap_or(TaskStatus::Running);
        let running = status == TaskStatus::Running;
        let class = match status {
            TaskStatus::Running => "work running",
            TaskStatus::Yours => "work you",
            _ => "work",
        };
        let shell = card(&id, Shape::Card, props.current, self.on_open.clone())
            .maybe_class(&STYLES, class)
            .refine(&self.style);
        let word = status_word(status);
        let top = el(&BOARD, "top")
            .child(
                el(&STYLES, "status")
                    .tag("span")
                    .element(TaskGlyph::new((id.clone(), "glyph"), status))
                    .map(|status| match running {
                        true => status.inline(VisuallyHidden::new(word)),
                        false => status.text(word),
                    }),
            )
            .child(el(&BOARD, "ref").tag("span").text(text.task(&props.task)))
            .when_some(props.kind.filter(|kind| !kind.is_empty()), |top, kind| {
                top.child(El::new().tag("span").text(kind))
            })
            .child(
                el(&BOARD, "at")
                    .class(&STYLES, "elapsed")
                    .tag("span")
                    .text(props.elapsed.clone()),
            );
        let title = card_title(&id, props.title.clone(), self.on_open.clone(), window, cx);
        let names: Vec<&str> = props.steps.iter().map(|step| step.as_ref()).collect();
        let track = el(&STYLES, "track").element(
            StepTrack::new(
                (id.clone(), "track"),
                track_of(&names, props.at, props.seen.unwrap_or(props.at), false),
            )
            .status(status),
        );
        let now = props.steps.get(props.at).cloned().unwrap_or_default();
        let of = props.note.clone().unwrap_or_else(|| {
            text.of((props.at + 1) as f64, props.steps.len() as f64)
                .into()
        });
        let step = el(&STYLES, "step")
            .child(el(&STYLES, "now").tag("span").text(now))
            .when(!props.on_step.is_empty(), |step| {
                step.child(El::new().tag("span").element(
                    ModelList::new((id.clone(), "on-step"), props.on_step.clone()).short(true),
                ))
            })
            .child(el(&STYLES, "of").tag("span").text(of));
        let foot = el(&BOARD, "foot")
            .child(
                el(&STYLES, "lead")
                    .tag("span")
                    .child(El::new().tag("span").text(text.lead))
                    .child(
                        el(&STYLES, "leadModel")
                            .tag("span")
                            .style("display", "flex")
                            .styling(
                                Model::new((id.clone(), "lead"), props.lead.clone()).short(true),
                            ),
                    ),
            )
            .when(props.added > 0, |foot| {
                foot.child(
                    el(&STYLES, "added")
                        .tag("span")
                        .glyph(Icon::new(IconName::Plus).size(10.))
                        .child(El::new().tag("span").text(text.added(props.added as f64))),
                )
            });
        shell
            .child(top)
            .child(title)
            .child(track)
            .child(step)
            .child(foot)
    }
}
