//! Merges the person asked for, each once its checks pass (ADR-081, task 5; packages/runtime/src/coordinator/mergeLine.ts):
//! a pull request of the project's, at the head they saw, in a way its repository allows. Each is an errand whose one step is
//! the merge.
//!
//! - Where the branch has the host's own queue (GitHub's merge queue, GitLab's merge trains), the step puts it there at its
//!   head, and the host merges it once the queue's checks pass.
//! - Everywhere else the errands stand in for a queue: one slot for each repository and branch, taken in the order the person
//!   asked. The one that holds it is brought up to date with the branch's head, by a merge, and waits for green there; then it
//!   merges, with auto-merge as its merge where the host has it. It holds the slot until a read shows the merge landed, and the
//!   next starts again from the branch's new head.
//!
//! A press of the person's is their word for each step, so Althar takes those itself. One kept from an agent's turn only that
//! agent's turn takes: Althar brings its branch up to date and shows where it stands, and tells its thread as it can go on
//! (`Hears`). An agent asks with `merge_pull_request` (`asking`), whose merge of a task's whole work binds each of its pull requests
//! as they come (`binding`), and takes one out with `leave_queue` (`leaving`). Each round also looks at the releases, tags and runs
//! the errands wait for (`pull_requests::watching`).

mod acting;
mod asking;
mod binding;
mod bring_up;
mod card;
mod entries;
mod leaving;
mod look;
mod news;
mod notes;
mod press;
mod pressing;
mod reporting;
mod sweep;
mod words;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use althar_connectors::model::{CodeHost, MergeWays, Repository};
use althar_git::Git;
use althar_kit::background::{AfterOpen, Background, KeyedLock, Queue, Scope};
use althar_kit::clock::SharedClock;
use althar_record::Ledger;
use althar_record::rusqlite::Connection;
use althar_rt_place::connections::Connections;
use althar_rt_store::{Instance, Lane, ReadError, Reads};

pub use self::news::{Hears, NobodyHears};
pub use self::press::Pressed;
use crate::changes::Changes;
use crate::errands::Errands;
use crate::failed::Failed;
use crate::pull_requests::places::Projects;

/// How long a sweep of the line waits for the next, unless a press wakes it sooner.
pub const LINE_EVERY: Duration = Duration::from_secs(30);

/// How long what a server supports is taken to hold, unless a call is refused for it first.
const WAYS_KEPT: Duration = Duration::from_secs(60 * 60);

/// What the line stands on.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub errands: Arc<Errands>,
    pub connections: Connections,
    pub git: Git,
    pub clock: SharedClock,
    pub changes: Changes,
    pub hears: Arc<dyn Hears>,
    pub background: Background,
    /// What a press begins is finished in.
    pub scope: Scope,
    /// What waits for the first screen.
    pub after_open: AfterOpen,
}

/// The merge line. Cloning it shares it.
#[derive(Clone)]
pub struct MergeLine(Arc<Line>);

struct Line {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    connections: Connections,
    git: Git,
    /// Where the project's pull requests are, whoever opened them.
    projects: Projects,
    clock: SharedClock,
    changes: Changes,
    errands: Arc<Errands>,
    hears: Arc<dyn Hears>,
    background: Background,
    scope: Scope,
    after_open: AfterOpen,
    /// When this launch's line began: a press since is on its way, not one a stop cut short.
    began: i64,
    /// The line moves one step at a time, by project. Taken before a task's own lock, never after.
    locks: KeyedLock,
    poke: Queue<()>,
    /// What each server supports, by repository and branch, as it last said and when.
    ways: Mutex<HashMap<String, (i64, MergeWays)>>,
}

impl MergeLine {
    pub fn new(parts: Parts) -> Self {
        let reads = Reads::new(parts.ledger.store().clone());
        let projects = Projects {
            ledger: parts.ledger.clone(),
            reads: reads.clone(),
            instance: parts.instance.clone(),
            connections: parts.connections.clone(),
            git: parts.git.clone(),
        };
        Self(Arc::new(Line {
            projects,
            errands: parts.errands,
            reads,
            ledger: parts.ledger,
            began: parts.clock.now_millis(),
            instance: parts.instance,
            connections: parts.connections,
            git: parts.git,
            clock: parts.clock,
            changes: parts.changes,
            hears: parts.hears,
            background: parts.background,
            scope: parts.scope,
            after_open: parts.after_open,
            locks: KeyedLock::default(),
            poke: Queue::sliding(1),
            ways: Mutex::default(),
        }))
    }

    /// Sweeps the lines, a turn every half minute, and sooner once a press asks; and once the first screen is there, takes up
    /// the presses a stop cut short.
    pub fn begin(&self) {
        let line = self.0.clone();
        (self.0.background).run("MergeLine.tick", &self.0.scope, move |turns| async move {
            turns.claim(&line.poke);
            while turns.take_within(&line.poke, LINE_EVERY).await.is_ok() {
                turns.round(Box::pin(line.tick())).await;
            }
        });
        let line = self.0.clone();
        let gate = self.0.after_open.clone();
        let taking_up = async move { line.take_up().await };
        (self.0.background).after_open("MergeLine.takeUp", &self.0.scope, gate, taking_up);
    }
}

impl Line {
    fn now(&self) -> i64 {
        self.clock.now_millis()
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.reads.run(Lane::Background, read).await
    }

    /// What a server supports on a branch: read when first used, and again once refused.
    async fn ways_of(
        &self,
        host: &dyn CodeHost,
        repository: &Repository,
        branch: &str,
    ) -> Result<MergeWays, Failed> {
        let (key, now) = (ways_key(host, repository, branch), self.now());
        let kept = {
            let all = self.ways.lock().unwrap_or_else(PoisonError::into_inner);
            all.get(&key).cloned()
        };
        if let Some((at, ways)) = kept
            && now - at < WAYS_KEPT.as_millis() as i64
        {
            return Ok(ways);
        }
        let ways = host.merge_ways(repository, branch).await?;
        let mut all = self.ways.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(key, (now, ways.clone()));
        Ok(ways)
    }

    fn forget_ways(&self, host: &dyn CodeHost, repository: &Repository, branch: &str) {
        let mut all = self.ways.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&ways_key(host, repository, branch));
    }
}

fn ways_key(host: &dyn CodeHost, repository: &Repository, branch: &str) -> String {
    let (product, path) = (host.product(), repository.path.join("/"));
    format!("{}:{path} {branch}", product.as_str())
}
