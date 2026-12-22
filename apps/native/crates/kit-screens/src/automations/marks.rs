//! `screens/Automations/Marks`: the small pieces the Automations tab and an automation's page share: its mark in a round
//! chip, and its runs as marks, each in the colour of what came of it. Internal to these screens.

use althar_kit::{
    css::{El, Module, el},
    foundations::{AutomationRunState, Icon, IconName},
    primitives::{LiveDot, Tooltip},
};
use althar_words::words;
use gpui_kit::{
    ElementId, InteractiveElement as _, IntoElement as _, Role, SharedString,
    StatefulInteractiveElement as _, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

pub(super) static STYLES: Module = Module::new("screens/Automations/Automations.module.css");

/// How many of an automation's runs its card marks.
const SHOWN: usize = 7;

/// Where an automation stands, as its colour says it: violet where it waits on you, cobalt while it runs, quiet once
/// paused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationTone {
    Yours,
    Paused,
    Live,
    #[default]
    Quiet,
}

/// What starts it: a time, or something that happens to a pull request, the default branch or an issue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationTrigger {
    #[default]
    Time,
    PullRequests,
    Branch,
    Issues,
}

impl AutomationTrigger {
    /// What starts it, as its mark: a clock, a pull request, a branch, a tracker's issues.
    pub(super) fn mark(self) -> IconName {
        match self {
            AutomationTrigger::Time => IconName::Clock,
            AutomationTrigger::PullRequests => IconName::Pr,
            AutomationTrigger::Branch => IconName::Branch,
            AutomationTrigger::Issues => IconName::Issues,
        }
    }
}

/// One run, as its mark and its line show it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AutomationRunMark {
    pub id: SharedString,
    pub state: AutomationRunState,
    /// When, as the person reads it: Today 9:00, Mon 2:00.
    pub at: SharedString,
    /// What came of it, in a line.
    pub words: SharedString,
}

/// Its mark in a round chip: what starts it (a clock for a schedule); paused, the pause; a live dot while a run runs.
pub(super) fn automation_chip(
    id: impl Into<ElementId>,
    tone: AutomationTone,
    paused: bool,
    trigger: AutomationTrigger,
    size: f32,
) -> El {
    let glyph = if size >= 36. { 16. } else { 13. };
    let icon = if paused {
        IconName::Hold
    } else {
        trigger.mark()
    };
    let toned = match tone {
        AutomationTone::Yours => Some("chipYours"),
        AutomationTone::Paused => Some("chipPaused"),
        AutomationTone::Live => Some("chipLive"),
        AutomationTone::Quiet => None,
    };
    el(&STYLES, "chip")
        .tag("span")
        .when_some(toned, |chip, toned| chip.class(&STYLES, toned))
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"))
        .attr("aria-hidden", "true")
        .element(Icon::new(icon).size(glyph))
        .when(tone == AutomationTone::Live, |chip| {
            chip.child(
                el(&STYLES, "chipDot")
                    .tag("span")
                    .element(LiveDot::new(id).pulse(true)),
            )
        })
}

fn mark_class(state: AutomationRunState) -> &'static str {
    match state {
        AutomationRunState::Made => "markMade",
        AutomationRunState::Nothing => "markNothing",
        AutomationRunState::Failed => "markFailed",
        AutomationRunState::Missed => "markMissed",
        AutomationRunState::Skipped => "markSkipped",
        AutomationRunState::Running | AutomationRunState::Starting => "markRunning",
        AutomationRunState::NeedsYou => "markYours",
    }
}

/// A run's mark: dark where it made something, light where there was nothing to do, red where it failed, an amber ring
/// where the computer slept through it, cobalt while it runs.
pub(super) fn run_mark(state: AutomationRunState) -> El {
    el(&STYLES, "mark")
        .class(&STYLES, mark_class(state))
        .tag("i")
        .attr("aria-hidden", "true")
}

/// Its last runs as marks, oldest on the left, each saying when and what came of it on hover and focus.
pub(super) fn run_marks(id: &ElementId, runs: &[AutomationRunMark]) -> El {
    let t = &words().kit.screens.automations;
    let shown = &runs[..runs.len().min(SHOWN)];
    let mut marks = el(&STYLES, "marks").tag("span").on(div()
        .id((id.clone(), "marks"))
        .role(Role::List)
        .aria_label(t.marks(shown.len() as f64)));
    marks = marks.observed();
    for _ in shown.len()..SHOWN {
        marks = marks.child(
            el(&STYLES, "mark markNone")
                .tag("i")
                .attr("aria-hidden", "true"),
        );
    }
    for run in shown.iter().rev() {
        let said: SharedString = t.mark(&run.at, &run.words).into();
        let own: ElementId = (id.clone(), run.id.clone()).into();
        let mark = el(&STYLES, "mark")
            .class(&STYLES, mark_class(run.state))
            .tag("i")
            .id(own.clone())
            .on(div()
                .id(own.clone())
                .role(Role::ListItem)
                .aria_label(said.clone())
                .tab_index(0))
            .observed();
        marks = marks.element(Tooltip::new((own, "tip"), mark.into_any_element(), said));
    }
    marks
}
