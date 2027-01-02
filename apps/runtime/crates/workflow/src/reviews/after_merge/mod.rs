//! The review after a merge, in the same task (packages/runtime/src/workflow/reviews/mergeReviews.ts; a task is a conversation
//! plus parts, "After merge, in the same task"). Where a task with a reviewer has a pull request merge with something of it no
//! review read, its plan's review set after the merge or what Merge now merged, that pull request is owed a review. The task's own
//! reviewer reads a copy at the merged head, from what the last review read, in a thread of the task's own (`merge_review`), and
//! reports in the task's thread. Nothing is posted on the merged pull request.
//!
//! The merge ends only that change: the task settles where it was its last, and the review runs on all the same. What it brings
//! back is the project's rule, or the task's own word, read as the merge is heard and kept on the review: under `major` only
//! blocking and major findings, under `all` any, under `none` a plan reviewed after its merge owes no review at all. What it
//! brings back puts the task in Needs you, until the person says Fix it, which hands the findings to the lead in a turn that ships
//! as a new change after the merged one, or Leave it. A restart mid-review starts it again; one that couldn't start is tried again
//! until it does.

mod answering;
mod choosing;
mod deciding;
mod record;
mod reporting;
mod starting;
mod watching;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use althar_git::Git;
use althar_kit::background::{Background, KeyedLock, Scope};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Ledger, Writing};
use althar_rt_place::agents::Agents;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use futures_util::future::BoxFuture;

pub(crate) use self::deciding::decides;
pub(crate) use self::reporting::Report;
use crate::changes::{Catalog, Says};

/// What the reviews after a merge stand on.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub git: Git,
    pub sessions: Sessions,
    pub agents: Agents,
    /// The models each agent offers, which a reviewer's is looked up in.
    pub models: Catalog,
    /// Why one didn't start, in words for the person.
    pub says: Says,
    pub background: Background,
    pub scope: Scope,
}

/// The reviews after a merge. Cloning it shares it.
#[derive(Clone)]
pub struct MergeReviews(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    git: Git,
    sessions: Sessions,
    agents: Agents,
    models: Catalog,
    says: Says,
    background: Background,
    scope: Scope,
    /// A task's reviews after its merges, owed, decided and started one at a time.
    decisions: KeyedLock,
    /// Those whose reviewer was told once more to report, by the merged pull request.
    reminded: Mutex<HashSet<String>>,
    /// What ships each fix once the turn that makes it is over, by the message that asks for it.
    fixing: Mutex<HashMap<String, Ships>>,
}

/// What ships a fix, once its lead's turn is over.
pub type Ships = BoxFuture<'static, ()>;

/// A task's worktree its merged pull request came from.
#[derive(Clone, Debug)]
struct Place {
    id: String,
    path: PathBuf,
    base: Option<String>,
    branch: Option<String>,
    /// What Althar last pushed of it.
    pushed: Option<String>,
    /// The repository's own checkout here.
    repository: Option<PathBuf>,
}

impl MergeReviews {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            instance: parts.instance,
            git: parts.git,
            sessions: parts.sessions,
            agents: parts.agents,
            models: parts.models,
            says: parts.says,
            background: parts.background,
            scope: parts.scope,
            decisions: KeyedLock::default(),
            reminded: Mutex::default(),
            fixing: Mutex::default(),
        }))
    }

    /// A pull request of a task's merged: where something of it is to be read, its review is owed, kept before it is tried, and
    /// started. What can't start is said in the task's thread, and tried again.
    pub(crate) async fn merged(&self, task_id: &str, url: &str) {
        let inner = &self.0;
        let deciding = Box::pin(inner.merged(task_id, url));
        if let Err(error) = inner.decisions.with_lock(task_id, deciding).await {
            tracing::warn!(%error, "Could not owe a review after a merge");
        }
    }

    /// Every review after a merge owed, and one a restart cut short, started again; and those of merges a stop left undecided,
    /// read again.
    pub(crate) async fn retries(&self) {
        let missed = match self.0.missed().await {
            Ok(missed) => missed,
            Err(error) => {
                tracing::warn!(place = "Changes.reviewsAfterMerge", %error, "Could not read the merges with no review decided");
                Vec::new()
            }
        };
        for (task_id, url) in missed {
            self.merged(&task_id, &url).await;
        }
        if let Err(error) = self.0.retry().await {
            tracing::warn!(place = "Changes.reviewsAfterMerge", %error, "Could not start reviews after a merge");
        }
    }
}

impl Inner {
    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ActError> {
        Ok(self.reads.run(Lane::Interactive, read).await?)
    }

    async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        self.ledger.write(None, write).await
    }

    fn threads_payload(thread_id: &str, what: &str, url: &str) -> Json {
        Json::Fields(vec![
            ("threadId".to_owned(), thread_id.into()),
            (what.to_owned(), url.into()),
        ])
    }
}
