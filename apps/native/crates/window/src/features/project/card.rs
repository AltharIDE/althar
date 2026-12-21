//! A task's card in the Talk room (the renderer's `features/project/Card.tsx`). Before it starts, its plan: who does each
//! step, on which model and how hard it thinks, why the coordinator chose the lead, and the time it starts on its own,
//! which the runtime keeps. You can change who does a step, skip the review, hold it, or start it now. Once it starts,
//! where it stands, and a way in.
//!
//! Here are the file's module-level rules and words; the components (`Offer`, `PlanCard`, `NotBegun`, `Card`, `Shown`,
//! `Aside`) and the actions a card is given (`CardActions`, which the view model makes of the window's calls) are the
//! view model's and the views'.

use althar_contract::{
    BoardTaskPlan, CardIssue, ChangeSummary, PlanStep, PlanStepKey, TaskCard, TaskEnd, TaskPhase,
    WorksIn,
};
use althar_words::{types::AppProjectsCard, words};

use crate::shared::models::model_names::StepEfforts;
use crate::shared::tasks::TaskStatus;
use crate::shared::words::{Brand, product_brand};

/// How long a plan waits before it starts on its own where its card doesn't say: the runtime's countdown unless the person
/// changed it.
pub const COUNTDOWN: u32 = 25;

/// The card's own words.
pub fn text() -> &'static AppProjectsCard {
    &words().app.projects.card
}

/// A step's label as the card says it: a review of someone else's pull request has one step, its lead, which reviews
/// (`text.label`).
pub fn step_label(key: PlanStepKey, reviews: bool) -> &'static str {
    let label = &words().app.shared.steps.label;
    if reviews || key == PlanStepKey::Review {
        label.review
    } else {
        label.implement
    }
}

/// What a status says on a card (`text.status`): the kit's words for it, but a task done is ready here.
pub fn status_text(status: TaskStatus) -> &'static str {
    let said = &words().kit.foundations.task_status;
    match status {
        TaskStatus::Running => said.running,
        TaskStatus::Yours => said.you,
        TaskStatus::Done => text().ready,
        TaskStatus::Paused => said.paused,
        TaskStatus::Queued => said.queued,
        TaskStatus::Stopped => said.stopped,
    }
}

/// Where a card's phase stands (`STATUS`).
pub fn status_of(phase: TaskPhase) -> TaskStatus {
    match phase {
        TaskPhase::Drafting => TaskStatus::Running,
        TaskPhase::Planned => TaskStatus::Running,
        TaskPhase::Held => TaskStatus::Stopped,
        TaskPhase::Running => TaskStatus::Running,
        TaskPhase::Waiting => TaskStatus::Yours,
        TaskPhase::Ready => TaskStatus::Done,
        TaskPhase::Kept => TaskStatus::Paused,
        TaskPhase::Stopped => TaskStatus::Stopped,
        TaskPhase::Settled => TaskStatus::Done,
    }
}

/// How a plan ends, as the kit names it.
// kit: foundations/TaskEnd once the kit is the model's to name
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    DraftPr,
    ReadyPr,
    /// Push the branch; no PR.
    PushOnly,
    /// Keep it on this computer: nothing pushed until the person ships it.
    KeepHere,
}

/// The kit's ending, from the plan's (`ENDS`).
pub fn ending_of(end: TaskEnd) -> Ending {
    match end {
        TaskEnd::Draft => Ending::DraftPr,
        TaskEnd::Ready => Ending::ReadyPr,
        TaskEnd::None => Ending::PushOnly,
        TaskEnd::Here => Ending::KeepHere,
    }
}

/// The plan's ending, from the kit's (`endOf`).
pub fn end_of(ending: Ending) -> TaskEnd {
    match ending {
        Ending::DraftPr => TaskEnd::Draft,
        Ending::ReadyPr => TaskEnd::Ready,
        Ending::PushOnly => TaskEnd::None,
        Ending::KeepHere => TaskEnd::Here,
    }
}

/// Where a task works, as the kit names it (ADR-091).
// kit: foundations/WorksIn once the kit is the model's to name
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Local,
    Worktree,
}

/// The kit's place, from the plan's (`placeOf`).
pub fn place_of(works_in: WorksIn) -> Place {
    match works_in {
        WorksIn::Checkout => Place::Local,
        WorksIn::Worktree => Place::Worktree,
    }
}

/// The plan's place, from the kit's (`whereOf`).
pub fn where_of(place: Place) -> WorksIn {
    match place {
        Place::Local => WorksIn::Checkout,
        Place::Worktree => WorksIn::Worktree,
    }
}

/// An issue as the kit marks it.
// kit: coordinator/IssueRefProps once the kit is the model's to name
#[derive(Clone, Debug, PartialEq)]
pub struct IssueRef {
    pub mark: Brand,
    pub id: String,
    pub linear: bool,
    pub also: Vec<IssueRef>,
}

fn ref_of(issue: &CardIssue) -> IssueRef {
    IssueRef {
        mark: product_brand(issue.product),
        id: issue.key.clone(),
        linear: issue.product.as_str() == "linear",
        also: Vec::new(),
    }
}

/// The issues a task came from, as the kit marks them: its first, and any others after it.
pub fn from_of(card: &TaskCard) -> Option<IssueRef> {
    let issue = card.issue.as_ref()?;
    let also: Vec<IssueRef> = card
        .from_issues
        .as_deref()
        .unwrap_or_default()
        .iter()
        .skip(1)
        .map(ref_of)
        .collect();
    Some(IssueRef {
        also,
        ..ref_of(issue)
    })
}

/// A step as the kit shows it, by model; the agent's id rides on the model's runtime.
// kit: coordinator/LaunchStep once the kit is the model's to name
#[derive(Clone, Debug, PartialEq)]
pub struct LaunchStep<A> {
    pub id: PlanStepKey,
    pub label: &'static str,
    /// Who does it, as named: one, or none while no one is chosen.
    pub agents: Vec<A>,
    pub optional: bool,
    pub skipped: bool,
    /// What the person should know of its reviewer: why it isn't the one planned, or what it needs.
    pub note: Option<String>,
    /// How hard it thinks, and how hard it does with none set.
    pub efforts: StepEfforts,
}

/// The plan's steps as the kit shows them, by model; the agent's id rides on the model's runtime. A review of someone
/// else's pull request has one, its lead, which reviews. A lead on a worker names only an effort set for it; the review
/// runs on the workspace.
pub fn launch_steps<A>(
    plan: &BoardTaskPlan,
    named: impl Fn(&str, Option<&str>) -> A,
    efforts_of: impl Fn(&str, Option<&str>, Option<&str>, bool) -> StepEfforts,
    reviews: bool,
    lead_elsewhere: bool,
) -> Vec<LaunchStep<A>> {
    plan.steps
        .iter()
        .map(|step: &PlanStep| LaunchStep {
            id: step.key,
            label: step_label(step.key, reviews),
            agents: vec![named(&step.agent_id, step.model.as_deref())],
            optional: step.key == PlanStepKey::Review,
            skipped: step.skipped,
            note: if step.key == PlanStepKey::Review {
                plan.reviewer_note.clone()
            } else {
                None
            },
            efforts: efforts_of(
                &step.agent_id,
                step.model.as_deref(),
                step.effort.clone().flatten().as_deref(),
                step.key == PlanStepKey::Implement && lead_elsewhere,
            ),
        })
        .collect()
}

/// A draft's steps before anyone is chosen for them: a lead's and a reviewer's seat, open.
pub fn open_seats<A>() -> Vec<LaunchStep<A>> {
    [PlanStepKey::Implement, PlanStepKey::Review]
        .into_iter()
        .map(|key| LaunchStep {
            id: key,
            label: step_label(key, false),
            agents: Vec::new(),
            optional: false,
            skipped: false,
            note: None,
            efforts: StepEfforts::default(),
        })
        .collect()
}

/// Its latest pull request; those of its earlier rounds of work (ADR-034) are on its own view.
pub fn pull_request_of(latest: &ChangeSummary) -> String {
    format!(
        "{} {}{}",
        latest.short,
        latest.prefix,
        js_number(latest.number.get())
    )
}

/// A number as JavaScript says it in a template: a whole one without a point.
fn js_number(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{}", number as i64)
    } else {
        format!("{number}")
    }
}

/// Where an aside stands, as its card says it.
// kit: coordinator/AsideState once the kit is the model's to name
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsideState {
    Ready,
    Yours,
    Kept,
    Stopped,
    Failed,
    Waiting,
    Paused,
    Running,
}

/// Where an aside stands, as its card says it: one its lead ended unasked failed; one the person stopped is stopped.
pub fn aside_state_of(card: &TaskCard) -> AsideState {
    use althar_contract::TaskStoppedBy;
    match card.phase {
        TaskPhase::Ready | TaskPhase::Settled => {
            if card.handed_back.is_none() && card.checks_back.is_none() {
                AsideState::Ready
            } else {
                AsideState::Yours
            }
        }
        // Kept for later by the person: done, its result standing.
        TaskPhase::Kept => AsideState::Kept,
        TaskPhase::Waiting => AsideState::Yours,
        TaskPhase::Stopped => match card
            .stopped
            .as_ref()
            .and_then(|stopped| stopped.by.as_ref())
        {
            Some(TaskStoppedBy::Declined | TaskStoppedBy::Interrupted) => AsideState::Stopped,
            _ => AsideState::Failed,
        },
        TaskPhase::Held => AsideState::Stopped,
        _ => {
            if card.queued.is_some()
                || (card.plan_waits == Some(true) && card.waits_for_checkout.is_some())
            {
                AsideState::Waiting
            } else if card.waits.is_some()
                || card.reconnects.is_some()
                || card.external_wait.is_some()
            {
                AsideState::Paused
            } else {
                AsideState::Running
            }
        }
    }
}
