//! What the home's screen lists, worked out of its model for its view to draw (the renderer's `HomeView.tsx`, its
//! part that isn't drawing): what the loop did in a line each, what is in progress, each project's row, and what its
//! waiting tasks wait for.

use std::collections::{HashMap, HashSet};

use althar_contract::{
    BoardTask, HomeEvent, HomeEventAnsweredBy, HomeEventDealtAbout, HomeEventStepResultStep,
    HomeEventStepResultVerdict, ProjectSummary, Queued,
};
use althar_words::words;
use jiff::Timestamp;

use super::glance::{HomeCards, ref_of};
use super::needs::ProjectRef;
use crate::data::boards::{HomeAsked, HomeWork};
use crate::features::board::lanes::yours_by_project;
use crate::shared::models::agents::{queued_count_words, queued_of_words};
use crate::shared::tasks::{Standing, TaskStatus, task_status_of};
use crate::shared::words::{ago, clock};

/// The glyph a line of what the loop did opens with.
// kit: foundations/IconName once the kit is the model's to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineIcon {
    Lock,
    Agents,
    Clock,
    Pr,
    File,
    Check,
    Quote,
}

impl LineIcon {
    /// As the kit names it.
    pub fn name(self) -> &'static str {
        match self {
            LineIcon::Lock => "lock",
            LineIcon::Agents => "agents",
            LineIcon::Clock => "clock",
            LineIcon::Pr => "pr",
            LineIcon::File => "file",
            LineIcon::Check => "check",
            LineIcon::Quote => "quote",
        }
    }
}

/// Something the loop did, as a line of the home: what, why or what came of it, whose and when.
// kit: screens/Home's HomeEvent once ported.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub id: String,
    pub project: Option<ProjectRef>,
    pub icon: LineIcon,
    pub what: String,
    /// The task, named by its title, quieter, after what happened to it.
    pub detail: Option<String>,
    pub at: String,
    /// The thread it opens: none for what was answered, which opens nothing.
    pub thread_id: Option<String>,
}

/// The first line of what a step reported.
fn first_line(summary: &str) -> &str {
    summary.split('\n').next().unwrap_or_default()
}

/// Something the loop did, as a line of the home; none for one in a project the home doesn't know, or of a kind this
/// client doesn't.
pub fn line_of(
    event: &HomeEvent,
    projects: &HashMap<String, ProjectRef>,
    now: Timestamp,
) -> Option<Line> {
    let t = &words().app.projects.home_view.event;
    let (id, at, project_id, task) = match event {
        HomeEvent::Answered(answered) => {
            let count = answered.count.get();
            return Some(Line {
                id: answered.id.clone(),
                project: None,
                icon: LineIcon::Lock,
                what: if answered.by == Some(HomeEventAnsweredBy::Coordinator) {
                    t.coordinator_answered(count)
                } else {
                    t.answered(count)
                },
                detail: None,
                at: t.since(&clock(&answered.at, now)),
                thread_id: None,
            });
        }
        HomeEvent::Step(step) => (&step.id, &step.at, &step.project_id, &step.task),
        HomeEvent::Dealt(dealt) => (&dealt.id, &dealt.at, &dealt.project_id, &dealt.task),
        _ => return None,
    };
    let project = projects.get(project_id)?;
    // The task is named by its title, quieter, after what happened to it.
    let said = |icon: LineIcon, what: String| Line {
        id: id.clone(),
        project: Some(project.clone()),
        icon,
        what,
        detail: Some(task.title.clone()),
        at: clock(at, now),
        thread_id: Some(task.thread_id.clone()),
    };
    Some(match event {
        HomeEvent::Dealt(dealt) => said(
            if dealt.about == HomeEventDealtAbout::Limit {
                LineIcon::Agents
            } else {
                LineIcon::Clock
            },
            dealt.title.clone(),
        ),
        HomeEvent::Step(step) => {
            let result = &step.result;
            match result.step {
                HomeEventStepResultStep::Publish => said(
                    LineIcon::Pr,
                    match &result.change {
                        None => first_line(&result.summary).to_owned(),
                        Some(change) => t.opened(
                            &change.noun,
                            &format!("{}{}", change.prefix, change.number.get()),
                        ),
                    },
                ),
                HomeEventStepResultStep::Implement => {
                    said(LineIcon::File, t.implemented.to_owned())
                }
                HomeEventStepResultStep::Settle => said(LineIcon::Check, t.settled.to_owned()),
                // A tick only for a review that passed; one that found something, or asked for changes, says so.
                HomeEventStepResultStep::Review => {
                    if result.verdict == Some(HomeEventStepResultVerdict::Pass) {
                        said(LineIcon::Check, t.passed.to_owned())
                    } else if result.findings.is_empty() {
                        said(LineIcon::Quote, t.asked.to_owned())
                    } else {
                        said(LineIcon::Quote, t.found(result.findings.len() as f64))
                    }
                }
            }
        }
        _ => return None,
    })
}

/// A task in progress, as the home lists it under its project.
// kit: screens/Home's HomeRun once ported.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: String,
    pub thread_id: String,
    pub project: ProjectRef,
    pub title: String,
    /// Where it stands, as its card on the board and its header say it: held, waiting its turn, or by its phase.
    pub status: TaskStatus,
}

/// Where a task stands, as its card says it.
pub fn status_of(task: &BoardTask) -> TaskStatus {
    task_status_of(&Standing {
        phase: Some(task.phase),
        queued: task.queued.is_some(),
        waits: task.waits.is_some(),
        reconnects: task.reconnects.is_some(),
        waits_for_checkout: task.waits_for_checkout.is_some(),
        waits_for: task.waits_for.as_deref(),
        ..Default::default()
    })
}

/// What is in progress, each under its project: one in a project not known yet isn't listed.
pub fn runs_of(working: &[HomeWork], refs: &HashMap<String, ProjectRef>) -> Vec<Run> {
    working
        .iter()
        .filter_map(|work| {
            Some(Run {
                id: work.task.task_id.clone(),
                thread_id: work.task.thread_id.clone(),
                project: refs.get(&work.project_id)?.clone(),
                title: work.task.title.clone(),
                status: status_of(&work.task),
            })
        })
        .collect()
}

/// What a project's waiting tasks wait for, as its row says it with how many: this computer's places, the same for
/// each, or the worker a task's plan placed it on. Where they wait for different things, only how many.
pub fn queued_words_of(n: f64, ids: &[String], working: &[HomeWork]) -> String {
    let theirs: Vec<&Queued> = ids
        .iter()
        .filter_map(|id| {
            working
                .iter()
                .find(|work| work.task.task_id == *id)
                .and_then(|work| work.task.queued.as_ref())
        })
        .collect();
    let said: HashSet<&str> = theirs
        .iter()
        .map(|queued| queued.worker.as_deref().unwrap_or(""))
        .collect();
    match theirs.first() {
        Some(first) if said.len() <= 1 => queued_of_words(n, first),
        _ => queued_count_words(n),
    }
}

/// A project's row beside the home.
// kit: screens/Home's WorkspaceProject once ported.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectRow {
    pub id: String,
    pub project: ProjectRef,
    /// What waits in it, as its board and its tab count it.
    pub yours: usize,
    pub note: String,
    /// Nothing has worked in it yet.
    pub fresh: bool,
}

/// The projects' rows, each with what waits in it and when work last ran in it.
pub fn rows_of(
    projects: &[ProjectSummary],
    home: &HomeCards,
    merging: &HashSet<String>,
    now: Timestamp,
) -> Vec<ProjectRow> {
    let text = &words().app.projects.home_view;
    let calls: Vec<(String, althar_contract::BoardCall)> = home
        .calls
        .iter()
        .map(|HomeAsked { project_id, call }| (project_id.clone(), call.clone()))
        .collect();
    let yours = yours_by_project(&home.tasks, &calls, merging);
    projects
        .iter()
        .map(|project| ProjectRow {
            id: project.id.clone(),
            project: ref_of(project),
            yours: yours.get(&project.id).copied().unwrap_or(0),
            note: match &project.last_work_at {
                None => text.no_work.to_owned(),
                Some(at) => text.last_work(&ago(at, now)),
            },
            fresh: project.last_work_at.is_none(),
        })
        .collect()
}

/// When the person last looked, as the line of what happened since says it.
pub fn looked_of(looked: Option<&str>, now: Timestamp) -> String {
    match looked {
        None => words().app.projects.home_view.first_look.to_owned(),
        Some(at) => ago(at, now),
    }
}
