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
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::agents::accounts::usage::PlanUsage;
use althar_rt_place::worktrees::local::Local;
use althar_rt_store::failures::Failures;
use althar_rt_store::{ActError, Instance, Lane, Reads};
use futures_util::future::BoxFuture;

use crate::busy::Busy;
use crate::runs::Runs;
use crate::runs::checkouts::Checkouts;

pub use crate::runs::admission::Begun;
pub use changing::Reshaped;
pub use countdown::Grown;
pub use placing::{Choice, On, unplaced};
pub use proposing::{AsPreset, Proposal};
use theirs::Which;
pub use theirs::{Theirs, held_for_them};

/// Who leads the reviews of others' pull requests (packages/runtime/src/workflow/reviews/reviews.ts): a plan that is one
/// starts its lead in its thread rather than a run.
pub trait ReviewLeads: Send + Sync {
    /// Whether one can be led here, asked before its plan is accepted.
    fn ready(&self) -> Result<(), ActError>;

    /// Starts its lead, on the plan's one step.
    fn lead<'a>(
        &'a self,
        task_id: &'a str,
        step: &'a Json,
        actor_id: &'a str,
    ) -> BoxFuture<'a, Result<(), ActError>>;
}

/// Reviews of others' pull requests aren't led here yet: such a plan is refused, and stays as it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoReviews;

impl ReviewLeads for NoReviews {
    fn ready(&self) -> Result<(), ActError> {
        Err(ActError::owed("the lead of a review of a pull request"))
    }

    fn lead<'a>(
        &'a self,
        _: &'a str,
        _: &'a Json,
        _: &'a str,
    ) -> BoxFuture<'a, Result<(), ActError>> {
        Box::pin(async { self.ready() })
    }
}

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
    pub reviews: Arc<dyn ReviewLeads>,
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
    reviews: Arc<dyn ReviewLeads>,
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
        let instance = self.0.instance.clone();
        let write = move |writing: &althar_record::Writing<'_>| {
            proposing::propose(writing, &proposal, preset.as_ref(), &instance)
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
        let instance = self.0.instance.clone();
        let write = move |writing: &althar_record::Writing<'_>| {
            let task = Which::OfTask(&proposal.task_id);
            if let Some(theirs) = theirs::theirs(writing, task, &instance)? {
                return Ok(Err(theirs));
            }
            proposing::propose(writing, &proposal, preset.as_ref(), &instance).map(Ok)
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
        let read = move |connection: &Connection| placing::problem(connection, &id);
        Ok(self.0.reads.run(Lane::Background, read).await?)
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
        let place = move |writing: &althar_record::Writing<'_>| {
            let choice = Choice {
                runs_on: runs_on.as_deref(),
                chosen_at,
            };
            placing::place(writing, &by, &id, choice)
        };
        let held = self.0.ledger.write(None, place).await?;
        self.0.wake();
        Ok(held)
    }
}

impl Inner {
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
