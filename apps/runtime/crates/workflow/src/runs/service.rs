//! The runs of tasks' plans as they go on (`Runs`, packages/runtime/src/workflow/runs/runs.ts): the lead on its step, what its
//! end leads to, and what holds a step. Each part of it is a module of its own over [`Inner`]; what a run is in the store, and
//! what one transaction does to it, is in `record`, `admission` and `steps`.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use althar_domain::kinds;
use althar_git::Git;
use althar_kit::background::{Background, Queue, Scope};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Ledger, Writing};
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::agents::accounts::limits::words::Now;
use althar_rt_place::agents::services::AgentServices;
use althar_rt_place::connections::Connections;
use althar_rt_place::connections::services::Services;
use althar_rt_place::policy::revisions::{Policies, rules_of};
use althar_rt_place::workers::back::WorkBack;
use althar_rt_place::workers::choice::Choices;
use althar_rt_sessions::out_of_usage::OutOfUsage;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::start_words::sentence;
use althar_rt_sessions::stalls::{Stalls, Steps};
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Artifacts, Instance, Lane, ReadError, Reads};
use althar_rt_workers::execution::Execution;
use althar_wire::generated::UsageLimit;

use super::admission::Admitting;
use super::checkouts::Checkouts;
use super::record::{Run, current_run};
use super::resuming::ResumingThere;
use super::toward::Towards;
use super::turnstile::Turnstile;
use super::watching::Called;
use crate::busy::{Busy, Entering, Hold};
use crate::changes::{Changes, Says};
use crate::failed::Failed;
use crate::reviews::after_merge::MergeReviews;

/// What tasks' runs stand on.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    /// This launch of the runtime, which moves a run on until another does.
    pub launch_id: String,
    /// Althar crashed, or was killed, before this launch.
    pub after_crash: bool,
    pub busy: Busy,
    pub sessions: Sessions,
    pub agents: AgentServices,
    pub policies: Policies,
    /// What a step waits on outside is read through these.
    pub connections: Connections,
    pub git: Git,
    /// What a lead showed, for its reviewer.
    pub artifacts: Artifacts,
    /// Whether the computer is online, and whether an agent's service answers.
    pub services: Services,
    /// What becomes of a lead on no step whose account ran out.
    pub out_of_usage: OutOfUsage,
    pub checkouts: Checkouts,
    pub changes: Changes,
    /// What reads the work that merged with no review of it.
    pub merge_reviews: MergeReviews,
    /// What each task's worker can start; none where this runtime has no workers.
    pub workers: Option<Choices>,
    /// Tasks' work on their workers, and where their folders are open there.
    pub work_back: WorkBack,
    pub execution: Execution,
    /// What went wrong, in words for the person.
    pub says: Says,
    pub background: Background,
    /// What follows once an aside is made a task.
    pub follow_ups: FollowUps,
    /// What looks into a step beside its turn runs in.
    pub scope: Scope,
}

/// Tasks' runs. Cloning it shares it.
#[derive(Clone)]
pub struct Runs(pub(super) Arc<Inner>);

pub(super) struct Inner {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub launch_id: String,
    pub after_crash: bool,
    pub busy: Busy,
    pub sessions: Sessions,
    pub agents: AgentServices,
    pub policies: Policies,
    pub connections: Connections,
    pub git: Git,
    pub artifacts: Artifacts,
    pub services: Services,
    pub out_of_usage_elsewhere: OutOfUsage,
    pub checkouts: Checkouts,
    pub changes: Changes,
    pub merge_reviews: MergeReviews,
    pub workers: Option<Choices>,
    pub work_back: WorkBack,
    pub execution: Execution,
    /// The held steps whose agents are being started on their workers.
    pub resuming_there: ResumingThere,
    pub says: Says,
    pub background: Background,
    pub follow_ups: FollowUps,
    pub scope: Scope,
    /// What waits for a reset or a connection is to be looked at again.
    pub holds_changed: Queue<()>,
    /// The tasks asked to work toward another branch, as they are moved to it.
    pub towards: Towards,
    /// The steps given a place in one look are placed in its order.
    pub placing: Turnstile,
    /// The threads whose agent's warning is being looked into: each once at a time.
    pub looking: Mutex<HashSet<String>>,
    /// What watches the steps' agents, which is made after.
    pub stalls: OnceLock<Stalls>,
}

/// What admits a run's steps, owned.
pub(super) struct Admits {
    instance: Instance,
    launch_id: String,
    busy: Busy,
}

impl Admits {
    /// A place for a step about to start, held until what is given is dropped; none where it waits for one.
    pub fn enter(&self, writing: &Writing<'_>, asked: &Entering) -> Result<Option<Hold>, ActError> {
        self.busy.enter(writing, asked)
    }

    pub fn admitting(&self) -> Admitting<'_> {
        Admitting {
            instance: &self.instance,
            launch_id: &self.launch_id,
            busy: &self.busy,
        }
    }
}

impl Runs {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            instance: parts.instance,
            launch_id: parts.launch_id,
            after_crash: parts.after_crash,
            busy: parts.busy,
            sessions: parts.sessions,
            agents: parts.agents,
            policies: parts.policies,
            connections: parts.connections,
            git: parts.git,
            artifacts: parts.artifacts,
            services: parts.services,
            out_of_usage_elsewhere: parts.out_of_usage,
            checkouts: parts.checkouts,
            changes: parts.changes,
            merge_reviews: parts.merge_reviews,
            workers: parts.workers,
            work_back: parts.work_back,
            execution: parts.execution,
            resuming_there: ResumingThere::default(),
            says: parts.says,
            background: parts.background,
            follow_ups: parts.follow_ups,
            scope: parts.scope,
            holds_changed: Queue::sliding(1),
            towards: Towards::default(),
            placing: Turnstile::default(),
            looking: Mutex::default(),
            stalls: OnceLock::new(),
        }))
    }

    /// Starts the steps and the answers that wait for a place as each gets one, and looks at those held for a checkout, a reset or a cause on
    /// this computer, and moves the tasks asked to work toward another branch, from here on.
    pub fn begin(&self) {
        self.0.changes.reviewed_by(Arc::new(self.called()));
        self.starts_steps();
        self.starts_answers();
        self.looks_at_held();
        self.carries_on_held();
        self.moves_towards();
    }

    /// What the runs stand on calls them back by.
    pub(super) fn called(&self) -> Called {
        Called(Arc::downgrade(&self.0))
    }

    /// The steps the runs have, for what watches their agents.
    pub fn steps(&self) -> Arc<dyn Steps> {
        Arc::new(self.called())
    }

    /// What watches the steps' agents, told as one starts afresh.
    pub fn watched_by(&self, stalls: Stalls) {
        let _ = self.0.stalls.set(stalls);
    }
}

impl Inner {
    pub fn limits(&self) -> &Limits {
        &self.agents.limits
    }

    pub fn now_millis(&self) -> i64 {
        self.background.clock().now_millis()
    }

    /// What admits a run's steps, to take into a transaction.
    pub fn own(&self) -> Admits {
        Admits {
            instance: self.instance.clone(),
            launch_id: self.launch_id.clone(),
            busy: self.busy.clone(),
        }
    }

    /// A step just started, or carried on: what its agent did before counts for no stall of it.
    pub fn freshen(&self, thread_id: &str) {
        if let Some(stalls) = self.stalls.get() {
            stalls.fresh(thread_id);
        }
    }

    /// Stops the agent on a thread, whatever becomes of it: Althar's doing, so its goal stands.
    pub async fn stops(&self, thread_id: &str) {
        if let Err(error) = self.sessions.stop_agent(thread_id, None).await {
            tracing::warn!(%error, thread = thread_id, "Could not stop a step’s agent");
        }
    }

    /// Says something with the time it is, as the person's language tells it.
    pub fn at_this_time<T>(&self, says: impl FnOnce(Now<'_>) -> T) -> T {
        says(Now {
            at: self.now_millis(),
            face: &self.agents.base.face(),
        })
    }

    /// Reads for someone who waits for it.
    pub async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ActError> {
        Ok(self.reads.run(Lane::Interactive, read).await?)
    }

    /// Writes as Althar does itself.
    pub async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        self.ledger.write(None, write).await
    }

    /// The command a thread is told something by, as Althar tells it for the person.
    pub async fn sends_by(&self, payload: Json) -> Result<Envelope, ActError> {
        let instance = &self.instance;
        let (person, device) = (instance.person_id.clone(), instance.device_id.clone());
        self.write(move |writing| {
            Ok(Envelope {
                command_id: writing.id::<kinds::Command>()?,
                command_type: "thread.send",
                actor_id: person,
                on_behalf_of: None,
                device_id: device,
                aggregate_id: None,
                payload,
            })
        })
        .await
    }

    /// The run a task is on now.
    pub async fn current(&self, task_id: &str) -> Result<Option<Run>, ActError> {
        let task = task_id.to_owned();
        self.read(move |connection| current_run(connection, &task))
            .await
    }

    /// Whether a run is still the one it was read as.
    pub async fn is_going(&self, run: &Run) -> Result<bool, ActError> {
        let run = run.clone();
        self.read(move |connection| run.is_going(connection)).await
    }

    /// Has a task's card read again, whatever becomes of it.
    pub async fn touch(&self, task_id: &str) {
        let task = task_id.to_owned();
        let touch = move |writing: &Writing<'_>| althar_rt_store::cards::touch_card(writing, &task);
        if let Err(error) = self.write(touch).await {
            tracing::warn!(%error, "Could not bring a task’s card up to date");
        }
    }

    /// What a usage limit does to a run's steps: as the rules it ran under say.
    pub async fn usage_limit_of(&self, run: &Run) -> Result<UsageLimit, ActError> {
        let id = run.id.clone();
        let cited = self.read(move |connection| {
            let policy = "SELECT policy_id FROM runs WHERE id = ?1";
            let policy: Option<Option<String>> =
                first(connection, policy, [&id], |row| row.get(0))?;
            match policy.flatten() {
                None => Ok(None),
                Some(policy) => rules_of(connection, &policy).map(Some),
            }
        });
        let rules = match cited.await? {
            Some(rules) => rules,
            None => self.policies.current(&run.project).await?.rules,
        };
        Ok(rules.usage_limit())
    }

    /// Why something didn't go, in a sentence for the person; none where there is nothing to say.
    pub fn summarized(&self, error: SessionError) -> Option<String> {
        let said = match error {
            SessionError::Failed(failed) => failed.summary,
            SessionError::Act(error) => self.in_a_line(error.into()),
        };
        Some(said).filter(|said| !said.is_empty())
    }

    /// What a step's call says of a failure: git's as the line it gave, anything else in its own words.
    pub fn in_a_line(&self, failed: Failed) -> String {
        match failed {
            Failed::Git(git) | Failed::Act(ActError::Read(ReadError::Git(git))) => {
                sentence(git.to_string())
            }
            other => (self.says)(other),
        }
    }
}
