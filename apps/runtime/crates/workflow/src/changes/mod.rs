//! A task's change on its code host (docs/architecture/06; packages/runtime/src/workflow/changes): the pull request it ends
//! with, and listening to it. So far it hears how one stands, and what its checks and its people say; what the person
//! publishes, pushes or merges comes with those commands, as do a merge's issue, the review owed after it, and the conflicts
//! looked for with what a pull request goes into.

pub mod checks;
pub(crate) mod heard;
pub mod keeping;
mod kept;
pub mod lead;
mod look;
mod merged;
pub mod others;
pub mod pace;
pub mod pushed;
pub mod records;
mod reruns;
mod said;
mod settling;
mod turns;
mod voices;
mod waiting;

use std::sync::Arc;
use std::time::Duration;

use althar_git::Git;
use althar_kit::background::{Background, KeyedLock, Queue, Scope, contained};
use althar_kit::clock::SharedClock;
use althar_record::{Cause, Ledger};
use althar_rt_place::connections::Connections;
use althar_rt_place::going::Going;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_read::Queries;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::{ActError, Instance, Reads};

use self::lead::Lead;
use self::turns::{Listening, PaceKept};
use crate::outward::Outside;
use crate::pull_requests::follow::{self, Following};

/// How often what Althar listens to is asked about.
const EVERY: Duration = Duration::from_secs(30);

/// What tasks' changes stand on.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub connections: Connections,
    pub git: Git,
    pub clock: SharedClock,
    pub queries: Queries,
    pub policies: Policies,
    pub follow_ups: FollowUps,
    pub going: Arc<dyn Going>,
    pub lead: Arc<dyn Lead>,
    pub background: Background,
    /// What a merge begun in a folder is finished in.
    pub scope: Scope,
    /// This launch, for what is done outside Althar.
    pub launch_id: String,
}

/// Tasks' changes on their code hosts. Cloning it shares it.
#[derive(Clone)]
pub struct Changes(Arc<Inner>);

struct Inner {
    listening: Listening,
    following: Following,
    wake: Queue<Option<String>>,
}

impl Changes {
    pub fn new(parts: Parts) -> Self {
        let every = EVERY.as_millis() as f64;
        let following = Following::new(follow::Parts {
            ledger: parts.ledger.clone(),
            instance: parts.instance.clone(),
            connections: parts.connections.clone(),
            git: parts.git.clone(),
            clock: parts.clock.clone(),
            every,
        });
        let outside = Outside {
            ledger: parts.ledger.clone(),
            launch_id: parts.launch_id,
            system_id: parts.instance.system_id.clone(),
        };
        let listening = Listening {
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            instance: parts.instance,
            git: parts.git,
            clock: parts.clock,
            queries: parts.queries,
            connections: parts.connections,
            policies: parts.policies,
            follow_ups: parts.follow_ups,
            going: parts.going,
            lead: parts.lead,
            background: parts.background,
            scope: parts.scope,
            outside,
            every,
            locks: KeyedLock::default(),
            pace: PaceKept::default(),
        };
        Self(Arc::new(Inner {
            listening,
            following,
            wake: Queue::sliding(16),
        }))
    }

    /// Listens, a turn every half minute, and sooner for a task that asks: which takes none of the rest's time, so tasks
    /// opened one after another never keep the others from being asked about.
    pub fn begin(&self) {
        let inner = self.0.clone();
        let (background, scope) = (&self.0.listening.background, &self.0.listening.scope);
        background.run("Changes.listen", scope, move |turns| async move {
            turns.claim(&inner.wake);
            let every = EVERY.as_millis() as i64;
            let mut due = inner.listening.now() + every;
            loop {
                let left = u64::try_from(due - inner.listening.now()).unwrap_or_default();
                let asked = if left == 0 {
                    None
                } else {
                    match turns
                        .take_within(&inner.wake, Duration::from_millis(left))
                        .await
                    {
                        Ok(asked) => asked.flatten(),
                        Err(_) => return,
                    }
                };
                let all = asked.is_none();
                turns.round(Box::pin(inner.listen_once(asked))).await;
                if all {
                    due = inner.listening.now() + every;
                }
            }
        });
    }

    /// At launch: what an earlier one was doing outside Althar when it stopped is uncertain.
    pub async fn reconcile(&self) {
        if let Err(error) = self.0.listening.outside.reconcile().await {
            tracing::warn!(error = %error, "Could not settle what was being done outside Althar as it stopped");
        }
    }

    /// Asks about a task's pull requests now, and often for a while.
    pub fn refresh(&self, task_id: &str) {
        let listening = &self.0.listening;
        listening.pace.news(task_id, listening.now() as f64);
        self.0.wake.offer(Some(task_id.to_owned()));
    }

    /// Listens to a task's change at `url` no more, as the person says.
    pub async fn stop_listening(
        &self,
        cause: Cause,
        task_id: &str,
        url: &str,
    ) -> Result<(), ActError> {
        self.0.listening.stop(cause, task_id, url).await
    }
}

impl Inner {
    /// A turn: one task's changes where it asked, else all that is due, then what waits for one that merged and the
    /// pull requests of the projects' repositories.
    async fn listen_once(&self, only: Option<String>) {
        let turn = contained(self.listening.turn(only.as_deref())).await;
        if let Some(Err(error)) = turn {
            tracing::warn!(error = %error, "Could not listen to tasks’ pull requests");
        }
        if only.is_some() {
            return;
        }
        let left = contained(self.listening.bring_in_left()).await;
        if let Some(Err(error)) = left {
            tracing::warn!(error = %error, "Could not read what waits for a merged change");
        }
        if let Some(Err(error)) = contained(self.following.tick()).await {
            tracing::warn!(error = %error, "Could not follow the projects’ pull requests");
        }
    }
}
