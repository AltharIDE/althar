//! Reviews of someone else's pull request (packages/runtime/src/workflow/reviews/reviews.ts; docs/architecture/06, "Reviewing
//! someone else's pull request"). A review is a task: Althar fetches the pull request's head into a read-only copy of its
//! own, recorded as the task's folder with access `read`, detached, on no branch, a repository of its own that borrows the
//! person's objects, where git runs with none of the person's config. The task's lead reads it in reader mode under the
//! reader rules: it runs nothing of it, and, for a pull request from outside the project, reaches no network.
//!
//! The lead drafts its review with `draft_review`, a card the person posts (`crate::drafts`): nothing reaches the code host
//! until they do, or their own setting posts their team's.

mod beside;
mod fetching;
mod leading;
mod running;
mod starting;

use std::sync::Arc;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_git::Git;
use althar_kit::background::KeyedLock;
use althar_kit::errors::{ErrorCode, ReviewRefusedWhy as Why};
use althar_kit::files::TaskRoot;
use althar_record::Ledger;
use althar_rt_place::agents::Agents;
use althar_rt_place::connections::Connections;
use althar_rt_place::worktrees::room::Room;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_store::{ActError, Instance, Reads};

pub use beside::{Beside, TakenOn};
pub use running::{RunIt, Trusting};
pub use starting::{Asked, Lead, Leading, Made, Started};

use crate::pull_requests::places::Projects;

/// What reviews stand on.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub connections: Connections,
    pub git: Git,
    /// Where Althar keeps its worktrees.
    pub worktree_root: TaskRoot,
    pub room: Room,
    pub sessions: Sessions,
    /// The agents Althar has, any of which may lead one.
    pub agents: Agents,
}

/// The reviews of others' pull requests. Cloning it shares them.
#[derive(Clone)]
pub struct Reviews(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    git: Git,
    projects: Projects,
    worktree_root: TaskRoot,
    room: Room,
    sessions: Sessions,
    agents: Agents,
    /// What changes the copies a task reads waits its turn, by the task.
    one_at_a_time: KeyedLock,
}

impl Reviews {
    pub fn new(parts: Parts) -> Self {
        let reads = Reads::new(parts.ledger.store().clone());
        Self(Arc::new(Inner {
            projects: Projects {
                ledger: parts.ledger.clone(),
                reads: reads.clone(),
                instance: parts.instance.clone(),
                connections: parts.connections,
                git: parts.git.clone(),
            },
            ledger: parts.ledger,
            reads,
            instance: parts.instance,
            git: parts.git,
            worktree_root: parts.worktree_root,
            room: parts.room,
            sessions: parts.sessions,
            agents: parts.agents,
            one_at_a_time: KeyedLock::new(),
        }))
    }

    pub(super) fn reads(&self) -> &Reads {
        &self.0.reads
    }

    pub(super) fn instance(&self) -> &Instance {
        &self.0.instance
    }
}

/// Why a review couldn't be started, as the person or an agent is told.
struct Refusal {
    why: Why,
    name: Option<String>,
    state: Option<String>,
    said: Option<String>,
}

impl Refusal {
    fn of(why: Why) -> Self {
        Self {
            why,
            name: None,
            state: None,
            said: None,
        }
    }

    fn called(self, name: &str) -> Self {
        let name = Some(name.to_owned());
        Self { name, ..self }
    }

    fn said(self, said: String) -> Self {
        let said = Some(said);
        Self { said, ..self }
    }
}

impl From<Refusal> for ActError {
    fn from(refusal: Refusal) -> Self {
        Self::from(ErrorCode::ReviewRefused {
            why: refusal.why,
            name: refusal.name,
            state: refusal.state,
            path: None,
            repositories: None,
            said: refusal.said,
        })
    }
}

/// A host's failure as the person is told: a sign-in it didn't take reaches them through their connections.
fn of_host(failed: ConnectorFailed) -> ActError {
    match failed.reason {
        Reason::NotFound => Refusal::of(Why::NotThere).into(),
        _ => Refusal::of(Why::HostSaid).said(failed.message).into(),
    }
}
