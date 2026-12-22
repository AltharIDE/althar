//! A task's Graph face (the renderer's `features/task/graph/GraphFace.tsx`): its steps as the kit's StepGraph draws them, a
//! card opening its step's report in a popover by it, or, where the step waits on the person, the call to answer there, as
//! the conversation has it. A marker, and a report's way to it, take the person to that place in the conversation.

use std::rc::Rc;

use althar_contract::{AttentionRequestKind, HomeEventStepResultStep};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{GraphNodeState, IconName};
use althar_kit::primitives::{ActionButton, ActionSize, LinkButton, Problem};
use althar_kit_reads::markdown::Markdown;
use althar_kit_thread::part::{Held, holding};
use althar_kit_thread::step_graph::{
    StepGraph, StepGraphLane, StepGraphRound, StepGraphStep, StepGraphWho,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement as _, Window};

use super::graph::{Facts, TaskGraph, line_of};
use super::rounds_view::{published, review_report};
use crate::shared::thread::kit;
use crate::shared::thread::view::{OnAct, id_of};
use crate::styles;

static STYLES: Module = styles::module("renderer/features/task/graph/GraphFace.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnOpen = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;
type OnShow = Rc<dyn Fn(Option<&str>, &mut Window, &mut App)>;

/// Draws the calls waiting on a step, as the conversation has them.
pub type DrawCalls = Rc<dyn Fn(&Facts, &mut Window, &mut App) -> Vec<Held>>;

/// What the face is drawn with.
pub struct Face {
    pub graph: Rc<TaskGraph>,
    /// The step whose popover is open.
    pub open: Option<String>,
    pub on_open: OnOpen,
    /// Goes to an item of the conversation by its id; with none, to the conversation as it is.
    pub on_show: OnShow,
    pub calls: DrawCalls,
    pub on: OnAct,
    /// What went wrong with the last thing done, an answer given here among them; and its dismissal.
    pub error: Option<String>,
    pub on_dismiss: Then,
}

/// What went wrong, in a line, with the way to put it away.
fn failure(error: &str, dismiss: &Then) -> El {
    let dismiss = dismiss.clone();
    el(&STYLES, "failure").element(
        Problem::new("graph-failed", error.to_owned()).action(
            LinkButton::new("graph-dismiss", words().app.task.graph_face.dismiss)
                .on_click(move |_, window, cx| dismiss(window, cx)),
        ),
    )
}

/// What a step's popover holds: the call waiting on it, else its report, else where it stands, in a line; and the way to
/// its report in the conversation.
fn detail(face: &Face, id: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let text = &words().app.task.graph_face;
    let Some(facts) = face.graph.facts.get(id) else {
        return El::new().into_any_element();
    };
    let line = |said: String| el(&STYLES, "line").tag("p").text(said);
    let mut all = el(&STYLES, "detail");
    if let Some(error) = &face.error {
        all = all.child(failure(error, &face.on_dismiss));
    }
    all = match &facts.report {
        _ if !facts.calls.is_empty() => {
            let asks = facts
                .calls
                .iter()
                .any(|call| call.kind == AttentionRequestKind::Question);
            let all = holding(all, (face.calls)(facts, window, cx));
            if asks {
                all.child(line(text.question.to_owned()))
            } else {
                all
            }
        }
        Some(report) => match facts.step.key {
            HomeEventStepResultStep::Review => holding(
                all,
                review_report(&report.id, &report.content, &face.on, window, cx),
            ),
            HomeEventStepResultStep::Publish => {
                all.child(published(&report.id, &report.content, &face.on, window, cx))
            }
            HomeEventStepResultStep::Implement | HomeEventStepResultStep::Settle => {
                let said = report
                    .content
                    .built
                    .as_ref()
                    .unwrap_or(&report.content.summary);
                all.element(Markdown::new(
                    id_of("graph-report", &report.id),
                    said.clone(),
                ))
            }
        },
        None => {
            let took = face.graph.steps.iter().find(|step| step.id == id);
            all.child(line(line_of(
                facts,
                took.and_then(|step| step.corner.as_deref()),
            )))
        }
    };
    if let Some(report) = &facts.report {
        let (show, item) = (face.on_show.clone(), report.id.clone());
        all = all.element(
            ActionButton::new(id_of("graph-show", id), text.show)
                .size(ActionSize::Small)
                .trailing_icon(IconName::Arrow)
                .class(&STYLES, "show")
                .on_click(move |_, window, cx| show(Some(&item), window, cx)),
        );
    }
    all.into_any_element()
}

pub fn graph_face(face: Face) -> AnyElement {
    let face = Rc::new(face);
    let graph = face.graph.clone();
    let lanes = graph
        .lanes
        .iter()
        .map(|lane| StepGraphLane {
            id: lane.id.clone().into(),
            who: match &lane.model {
                Some(model) => StepGraphWho::Model {
                    model: kit::model(model),
                },
                None => StepGraphWho::Althar {
                    name: "Althar".into(),
                },
            },
            lead: lane.lead,
        })
        .collect();
    let rounds = graph
        .rounds
        .iter()
        .map(|round| StepGraphRound {
            id: round.id.clone().into(),
            by: round.by.into(),
            after: round.after.clone().map(Into::into),
            said: round.said.clone().into(),
            changed: round.changed.clone().map(Into::into),
        })
        .collect();
    let steps = graph
        .steps
        .iter()
        .map(|step| StepGraphStep {
            id: step.id.clone().into(),
            lane: step.lane.clone().into(),
            round: step.round.clone().into(),
            label: step.label.clone().into(),
            state: kit::named(step.state.as_str()).unwrap_or(GraphNodeState::Next),
            corner: step.corner.clone().map(Into::into),
            outcome: step.outcome.clone().map(Into::into),
            warn: step.warn,
        })
        .collect();
    // Where a step's popover is open, it says what went wrong there, by what was answered; else on the face.
    let in_popover = face
        .open
        .as_ref()
        .is_some_and(|open| graph.facts.contains_key(open));
    let floating = face
        .error
        .as_ref()
        .filter(|_| !in_popover)
        .map(|error| failure(error, &face.on_dismiss));
    let (opens, shows, details) = (face.clone(), face.clone(), face.clone());
    let drawn = StepGraph::new("task-graph", lanes, rounds, steps)
        .open(face.open.clone().map(Into::into))
        .on_open_change(move |id, window, cx| {
            (opens.on_open)(id.map(|id| id.to_string()), window, cx)
        })
        .on_round(move |id, window, cx| {
            let at = shows.graph.said_at.get(id).map(String::as_str);
            (shows.on_show)(at, window, cx)
        })
        .detail(Rc::new(move |id, window, cx| {
            detail(&details, id, window, cx)
        }));
    let mut all = el(&STYLES, "face")
        .style("flex", "1")
        .style("min-height", "0")
        .element(drawn);
    if let Some(floating) = floating {
        all = all.child(el(&STYLES, "floating").child(floating));
    }
    all.into_any_element()
}
