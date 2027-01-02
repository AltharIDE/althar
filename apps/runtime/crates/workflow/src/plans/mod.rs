//! A task's plan before it begins (packages/runtime/src/workflow/plans/plans.ts; docs/architecture/05): proposed, it starts by
//! itself after a countdown the person can hold, or as they say; until its first step is under way, who does it, what happens
//! when it is done and where it works can still change.
//!
//! - [`record`]: a plan as its moves read it and write it;
//! - [`proposing`]: one proposed, in place of the one before;
//! - [`holding`]: one held, or taken back before anything of it began;
//! - [`asides`]: an aside's, held as the person clears it before it began;
//! - [`placing`]: where one runs;
//! - [`changing`]: its parts changed, one by one or as a preset has them;
//! - [`starting`]: one started, up to its first step;
//! - [`countdown`]: those that start by themselves.

mod asides;
mod changing;
mod countdown;
mod holding;
mod placing;
mod proposing;
mod record;
mod starting;
pub mod team_words;
mod theirs;
pub mod up_next;

use std::sync::Arc;

use althar_kit::errors::{ErrorCode, ReviewRefusedWhy};
use althar_record::Ledger;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::agents::accounts::usage::PlanUsage;
use althar_rt_place::worktrees::local::Local;
use althar_rt_read::workers::available;
use althar_rt_read::{Queries, Reading};
use althar_rt_store::failures::Failures;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, Lane, Reads};
use althar_rt_workers::execution::Execution;
use althar_wire::generated::ProjectWorker;

use crate::busy::Busy;
use crate::reviews::of_others::Reviews;
use crate::runs::Runs;
use crate::runs::checkouts::Checkouts;

pub use crate::runs::admission::Begun;
pub use changing::Reshaped;
pub use countdown::Grown;
use placing::Placed;
pub use placing::{Choice, On, lead_in};
pub use proposing::{AsPreset, Proposal};
use theirs::Which;
pub use theirs::{Theirs, held_for_them};

/// What plans are made and started with.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub local: Arc<Local>,
    pub checkouts: Checkouts,
    /// Where work can run now, and what the plans it runs on have left: which models a preset can take.
    pub limits: Limits,
    pub plan_usage: PlanUsage,
    /// Up next, which the person orders.
    pub busy: Busy,
    pub runs: Runs,
    /// Where the workers a plan may run on are read, and told where a task's folders go.
    pub queries: Queries,
    pub execution: Execution,
    /// Whose lead a plan that is one starts in its thread, rather than a run.
    pub reviews: Reviews,
    /// Told of one that couldn't start as its time came.
    pub failures: Failures,
    /// Woken as the record grows while a plan waits for another task.
    pub grown: Grown,
}

/// The tasks' plans. Cloning it shares them.
#[derive(Clone)]
pub struct Plans(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    local: Arc<Local>,
    checkouts: Checkouts,
    limits: Limits,
    plan_usage: PlanUsage,
    busy: Busy,
    runs: Runs,
    queries: Queries,
    execution: Execution,
    reviews: Reviews,
    failures: Failures,
    grown: Grown,
}

impl Plans {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            instance: parts.instance,
            local: parts.local,
            checkouts: parts.checkouts,
            limits: parts.limits,
            plan_usage: parts.plan_usage,
            busy: parts.busy,
            runs: parts.runs,
            queries: parts.queries,
            execution: parts.execution,
            reviews: parts.reviews,
            failures: parts.failures,
            grown: parts.grown,
        }))
    }

    /// Proposes a task's plan: its id. It starts by itself after the countdown, or at once with `starts_in` none.
    pub async fn propose(&self, proposal: Proposal) -> Result<String, ActError> {
        let proposed = self.propose_to_start(proposal).await?;
        self.0.wake();
        Ok(proposed)
    }

    /// Proposes a plan whoever asks starts right after: the countdown isn't woken for it, which would start it as Althar and
    /// leave them told of it before its lead is on it.
    pub async fn propose_to_start(&self, proposal: Proposal) -> Result<String, ActError> {
        let preset = self.0.preset_of(&proposal).await?;
        let there = self.0.there(Whose::Project(&proposal.project_id)).await?;
        let instance = self.0.instance.clone();
        let write = move |writing: &althar_record::Writing<'_>| {
            let on = (&instance, there.as_slice());
            proposing::propose(writing, &proposal, preset.as_ref(), on)
        };
        self.0.ledger.write(None, write).await
    }

    /// The same, but where the plan it would replace is held, or was changed by the person: that one stands, checked in the
    /// transaction that would replace it.
    pub async fn propose_sparing(
        &self,
        proposal: Proposal,
    ) -> Result<Result<String, Theirs>, ActError> {
        let preset = self.0.preset_of(&proposal).await?;
        let there = self.0.there(Whose::Project(&proposal.project_id)).await?;
        let instance = self.0.instance.clone();
        let write = move |writing: &althar_record::Writing<'_>| {
            let task = Which::OfTask(&proposal.task_id);
            if let Some(theirs) = theirs::theirs(writing, task, &instance)? {
                return Ok(Err(theirs));
            }
            let on = (&instance, there.as_slice());
            proposing::propose(writing, &proposal, preset.as_ref(), on).map(Ok)
        };
        let proposed: Result<_, ActError> = self.0.ledger.write(None, write).await;
        self.0.wake();
        proposed
    }

    /// Holds a plan until someone starts it: one counting down, or one started whose first step still waits for a place or
    /// its checkout, which leaves the line; and one a tool was to start at once, which it then leaves to them. Whether it was
    /// held; a plan under way isn't.
    pub async fn hold(&self, plan_id: &str, actor_id: &str) -> Result<bool, ActError> {
        let (id, by) = (plan_id.to_owned(), actor_id.to_owned());
        let instance = self.0.instance.clone();
        let hold = move |writing: &althar_record::Writing<'_>| {
            holding::hold(writing, (&id, &by), &instance)
        };
        let held = self.0.ledger.write(None, hold).await?;
        self.0.wake();
        Ok(held)
    }

    /// What keeps a plan not yet begun from starting where it is placed, as its card says it; none where nothing does.
    pub async fn problem(&self, plan_id: &str) -> Result<Option<ActError>, ActError> {
        let id = plan_id.to_owned();
        let read = move |connection: &Connection, reading: &Reading| {
            placing::problem(connection, reading, &id)
        };
        Ok(self.0.queries.read(Lane::Background, read).await?)
    }

    /// Where a plan not yet begun runs (ADR-103): its countdown starts it there, as Start does without a worker of its own.
    /// Whether it was held, as one counting down is that the place can't take now.
    pub async fn place(
        &self,
        plan_id: &str,
        actor_id: &str,
        choice: Choice<'_>,
    ) -> Result<bool, ActError> {
        let (id, by) = (plan_id.to_owned(), actor_id.to_owned());
        let (runs_on, chosen_at) = (choice.runs_on.map(str::to_owned), choice.chosen_at);
        let model = choice.model.map(str::to_owned);
        let there = self.0.there(Whose::Plan(plan_id)).await?;
        let place = move |writing: &althar_record::Writing<'_>| {
            let choice = Choice {
                runs_on: runs_on.as_deref(),
                chosen_at,
                model: model.as_deref(),
            };
            placing::place(writing, (&by, &id), choice, &there)
        };
        let held = match self.0.ledger.write(None, place).await? {
            Placed::Kept { held } => held,
            Placed::Out {
                worker_id,
                worktrees,
            } => {
                (self.0.execution).places(&worktrees, Some(&worker_id));
                self.0.busy.wake();
                false
            }
        };
        self.0.wake();
        Ok(held)
    }
}

/// Whose project's workers are read: a plan's, or the project itself.
#[derive(Clone, Copy)]
enum Whose<'a> {
    Plan(&'a str),
    Project(&'a str),
}

impl Inner {
    /// The workers a project has now, as a place on one is judged by them.
    async fn there(&self, whose: Whose<'_>) -> Result<Vec<ProjectWorker>, ActError> {
        let (is_plan, id) = match whose {
            Whose::Plan(id) => (true, id.to_owned()),
            Whose::Project(id) => (false, id.to_owned()),
        };
        let read = self
            .queries
            .read(Lane::Interactive, move |connection, reading| {
                if !is_plan {
                    return available(connection, reading, &id);
                }
                let project = "SELECT project_id FROM task_plans WHERE id = ?1";
                let project: Option<String> = first(connection, project, [&id], |row| row.get(0))?;
                match project {
                    Some(project) => available(connection, reading, &project),
                    None => Ok(Vec::new()),
                }
            });
        Ok(read.await?)
    }

    /// The preset a plan is proposed from, found before anything is written: a small change may start at once.
    async fn preset_of(
        &self,
        proposal: &Proposal,
    ) -> Result<Option<changing::FromPreset>, ActError> {
        let Some(preset) = &proposal.preset else {
            return Ok(None);
        };
        let given = proposal.parameters(None);
        let from = self.preset_for(&proposal.project_id, &preset.named, &given);
        from.await.map(Some)
    }

    /// Wakes the countdown, as a plan changed.
    fn wake(&self) {
        self.grown.woken().offer(());
    }

    /// Any agent Althar has may lead a review.
    fn may_lead(&self, agent_id: &str) -> Result<(), ActError> {
        match self.limits.base().agents.find(agent_id) {
            Some(_) => Ok(()),
            None => Err(no_agent()),
        }
    }
}

/// A review given to an agent Althar doesn't have.
pub(crate) fn no_agent() -> ActError {
    ErrorCode::ReviewRefused {
        why: ReviewRefusedWhy::NoAgent,
        name: None,
        state: None,
        path: None,
        repositories: None,
        said: None,
    }
    .into()
}
