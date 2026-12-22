//! `screens/Automations`' `Marks`: the small pieces the tab and an automation's page share: its mark in a round chip, and
//! its runs as marks, each in the colour of what came of it.

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    foundations::{Icon, IconName, vocabulary::AutomationRunState},
    primitives::{LiveDot, LiveDotProps, Tooltip},
};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};

use serde::Deserialize;

pub(super) static STYLES: Module = Module::new("screens/Automations/Automations.module.css");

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
    /// As its mark: a clock, a pull request, a branch, a tracker's issues.
    pub(super) fn icon(self) -> IconName {
        match self {
            AutomationTrigger::Time => IconName::Clock,
            AutomationTrigger::PullRequests => IconName::Pr,
            AutomationTrigger::Branch => IconName::Branch,
            AutomationTrigger::Issues => IconName::Issues,
        }
    }
}

/// One run, as its mark and its line show it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AutomationRunMark {
    pub id: SharedString,
    pub state: AutomationRunState,
    /// When, as the person reads it: Today 9:00, Mon 2:00.
    pub at: SharedString,
    /// What came of it, in a line.
    pub words: SharedString,
}

/// Its mark in a round chip: what starts it; paused, the pause; a live dot while a run runs.
pub(super) fn chip(
    id: ElementId,
    tone: AutomationTone,
    paused: bool,
    trigger: AutomationTrigger,
    size: f32,
) -> El {
    let glyph = if size >= 36. { 16. } else { 13. };
    let classes = match tone {
        AutomationTone::Yours => "chip chipYours",
        AutomationTone::Paused => "chip chipPaused",
        AutomationTone::Live => "chip chipLive",
        AutomationTone::Quiet => "chip",
    };
    let icon = if paused {
        IconName::Hold
    } else {
        trigger.icon()
    };
    el(&STYLES, classes)
        .tag("span")
        .attr("aria-hidden", "true")
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"))
        .element(Icon::new(icon).size(glyph))
        .when(tone == AutomationTone::Live, |chip| {
            chip.child(el(&STYLES, "chipDot").tag("span").element(
                LiveDot::new((id, "live")).props(LiveDotProps {
                    pulse: true,
                    ..LiveDotProps::default()
                }),
            ))
        })
}

fn mark_class(state: AutomationRunState) -> &'static str {
    match state {
        AutomationRunState::Made => "mark markMade",
        AutomationRunState::Nothing => "mark markNothing",
        AutomationRunState::Failed => "mark markFailed",
        AutomationRunState::Missed => "mark markMissed",
        AutomationRunState::Skipped => "mark markSkipped",
        AutomationRunState::Running | AutomationRunState::Starting => "mark markRunning",
        AutomationRunState::NeedsYou => "mark markYours",
    }
}

/// A run's mark: dark where it made something, light where there was nothing to do, red where it failed, an amber ring
/// where the computer slept through it, cobalt while it runs.
pub(super) fn run_mark(state: AutomationRunState) -> El {
    el(&STYLES, mark_class(state))
        .tag("i")
        .attr("aria-hidden", "true")
}

/// How many of its last runs show.
const SHOWN: usize = 7;

/// Its last runs as marks, oldest on the left, each saying when and what came of it on hover.
pub(super) fn run_marks(
    id: &ElementId,
    runs: &[AutomationRunMark],
    label: String,
    mark: impl Fn(&str, &str) -> String,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let shown = runs.len().min(SHOWN);
    let mut marks = el(&STYLES, "marks")
        .tag("span")
        .on(div()
            .id((id.clone(), "marks"))
            .role(Role::List)
            .aria_label(label))
        .observed();
    for _ in shown..SHOWN {
        marks = marks.child(el(&STYLES, "mark markNone").tag("i"));
    }
    for run in runs.iter().take(SHOWN).rev() {
        let words = mark(&run.at, &run.words);
        let own: ElementId = (id.clone(), SharedString::from(format!("run-{}", run.id))).into();
        marks = marks.element(Tooltip::new(
            (own.clone(), "tip"),
            el(&STYLES, mark_class(run.state))
                .tag("i")
                .on(div()
                    .id(own.clone())
                    // Tab stops at each, which says what it was.
                    .track_focus(&focus_handle(&own, window, cx).tab_stop(true))
                    .role(Role::ListItem)
                    .aria_label(words.clone()))
                .observed()
                .into_any_element(),
            words,
        ));
    }
    marks
}
