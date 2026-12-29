//! A task's change on its code host (docs/architecture/06; packages/runtime/src/workflow/changes): the pull request it ends
//! with, and listening to it. So far its turns only follow the pull requests of a project's repositories
//! (`pull_requests::follow`).

pub mod pace;

use std::sync::Arc;
use std::time::Duration;

use althar_git::Git;
use althar_kit::background::{Background, Queue, Scope};
use althar_kit::clock::SharedClock;
use althar_record::Ledger;
use althar_rt_place::connections::Connections;
use althar_rt_store::Instance;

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
}

/// Tasks' changes on their code hosts. Cloning it shares it.
#[derive(Clone)]
pub struct Changes(Arc<Inner>);

struct Inner {
    following: Following,
    wake: Queue<Option<String>>,
}

impl Changes {
    pub fn new(parts: Parts) -> Self {
        let following = Following::new(follow::Parts {
            ledger: parts.ledger,
            instance: parts.instance,
            connections: parts.connections,
            git: parts.git,
            clock: parts.clock,
            every: EVERY.as_millis() as f64,
        });
        Self(Arc::new(Inner {
            following,
            wake: Queue::sliding(16),
        }))
    }

    /// Listens, a turn every half minute, and sooner for a task that asks.
    pub fn begin(&self, background: &Background, scope: &Scope) {
        let inner = self.0.clone();
        background.run("Changes.listen", scope, move |turns| async move {
            turns.claim(&inner.wake);
            while let Ok(asked) = turns.take_within(&inner.wake, EVERY).await {
                turns
                    .round(Box::pin(inner.listen_once(asked.flatten())))
                    .await;
            }
        });
    }
}

impl Inner {
    /// A turn: one task's changes where it asked, else all that is due.
    async fn listen_once(&self, only: Option<String>) {
        if only.is_some() {
            return;
        }
        if let Err(error) = self.following.tick().await {
            tracing::warn!(error = %error, "Could not follow the projects’ pull requests");
        }
    }
}
