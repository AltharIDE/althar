//! `thread/Plan`: the agent's plan, one card that updates in place, not a new message per change (ACP sends the whole
//! plan each time it changes).

use althar_kit::{
    css::{El, Module, el},
    foundations::{Icon, IconName, vocabulary::PlanState},
    primitives::{Spinner, SpinnerSize, VisuallyHidden},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};
use serde::Deserialize;

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/Plan/Plan.module.css");

/// One step of a plan.
#[derive(Clone, Debug, Deserialize)]
pub struct PlanStep {
    pub id: String,
    pub label: String,
    pub state: PlanState,
}

/// The plan, step by step.
#[derive(IntoElement)]
pub struct Plan {
    id: ElementId,
    steps: Vec<PlanStep>,
    updated: Option<SharedString>,
}

impl Plan {
    pub fn new(id: impl Into<ElementId>, steps: Vec<PlanStep>) -> Plan {
        Plan {
            id: id.into(),
            steps,
            updated: None,
        }
    }

    /// When it last changed.
    pub fn updated(mut self, updated: impl Into<SharedString>) -> Plan {
        self.updated = Some(updated.into());
        self
    }
}

impl RenderOnce for Plan {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Plan {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.plan;
        let done = self
            .steps
            .iter()
            .filter(|x| x.state == PlanState::Done)
            .count();
        let mut progress = t.progress(done as f64, self.steps.len() as f64);
        if let Some(updated) = self.updated.as_ref().filter(|updated| !updated.is_empty()) {
            progress.push_str(&format!(" · {}", t.updated(updated)));
        }
        let head = el(&STYLES, "head")
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::List).size(12.)),
            )
            .text(t.title)
            .child(el(&STYLES, "n").tag("span").text(progress));

        let mut list = el(&STYLES, "list")
            .tag("ol")
            .on(div().id((self.id.clone(), "list")).role(Role::List))
            .observed();
        for (at, step) in self.steps.iter().enumerate() {
            let mark = el(&STYLES, "mark").tag("span");
            let mark = match step.state {
                PlanState::Done => mark.child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Check).size(10.)),
                ),
                PlanState::Running => mark.element(
                    Spinner::new((self.id.clone(), format!("spin-{at}"))).size(SpinnerSize::Small),
                ),
                PlanState::Queued => mark,
            };
            let state = match step.state {
                PlanState::Done => (t.state.done, "item done"),
                PlanState::Running => (t.state.running, "item running"),
                PlanState::Queued => (t.state.queued, "item queued"),
            };
            list = list.child(
                el(&STYLES, state.1)
                    .tag("li")
                    .on(div()
                        .id((self.id.clone(), format!("item-{at}")))
                        .role(Role::ListItem))
                    .observed()
                    .child(mark)
                    .child(el(&STYLES, "text").tag("span").text(step.label.clone()))
                    .element(VisuallyHidden::new(format!(", {}", state.0))),
            );
        }

        el(&STYLES, "plan")
            .tag("section")
            .attr("aria-label", t.title)
            .on(div().id(self.id).role(Role::Region).aria_label(t.title))
            .observed()
            .child(head)
            .child(list)
    }
}
