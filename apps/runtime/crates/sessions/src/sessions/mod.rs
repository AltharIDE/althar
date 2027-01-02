//! The sessions: an agent started on a thread, its connection and what it says recorded, stopped, lost, and what a restart
//! finds of the ones an earlier launch left (packages/runtime/src/sessions/{sessions,sessionConnections}.ts).
//!
//! A thread has at most one session at a time, kept by its lock: whoever starts, stops or hands one over holds it. Each
//! start, stop and close runs as work of its own in the sessions' scope, behind whoever asked, so one that gives up waiting
//! never leaves an agent half started or half stopped.

mod activating;
pub mod beside;
mod calls;
mod connecting;
mod delivering;
pub mod errors;
mod flushing;
mod forgetting;
pub mod fresh_copies;
mod handing;
mod handing_over;
mod hearing;
pub mod here;
mod interrupting;
pub mod keeping;
mod laid_skills;
mod lead_options;
pub mod leading;
mod leaving;
mod left_commands;
pub mod left_running;
pub mod loading;
mod moving;
mod natives;
mod on_worker;
mod outfitting;
pub mod ports;
pub mod pursuing;
mod readings;
mod recovering;
mod resting;
mod resuming;
mod retrying;
mod routing;
pub mod running;
pub mod sending;
mod sent;
mod service;
mod stalling;
pub mod start_words;
mod starting;
mod starting_over;
mod stopping;
mod supervising;
pub mod switching;
mod undoing;
pub mod worker_waits;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::connection::Connector;
use althar_agents::system::Variables;
use althar_git::Git;
use althar_git::push_guard::Guards;
use althar_kit::background::{Background, KeyedLock, Latch, Scope};
use althar_kit::files::TaskRoot;
use althar_kit::machine::spawner::Spawner;
use althar_kit::time::Zone;
use althar_record::Ledger;
use althar_rt_place::policy::permissions::Permissions;
use althar_rt_place::policy::questions::Questions;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::reserve::Reserve;
use althar_rt_store::{Artifacts, Failures, Instance, Launch, Live, Reads};
use althar_rules::system::Machine;
use althar_tools::server::ToolServer;

use self::calls::Calls;
use self::fresh_copies::FreshCopies;
use self::handing::Handings;
use self::keeping::Keeper;
use self::ports::{AgentsHere, AroundTurns, FoldersReady, MayRun, Outfit, Times};
use self::recovering::Recovery;
use self::running::Running;
use crate::briefs::SessionBriefs;
use crate::input::batches::InputBatches;
use crate::input::files::SentFiles;
use crate::never_started::NeverStarted;
use crate::turns::steering::Steering;
use crate::turns::undo::TurnUndo;

/// What the sessions are made of.
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub launch: Launch,
    pub artifacts: Artifacts,
    pub worktree_root: TaskRoot,
    /// The environment Althar runs in, which its agents' come of.
    pub environment: Variables,
    /// Where Althar keeps the programs it downloads for its agents: one of the person's own is anywhere else.
    pub programs: Option<PathBuf>,
    pub live: Live,
    /// Where an agent that went on its own is reported.
    pub failures: Failures,
    pub follow_ups: FollowUps,
    pub permissions: Permissions,
    pub questions: Questions,
    /// Althar's hooks, whose passes the permissions leave for what the person allowed: the same ones.
    pub guards: Arc<Guards>,
    pub git: Git,
    pub copies: FreshCopies,
    pub policies: Policies,
    pub briefs: SessionBriefs,
    pub reserve: Reserve,
    pub machine: Machine,
    pub spawner: Arc<dyn Spawner>,
    pub connector: Connector,
    pub tools: Arc<ToolServer>,
    pub agents: Arc<dyn AgentsHere>,
    pub outfit: Arc<dyn Outfit>,
    /// The workers tasks run on; none where this runtime has none.
    pub workers: Option<OnWorkers>,
    pub folders: Arc<dyn FoldersReady>,
    /// The threads an agent can run on.
    pub may_run: Arc<dyn MayRun>,
    /// What waits around a task's turns.
    pub around: Arc<dyn AroundTurns>,
    pub undo: TurnUndo,
    /// The files the person sends, copied where their agents read them.
    pub files: SentFiles,
    /// The zone of the person's clock, asked for each time.
    pub zone: Arc<dyn Fn() -> Zone + Send + Sync>,
    /// A tracker's name as people know it, by its product.
    pub tracker: Arc<dyn Fn(&str) -> String + Send + Sync>,
    pub times: Times,
    pub background: Background,
    /// Closed with the runtime, once `stop_all` has stopped every session.
    pub scope: Scope,
}

/// All the sessions share.
pub(crate) struct Core {
    parts: Parts,
    instance: Instance,
    keeper: Keeper,
    /// The session running on each thread.
    running: Mutex<HashMap<String, Arc<Running>>>,
    /// Held while a thread's session is started, stopped or handed over.
    locks: KeyedLock,
    calls: Calls,
    /// The fresh sessions taking a thread now.
    handings: Handings,
    /// Where what a session holds is let go of: open until every session is.
    closing: Arc<Scope>,
    never_started: NeverStarted,
    /// Those let go of as they rested, whose next word starts them again.
    retired: Mutex<HashSet<String>>,
    /// What the person and others send, taken a burst at a time.
    batches: InputBatches,
    steering: Steering,
    /// The threads an undo takes back now: what is said to one waits for it.
    undoing: Mutex<HashMap<String, Arc<Latch>>>,
    /// What waited in the threads as this launch began, for the sessions that end with a restart.
    recovery: Recovery,
}

impl std::ops::Deref for Core {
    type Target = Parts;

    fn deref(&self) -> &Parts {
        &self.parts
    }
}

/// Takes the lock whoever held it last.
fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Core {
    fn running(&self) -> MutexGuard<'_, HashMap<String, Arc<Running>>> {
        locked(&self.running)
    }

    /// The session running on a thread.
    pub(crate) fn on(&self, thread_id: &str) -> Option<Arc<Running>> {
        self.running().get(thread_id).cloned()
    }

    fn now(&self) -> i64 {
        self.background.clock().now_millis()
    }
}

pub use self::on_worker::{OnWorkers, sent_words};
pub use self::service::{NotStarted, Sessions};
pub use self::starting::Asked;
