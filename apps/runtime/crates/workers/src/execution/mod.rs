//! What the runtime asks of the workspace's workers (`workerExecution`, packages/runtime/src/api/workerWorkspace/execution.ts, and
//! `workersForProfile`, apps/desktop/src/runtime/workers.ts), whether or not it takes any yet. A profile that keeps a worker
//! configuration listens for them from the start; one that doesn't opens its worker port the first time the person adds a worker, as
//! its own authority, without a restart.

mod agents;
mod at_work;
mod commands;
mod folders;
mod holds;
mod keeping;
mod moving;
mod opening;
mod pushes;
mod record;
mod said;

pub use agents::{Agent, Beside, Checkpoint, Ended, Helper};
pub use at_work::Held;
pub use commands::{At, Read, ReadPart, Shows, Started};
pub use folders::{
    Aside, Assigned, Begins, FetchesFrom, HowOpens, Opening, OpensFolder, Owned, TaskFolders,
};
pub use holds::{Opened, Reserved, WentThere};
pub use keeping::Away;
pub use moving::{ClosedFolder, HeldFolder};
pub use opening::FROM_WORKER;
pub use pushes::{BranchPush, Bundled, NotPushed, PushFailed, SentBack, send_script};
pub use said::Behind;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use althar_git::Git;
use althar_kit::background::{Background, First, KeyedLock, Queue, Scope};
use althar_rt_reach::relay::RelayStream;
use althar_rt_reach::relay::door::TakesWorkers;
use futures_util::future::BoxFuture;

use crate::codes::{Grant, Made};
use crate::enrolled::{Enrolled, Listed, Resume, WorkersHere};
use crate::ledger::Ledger;
use crate::network::{Opens, Workers};
use crate::runs::pool::RepositoryAccess;
use crate::runs::said::MOST_SERVER_PROGRAMS;
use crate::runs::settled::Refused;
use crate::runs::updates::{UPDATE_UNSUPPORTED, UpdateState};

/// How often the agents installed here are looked at, for the workers that are to have them.
const WANTED_EVERY: Duration = Duration::from_secs(10);

const TAKES_NONE: &str = "This workspace takes no workers.";
const COULD_NOT: &str = "The workspace couldn’t do that.";

/// What the app is told of the workspace's workers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// It opened its worker port, once the runtime was up: one more of its own ports, which no canvas may reach (ADR-104).
    Opened(u16),
    /// A worker connected, or went.
    Connection(bool),
}

/// The workspace's workers, for what runs its tasks there. Cloning it shares it.
#[derive(Clone)]
pub struct Execution(Arc<Shared>);

struct Shared {
    opens: Opens,
    scope: Scope,
    /// Held while the port is opened, so adding two workers at once opens one.
    opening: tokio::sync::Mutex<()>,
    workers: OnceLock<Workers>,
    kept: Mutex<Kept>,
    told: Queue<Told>,
    git: Git,
    /// The task folders open on them.
    holds: Mutex<holds::Holds>,
    /// One opening of a task's folder at a time, by its worktree. Tasks open side by side.
    openings: KeyedLock,
    folders: RwLock<Option<Arc<dyn TaskFolders>>>,
}

/// What the runtime gave the workers, most likely before there were any: given them as their port opens.
#[derive(Default)]
struct Kept {
    /// The workspace's names for its workers at Althar's relay.
    at_relay: Vec<String>,
    wanted_agents: Vec<String>,
    wanted_programs: Vec<String>,
}

/// The names a workspace's workers reach it by at the relay, from those its API is reached by, in their order.
fn worker_names(names: &[String]) -> Vec<String> {
    let doors = names.iter().filter_map(|name| name.strip_prefix("h-"));
    doors.map(|rest| format!("w-{rest}")).collect()
}

/// Whether a profile keeps a worker configuration; one that can't be asked keeps none, said.
async fn is_configured(profile: &Path) -> bool {
    match tokio::fs::symlink_metadata(profile.join("workers.json")).await {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            tracing::warn!(%error, "Could not read the worker configuration directory.");
            false
        }
    }
}

impl Execution {
    /// The workspace's workers, not listened for yet: [`Self::listen`] does, in `scope`.
    pub fn new(opens: Opens, git: Git, scope: &Scope) -> Self {
        let told = Queue::unbounded();
        let mut opens = opens;
        let (tells, connects) = (told.clone(), opens.connects.take());
        opens.connects = Some(Arc::new(move |worker_id: &str, connected| {
            tells.offer(Told::Connection(connected));
            if let Some(connects) = &connects {
                connects(worker_id, connected);
            }
        }));
        Self(Arc::new(Shared {
            opens,
            scope: scope.child(),
            opening: tokio::sync::Mutex::default(),
            workers: OnceLock::new(),
            kept: Mutex::default(),
            told,
            git,
            holds: Mutex::default(),
            openings: KeyedLock::new(),
            folders: RwLock::default(),
        }))
    }

    /// What the runtime knows of its tasks that the workers' side asks for, and is told: given once, as it starts.
    pub fn task_folders(&self, folders: Arc<dyn TaskFolders>) {
        let given = self.0.folders.write();
        *given.unwrap_or_else(PoisonError::into_inner) = Some(folders);
    }

    fn folders(&self) -> Option<Arc<dyn TaskFolders>> {
        let given = self.0.folders.read();
        given.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The port of the workspace's own tools here, which a folder a worker kept reaches them by as it is taken up again.
    pub fn workspace_tools(&self, port: u16) {
        self.holds().workspace_tools = Some(port);
        // What waited for it is taken up now.
        if let Some(open) = self.open() {
            open.pool().offer_all();
        }
    }

    fn background(&self) -> &Background {
        &self.0.opens.background
    }

    fn git(&self) -> &Git {
        &self.0.git
    }

    fn ledger(&self) -> Option<&Ledger> {
        self.open().map(Workers::ledger)
    }

    /// Listens for them, where the profile says the workspace takes any.
    pub async fn listen(&self) {
        let _opening = self.0.opening.lock().await;
        if self.open().is_some() || !is_configured(&self.0.opens.profile).await {
            return;
        }
        match Workers::kept(&self.0.opens, &self.0.scope).await {
            Ok(Some(workers)) => self.are(workers),
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "The worker listener could not start"),
        }
    }

    /// Stops listening, every worker's connection cut.
    pub async fn close(&self) {
        if let Some(open) = self.open() {
            open.close().await;
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn are(&self, workers: Workers) {
        let kept = self.kept();
        let pool = workers.pool();
        pool.relay_names(&kept.at_relay);
        pool.want_agents(&kept.wanted_agents);
        pool.want_server_programs(&kept.wanted_programs);
        let pool = pool.clone();
        let _ = self.0.workers.set(workers);
        drop(kept);
        // Each asked while the pool works: they read what is held here, and never ask the pool.
        let own = Arc::downgrade(&self.0);
        pool.hold_updates_while(move |worker_id| {
            let own = own.upgrade().map(Self);
            own.is_some_and(|own| own.holds().readying(worker_id).is_some())
        });
        pool.keep_runs(Arc::new(keeping::Keeps(Arc::downgrade(&self.0))));
    }

    /// The workers' side of the workspace, while it is open.
    pub fn open(&self) -> Option<&Workers> {
        self.0.workers.get()
    }

    /// The same, opened now where it isn't.
    async fn opened(&self) -> Result<&Workers, String> {
        let _opening = self.0.opening.lock().await;
        if let Some(open) = self.open() {
            return Ok(open);
        }
        let opened = Workers::open(&self.0.opens, &self.0.scope).await;
        let opened = opened.map_err(|error| error.message)?;
        let port = opened.port();
        self.are(opened);
        self.0.told.offer(Told::Opened(port));
        self.open().ok_or_else(|| COULD_NOT.to_owned())
    }

    /// What the app is told, as it happens.
    pub fn told(&self) -> &Queue<Told> {
        &self.0.told
    }

    /// The port its workers connect to, while it is open.
    pub fn port(&self) -> Option<u16> {
        self.open().map(Workers::port)
    }

    /// The workspace's names at Althar's relay, as they are now: its workers hear its names for them there, to reach it through the
    /// relay where its own addresses don't answer (apps/relay/PROTOCOL.md, section 9).
    pub fn relay_names(&self, names: &[String]) {
        let mut kept = self.kept();
        kept.at_relay = worker_names(names);
        if let Some(open) = self.open() {
            open.pool().relay_names(&kept.at_relay);
        }
    }

    /// The agents installed on the workspace, for the workers it manages.
    pub fn want_agents(&self, ids: &[String]) {
        let mut kept = self.kept();
        kept.wanted_agents = ids.to_vec();
        if let Some(open) = self.open() {
            open.pool().want_agents(ids);
        }
    }

    /// Has the workers the workspace manages get the agents installed here, as `installed` finds them on the disk: read now and then,
    /// while a worker is connected.
    pub fn wants_installed(&self, installed: impl Fn() -> Vec<String> + Send + Sync + 'static) {
        let installed = Arc::new(installed);
        let Shared { opens, scope, .. } = &*self.0;
        let own = Arc::downgrade(&self.0);
        let look = move || {
            let (own, installed) = (own.upgrade().map(Self), installed.clone());
            async move {
                let Some(own) = own else { return };
                let connected = own.open().map(|open| open.pool().connected());
                if connected.is_none_or(|connected| connected.is_empty()) {
                    return;
                }
                let read = tokio::task::spawn_blocking(move || installed()).await;
                match read {
                    Ok(installed) => own.want_agents(&installed),
                    Err(error) => {
                        tracing::warn!(%error, "Could not read which agents the workspace has");
                    }
                }
            }
        };
        let background = &opens.background;
        background.every(
            "AgentCatalog.workerPrograms",
            scope,
            WANTED_EVERY,
            First::Now,
            look,
        );
    }

    /// The programs the person's MCP servers start, for the workers that run those servers to find, or install: added to those asked
    /// for before, the latest first.
    pub fn want_server_programs(&self, programs: &[String]) {
        let mut kept = self.kept();
        kept.wanted_programs.retain(|one| !programs.contains(one));
        kept.wanted_programs.splice(0..0, programs.iter().cloned());
        kept.wanted_programs.truncate(MOST_SERVER_PROGRAMS);
        if let Some(open) = self.open() {
            open.pool().want_server_programs(programs);
        }
    }

    /// Enrolls a worker by its key, named, its port opened first where it isn't yet: with the workspace's names at the relay as they
    /// are now, so a worker set up away from its network reaches it first time.
    pub async fn add(
        &self,
        public_key: Vec<u8>,
        name: &str,
        ssh: Option<&str>,
    ) -> Result<Grant, String> {
        self.opened().await?;
        let (name, ssh) = (name.to_owned(), ssh.map(str::to_owned));
        let mut grant = self
            .asks(move |open| {
                open.enroll(&public_key, &name, ssh.as_deref())
                    .map_err(said)
            })
            .await?;
        let relays = self.kept().at_relay.clone();
        grant.relays = Some(relays).filter(|relays| !relays.is_empty());
        Ok(grant)
    }

    /// A one-time code a worker joins with, by this name: its port opened first where it isn't yet.
    pub async fn code(&self, name: &str) -> Result<Made, String> {
        self.opened().await?.code(name).await.map_err(said)
    }

    /// The projects a worker may work on, as the person picked them.
    pub async fn assign(&self, worker_id: &str, project_ids: Vec<String>) -> Result<(), String> {
        self.opened().await?;
        let worker_id = worker_id.to_owned();
        self.asks(move |open| open.assign(&worker_id, &project_ids).map_err(said))
            .await
    }

    /// Takes a worker out of this workspace for good: its certificate is no longer accepted.
    pub async fn revoke(&self, worker_id: &str) -> Result<(), String> {
        let (own, worker_id) = (self.clone(), worker_id.to_owned());
        self.asks(move |open| {
            if own.is_working(&worker_id) {
                return Err("It runs a task. Remove it once that finishes.".to_owned());
            }
            // Gone in the middle of a run, it holds its task's folder until it reconnects and says that run stopped. Taken out now,
            // it couldn't, and the folder would stay held for good.
            let outstanding = open.ledger().outstanding(&worker_id);
            if !outstanding.map_err(|error| error.to_string())?.is_empty() {
                let why = "It went offline during a task. Start it again so it can stop that work, then remove it.";
                return Err(why.to_owned());
            }
            open.revoke(&worker_id).map_err(said)
        })
        .await
    }

    /// Asks a worker to update to the workspace's release now, between its runs, or `anyway`, whatever runs there.
    pub async fn update(&self, worker_id: &str, anyway: bool) -> Result<(), String> {
        let (own, worker_id) = (self.clone(), worker_id.to_owned());
        self.asks(move |open| {
            let enrolled = open.workers().map_err(said)?;
            if enrolled.iter().all(|one| one.worker_id != worker_id) {
                return Err("This workspace has no such worker.".to_owned());
            }
            // Not while the workspace readies it for a task: told once that's let go, or after the run, between runs; anyway, now.
            if !open.pool().update(&worker_id, anyway) {
                return Err(UPDATE_UNSUPPORTED.to_owned());
            }
            // It updates before its next task: a folder taken up again after a restart, held there only in case its lead or a command
            // joins it, is let go now, so the update doesn't wait out that time.
            for hold in own.holds_on(&worker_id) {
                own.ends_linger(&hold);
            }
            own.releases_idle(&worker_id);
            Ok(())
        })
        .await
    }

    /// Whether a connected worker can fetch a repository from its code host, with its own sign-in or the one lent it, as it finds now.
    pub async fn check_repository(
        &self,
        worker_id: &str,
        url: &str,
        header: Option<&str>,
    ) -> Result<RepositoryAccess, Refused> {
        self.pool()?.check_repository(worker_id, url, header).await
    }

    /// Takes back an update a worker hasn't been told of yet.
    pub fn cancel_update(&self, worker_id: &str) -> Result<(), String> {
        let open = self.open().ok_or_else(|| TAKES_NONE.to_owned())?;
        match open.pool().cancel_update(worker_id) {
            true => Ok(()),
            false => Err("Its update has started already, or wasn’t asked for.".to_owned()),
        }
    }

    /// Asks the workers' side what reads or writes its ledger, off the threads that answer: refused where it isn't open.
    async fn asks<T: Send + 'static>(
        &self,
        ask: impl FnOnce(&Workers) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let own = self.clone();
        let asked = tokio::task::spawn_blocking(move || {
            let open = own.open().ok_or_else(|| TAKES_NONE.to_owned())?;
            ask(open)
        });
        asked.await.unwrap_or_else(|_| Err(COULD_NOT.to_owned()))
    }
}

fn said(error: crate::WorkersError) -> String {
    error.message
}

impl WorkersHere for Execution {
    fn enrolled(&self) -> Option<Vec<Enrolled>> {
        let open = self.open()?;
        let pool = open.pool();
        let connected = pool.connected().into_iter();
        let mut live: HashMap<String, _> =
            connected.map(|one| (one.worker_id.clone(), one)).collect();
        let workers = open.workers().unwrap_or_else(|error| {
            tracing::warn!(%error, "The workspace’s workers couldn’t be read");
            Vec::new()
        });
        let of = workers.into_iter().map(|one| {
            let worker_id = one.worker_id;
            let update = pool.update_of(&worker_id);
            let folder_id = {
                let outstanding = open.ledger().outstanding(&worker_id).unwrap_or_default();
                let held = outstanding.into_iter().next().map(|run| run.folder_id);
                held.or_else(|| self.holds().readying(&worker_id).cloned())
            };
            let live = live.remove(&worker_id);
            // The folder its run holds, connected or not: one that dropped in the middle of a run holds it until it says it stopped.
            Enrolled {
                name: one.name,
                ssh: one.ssh,
                project_ids: one.project_ids,
                seen: one.seen,
                joined_with: open.joined_with(&worker_id),
                update_waits_for: match update {
                    Some(UpdateState::Waiting) => self.update_waits_for(&worker_id),
                    _ => Vec::new(),
                },
                update,
                folder_id,
                refused: match live {
                    Some(_) => None,
                    None => pool.refused_for(&worker_id),
                },
                live,
                worker_id,
            }
        });
        Some(of.collect())
    }

    fn list(&self, project_id: &str) -> Vec<Listed> {
        let Some(open) = self.open() else {
            return Vec::new();
        };
        let listed = open.pool().list(project_id);
        if listed.is_empty() {
            return Vec::new();
        }
        let workers = open.workers().unwrap_or_default().into_iter();
        let mut names: HashMap<String, Option<String>> =
            workers.map(|one| (one.worker_id, one.name)).collect();
        let of = listed.into_iter().map(|live| Listed {
            name: names.remove(&live.worker_id).flatten(),
            // An older release is busy with the task it is readied for; one that runs tasks side by side takes another.
            is_busy: live.is_busy
                || (!live.is_side_by_side && self.holds().readying(&live.worker_id).is_some()),
            live,
        });
        of.collect()
    }

    fn resume_of(&self, worker_id: &str, folder_id: &str) -> Option<Resume> {
        self.resumes(worker_id, folder_id)
    }

    fn addresses(&self) -> Option<Vec<String>> {
        self.open().map(Workers::addresses)
    }

    fn adds(&self) -> bool {
        self.open().is_none_or(Workers::is_managed)
    }

    fn release(&self) -> Option<String> {
        Some(self.open()?.pool().release()?.to_owned())
    }
}

/// Its door for a worker that came through Althar's relay: none until the port is open.
impl TakesWorkers for Execution {
    fn takes(&self) -> bool {
        self.open().is_some()
    }

    fn take(
        &self,
        stream: RelayStream,
        verified: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'static, ()> {
        match self.open() {
            Some(open) => Box::pin(open.serves(stream, verified)),
            None => Box::pin(std::future::ready(())),
        }
    }
}
