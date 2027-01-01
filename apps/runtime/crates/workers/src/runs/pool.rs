//! The workers connected to the workspace now, and the runs it gives them (`makeAgentWorkerPool`,
//! packages/worker-protocol/src/agentRuns/agentRuns.ts): routed by a verified certificate, and the projects and agents the person
//! granted each. The ledger says what a worker may do before anything is done, and is told a run ended only as its worker says so.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::sync::oneshot;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tonic::Status;

use crate::exchange::{LEDGER_BUSY, failed};
use crate::is_protocol_id;
use crate::ledger::{Ledger, LedgerError, Run as Assignment};
use crate::protocol::wire::{self, agent_home_frame};
use crate::runs::brought::BringingBack;
use crate::runs::checkout::{is_remote_header, is_remote_url, send_limit};
use crate::runs::commands::{UNANSWERED, lose};
use crate::runs::previews::Previews;
use crate::runs::process::{KEPT_RUN_GONE, LOST, Process};
use crate::runs::said::{
    Capacity, MOST_CAPABILITIES, MOST_SERVER_PROGRAMS, Said, ServerProgram, is_home_address,
    is_provider_id, is_relay_name, is_server_program, once,
};
use crate::runs::settled::Refused;
use crate::runs::state::{
    Behind, Deadline, Failure, Holding, Keep, LetGo, Phase, State, Stream, TaskFolder, covers,
};
use crate::runs::updates::Timing;

/// How long a worker whose last stream ended has to come back before it is said gone: time for it to connect again.
const LEAVES_AFTER: Duration = Duration::from_secs(10);
/// How long after a reconcile ends without its run's end recorded the worker's other streams are offered it again.
const RECONCILE_AGAIN: Duration = Duration::from_secs(5);
/// How long a run stopped has to be confirmed stopped.
const STOPS_WITHIN: Duration = Duration::from_secs(6);
/// How long a worker's check of a repository may take: git's own wait for a host that doesn't answer is longer.
const CHECKED_WITHIN: Duration = Duration::from_secs(45);
/// How long a worker has to say which task folders it let go: their teardowns, side by side, have two minutes.
const KEPT_WITHIN: Duration = Duration::from_mins(5);
/// How long the workspace's addresses are taken as they were last read: its heartbeats' replies say them each second.
const ADDRESSES_FOR: Duration = Duration::from_secs(30);
const MOST_ADDRESSES: usize = 16;
/// One name at the relay for each region a workspace's pass names, at most.
const MOST_RELAY_NAMES: usize = 8;
/// How many commits a worker was sent since its streams last said what it holds are remembered.
const MOST_SENT: usize = 16;
/// How often a busy ledger is asked again to record what must be, and how long before it is let be a while.
const AGAIN: Duration = Duration::from_millis(25);
const BUSY_FOR: Duration = Duration::from_secs(2);
const LATER: Duration = Duration::from_secs(1);

/// Whether a worker can fetch a repository from its code host, as its check found: where not, git's own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepositoryAccess {
    Fetches,
    Refused(String),
}

/// What the workspace does with a run its worker may still be at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wants {
    /// It can't say yet, as it starts.
    Wait,
    /// It has no use for it: stopped, and its end recorded.
    Nothing,
    /// It takes it up again, with its tools' port here and its repositories where it has several.
    TakesUp {
        tool_port: Option<u16>,
        repositories: Vec<String>,
    },
}

/// What takes up the runs workers kept going after the workspace's streams for them ended, as when it restarted. `wants` and
/// `bring_back` are asked while the pool works, and never call it back.
pub trait KeepsRuns: Send + Sync {
    fn wants(&self, worker_id: &str, run: &Assignment) -> Wants;
    /// One it wanted, taken up.
    fn taken(&self, worker_id: &str, run: &Assignment, process: Process);
    /// One it wanted that couldn't be taken up: it ended meanwhile, or its stream was lost before it was.
    fn lost(&self, worker_id: &str, run_id: &str) -> Result<(), LedgerError>;
    /// What of a run it reconciles the workspace brings back before the worker lets its folder go, where it kept what it last took of
    /// it, once it has read where its own copy stands: none where it kept nothing of it, or all of it is the workspace's.
    fn bring_back(&self, worker_id: &str, run_id: &str) -> Option<Home>;
}

/// What comes back of a run, once the workspace knows what to ask for; failed where it couldn't read what it has.
pub type Home = BoxFuture<'static, Result<Option<BringingBack>, Refused>>;

/// Hears of a worker's streams first opened (true), or all closed.
pub type Connects = Arc<dyn Fn(&str, bool) + Send + Sync>;
type Holds = Arc<dyn Fn(&str) -> bool + Send + Sync>;
type Addresses = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// What a pool stands on.
pub struct Options {
    pub workspace_id: Arc<str>,
    pub ledger: Ledger,
    pub background: althar_kit::background::Background,
    /// The protocol version it speaks: its own, but in a test of a workspace a version ahead of its workers.
    pub version: u32,
    /// The release it brings its workers to, its own: named to each that connects on another, which updates to it before its next
    /// task. None names none.
    pub release: Option<String>,
    /// A workspace that takes up the runs its workers kept (`keep_runs`): it reconciles nothing a worker may still be at until what
    /// takes them up is given, as it starts.
    pub takes_kept_runs: bool,
    pub timing: Timing,
    pub leaves_after: Duration,
    pub connects: Option<Connects>,
}

impl Options {
    /// As a workspace opens it.
    pub fn new(
        workspace_id: Arc<str>,
        ledger: Ledger,
        background: althar_kit::background::Background,
    ) -> Self {
        Self {
            workspace_id,
            ledger,
            background,
            version: crate::protocol::VERSION,
            release: None,
            takes_kept_runs: true,
            timing: Timing::default(),
            leaves_after: LEAVES_AFTER,
            connects: None,
        }
    }
}

#[derive(Default)]
struct Reads {
    addresses: Option<Addresses>,
    /// As they were last read, and when.
    read: Option<(Instant, Vec<String>)>,
}

/// What is set once and read by all.
pub(crate) struct Shared {
    pub workspace_id: Arc<str>,
    pub ledger: Ledger,
    pub version: u32,
    pub release: Option<String>,
    pub timing: Timing,
    takes_kept_runs: bool,
    leaves_after: Duration,
    connects: Option<Connects>,
    background: althar_kit::background::Background,
    scope: althar_kit::background::Scope,
    kept: RwLock<Option<Arc<dyn KeepsRuns>>>,
    held: RwLock<Option<Holds>>,
    reads: Mutex<Reads>,
}

impl Shared {
    /// Whether the workspace holds a worker for a task it is readying there: an update waits for it.
    pub(crate) fn is_held(&self, worker_id: &str) -> bool {
        let held = self.held.read().unwrap_or_else(PoisonError::into_inner);
        held.as_ref().is_some_and(|held| held(worker_id))
    }

    fn kept(&self) -> Option<Arc<dyn KeepsRuns>> {
        let kept = self.kept.read().unwrap_or_else(PoisonError::into_inner);
        kept.clone()
    }

    /// Where its workers may reach the workspace now, best first; read at most twice a minute.
    pub(crate) fn addresses(&self) -> Vec<String> {
        let mut reads = self.reads.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, addresses)) = &reads.read
            && at.elapsed() <= ADDRESSES_FOR
        {
            return addresses.clone();
        }
        let now = reads
            .addresses
            .as_ref()
            .map(|read| read())
            .unwrap_or_default();
        let now = once(
            now.into_iter().filter(|one| is_home_address(one)),
            MOST_ADDRESSES,
        );
        reads.read = Some((Instant::now(), now.clone()));
        now
    }
}

struct Inner {
    on: Shared,
    state: Mutex<State>,
    previews: Previews,
}

/// The workers connected to the workspace. Cloning it shares it.
#[derive(Clone)]
pub struct Pool(Arc<Inner>);

/// A worker connected now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "each is a thing of its own")]
pub struct Connected {
    pub worker_id: String,
    pub said: Said,
    pub capacity: Option<Capacity>,
    pub capabilities: Vec<wire::AgentWorkerCapability>,
    /// It can't take a task now: on an older release, one runs there; or it is updating.
    pub is_busy: bool,
    /// It runs tasks side by side, as many at once as the workspace starts there.
    pub is_side_by_side: bool,
    /// How many runs of this workspace it serves now.
    pub running: usize,
    /// It keeps each task's folder for the task, not a run, until its workspace says to let it go, and pushes its branch from there.
    pub keeps_folders: bool,
}

/// What a worker holds of a project's Git history, as it said it last: a send to it need carry only what those commits lack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    /// Whether it keeps a copy at all.
    pub keeps: bool,
    pub commits: Vec<String>,
    pub most: u64,
    /// It fetches a repository from its code host itself, with its own sign-in: a send to it names where, and carries only what the
    /// host hasn't.
    pub fetches: bool,
}

impl Pool {
    /// None connected yet; its work in `scope`.
    pub fn new(options: Options, scope: &althar_kit::background::Scope) -> Self {
        Self(Arc::new(Inner {
            on: Shared {
                workspace_id: options.workspace_id,
                ledger: options.ledger,
                version: options.version,
                release: options.release,
                timing: options.timing,
                takes_kept_runs: options.takes_kept_runs,
                leaves_after: options.leaves_after,
                connects: options.connects,
                background: options.background,
                scope: scope.child(),
                kept: RwLock::default(),
                held: RwLock::default(),
                reads: Mutex::default(),
            },
            state: Mutex::default(),
            previews: Previews::default(),
        }))
    }

    pub(crate) fn on(&self) -> &Shared {
        &self.0.on
    }

    pub(crate) fn previews(&self) -> &Previews {
        &self.0.previews
    }

    /// Does one thing to what the pool knows, whole, then what it leaves to be done outside it.
    pub(crate) fn with<T>(&self, act: impl FnOnce(&mut State, &Shared) -> T) -> T {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        let done = act(&mut state, &self.0.on);
        let after = std::mem::take(&mut state.after);
        drop(state);
        for one in after {
            one(self);
        }
        done
    }

    /// Starts one piece of work of the pool's by name.
    pub(crate) fn fork(&self, name: &str, work: impl Future<Output = ()> + Send + 'static) {
        self.on().background.run(name, &self.on().scope, |_| work);
    }

    /// Does something whole, though whoever asked for it may go meanwhile.
    pub(crate) async fn whole<T: Send + 'static>(
        &self,
        name: &str,
        work: impl Future<Output = Result<T, Refused>> + Send + 'static,
    ) -> Result<T, Refused> {
        let (answer, answered) = oneshot::channel();
        self.fork(name, async move {
            // Whoever asked may have gone.
            let _ = answer.send(work.await);
        });
        answered.await.unwrap_or_else(|_| Err(Refused::new(LOST)))
    }

    /// Does something in a while.
    pub(crate) fn in_a_while(
        &self,
        name: &str,
        wait: Duration,
        act: impl FnOnce(&Pool) + Send + 'static,
    ) {
        let pool = self.clone();
        self.fork(name, async move {
            tokio::time::sleep(wait).await;
            act(&pool);
        });
    }

    /// Records what the workspace must record whatever becomes of a stream: a busy ledger is asked again as for a frame, then each
    /// second until it answers.
    fn record(&self, name: &str, record: impl Fn() -> Result<(), LedgerError> + Send + 'static) {
        self.fork(name, async move {
            let mut since = Instant::now();
            loop {
                match record() {
                    Err(error) if error.is_busy() && since.elapsed() < BUSY_FOR => {
                        tokio::time::sleep(AGAIN).await;
                    }
                    Err(error) if error.is_busy() => {
                        tokio::time::sleep(LATER).await;
                        since = Instant::now();
                    }
                    Err(error) => {
                        tracing::warn!(%error, "What became of a worker's run couldn't be recorded");
                        return;
                    }
                    Ok(()) => return,
                }
            }
        });
    }

    /// Ends a stream for what went wrong on it.
    pub(crate) fn fail(&self, id: u64, failure: &Failure) {
        self.with(|state, on| {
            let status = Status::new(failure.code, failure.message.clone());
            state.release(on, id, &failure.message, Some(status));
        });
    }

    /// Ends a stream, as its worker goes or what it was for is over.
    pub(crate) fn end(&self, id: u64, why: &str) {
        self.with(|state, on| state.release(on, id, why, None));
    }

    /// What an agent is wanted for at the workspace, by its id: named to each worker set up by it, which gets those it lacks.
    pub fn want_agents(&self, ids: &[String]) {
        let ids = ids.iter().filter(|id| is_provider_id(id)).cloned();
        self.with(|state, _| state.wanted_agents = once(ids, MOST_CAPABILITIES));
    }

    /// The programs the workspace's MCP servers start, never their arguments or environment, for the workers that run them to find,
    /// or install where a package runner is missing: added to those asked for before, the latest first.
    pub fn want_server_programs(&self, programs: &[String]) {
        let asked: Vec<_> = programs
            .iter()
            .filter(|one| is_server_program(one))
            .cloned()
            .collect();
        if asked.is_empty() {
            return;
        }
        self.with(|state, _| {
            let all = asked
                .into_iter()
                .chain(std::mem::take(&mut state.wanted_programs));
            state.wanted_programs = once(all, MOST_SERVER_PROGRAMS);
        });
    }

    /// Where a connected worker has each program its MCP servers start, as its check last said; `Some(None)` for one that doesn't
    /// run them (an older release). None for one that doesn't look for them, set up by hand, whose programs are its operator's, and
    /// where it isn't connected.
    #[allow(
        clippy::option_option,
        reason = "the three are told apart by whoever asks"
    )]
    pub fn server_programs(&self, worker_id: &str) -> Option<Option<Vec<ServerProgram>>> {
        self.with(|state, _| {
            let said = state.latest_said(worker_id)?;
            if !said.runs_servers {
                return Some(None);
            }
            said.signed_in.as_ref()?;
            Some(Some(said.server_programs.clone().unwrap_or_default()))
        })
    }

    /// The workspace's names for its workers at Althar's relay, in the order to try them: each heartbeat's reply carries them, so a
    /// worker away from the workspace's network reaches it through the relay once its own addresses don't answer.
    pub fn relay_names(&self, names: &[String]) {
        let names = names.iter().filter(|name| is_relay_name(name)).cloned();
        self.with(|state, _| state.relay_names = once(names, MOST_RELAY_NAMES));
    }

    /// Where its workers may reach the workspace now, best first, read as each heartbeat's reply says them.
    pub fn home_addresses(&self, read: impl Fn() -> Vec<String> + Send + Sync + 'static) {
        let reads = &self.on().reads;
        let mut reads = reads.lock().unwrap_or_else(PoisonError::into_inner);
        *reads = Reads {
            addresses: Some(Arc::new(read)),
            read: None,
        };
    }

    /// What takes up the runs workers kept going after their streams ended.
    pub fn keep_runs(&self, keeps: Arc<dyn KeepsRuns>) {
        let kept = &self.on().kept;
        *kept.write().unwrap_or_else(PoisonError::into_inner) = Some(keeps);
        self.offer_all();
    }

    /// Offers every worker connected what it may still be at, as what the workspace wants of it changed.
    pub fn offer_all(&self) {
        self.with(|state, on| {
            let workers = state.streams.values().map(|one| one.worker_id.clone());
            for worker_id in once(workers, usize::MAX) {
                state.offer_again(on, &worker_id);
            }
        });
    }

    pub(crate) fn give_taken(&self, worker_id: &str, run: &Assignment, process: Process) {
        if let Some(kept) = self.on().kept() {
            kept.taken(worker_id, run, process);
        }
    }

    /// What holds a worker's update back: a task its workspace readies there. Asked while the pool works, it never calls it back.
    pub fn hold_updates_while(&self, held: impl Fn(&str) -> bool + Send + Sync + 'static) {
        let holds = &self.on().held;
        *holds.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(held));
    }

    /// The release it brings its workers to, where it names one.
    pub fn release(&self) -> Option<&str> {
        self.on().release.as_deref()
    }

    /// Of a worker it refused for the protocol it speaks and its workspace, the one to update; none for one it serves.
    pub fn refused_for(&self, worker_id: &str) -> Option<Behind> {
        self.with(|state, _| state.refused.get(worker_id).copied())
    }

    /// Whether a run of a task's folder there ended: opening it again goes on with work there.
    pub fn ran_here(&self, worker_id: &str, folder_id: &str) -> bool {
        self.on()
            .ledger
            .ran_here(worker_id, folder_id)
            .unwrap_or(false)
    }

    /// The workers connected that may work on a project, each with what it offers it.
    pub fn list(&self, project_id: &str) -> Vec<Connected> {
        let mut all = self.connected();
        all.retain_mut(|worker| {
            worker.capabilities.retain(|one| covers(one, project_id));
            for one in &mut worker.capabilities {
                // One for any project is, here, for this one.
                project_id.clone_into(&mut one.project_id);
            }
            let permits = || self.on().ledger.permits(&worker.worker_id, project_id);
            !worker.capabilities.is_empty() && permits().unwrap_or(false)
        });
        all
    }

    /// Every worker connected now, whatever it may work on: for the workspace's own list of its workers, not for placing work.
    pub fn connected(&self) -> Vec<Connected> {
        self.with(|state, _| {
            let workers = state.streams.values().map(|one| one.worker_id.clone());
            let workers = once(workers, usize::MAX);
            let all = workers.iter().filter_map(|id| state.connected(id));
            all.collect()
        })
    }

    /// What a connected worker holds of a project's history, as its stream said: what a send to it for that project may leave out,
    /// and how large it may be. None where it isn't connected.
    pub fn history(&self, worker_id: &str, project_id: &str) -> Option<History> {
        self.with(|state, _| {
            let stream = state.latest_of(worker_id)?;
            let said = stream
                .histories
                .get(project_id)
                .cloned()
                .unwrap_or_default();
            let sent = state
                .sent
                .get(&(worker_id.to_owned(), project_id.to_owned()));
            let sent = sent.filter(|_| stream.keeps_history).cloned();
            Some(History {
                keeps: stream.keeps_history,
                commits: once(said.into_iter().chain(sent.unwrap_or_default()), usize::MAX),
                most: send_limit(stream.keeps_history),
                fetches: stream.fetches,
            })
        })
    }

    /// Asks something on a worker's stream that waits for work, or any other of it, and waits for its answer so long.
    async fn asked<T>(
        &self,
        worker_id: &str,
        within: Duration,
        late: &str,
        ask: impl FnOnce(
            &mut State,
            u64,
        ) -> Result<Option<oneshot::Receiver<Result<T, Refused>>>, Refused>,
        forget: impl FnOnce(&mut Stream),
    ) -> Result<Option<T>, Refused> {
        let (id, answered) = self.with(|state, _| {
            let latest = state.streams_of(worker_id).next_back().map(|(id, _)| id);
            let idle = state.free_of(worker_id).or(latest);
            let id = idle.ok_or_else(|| Refused::gone("The worker isn’t connected."))?;
            Ok::<_, Refused>((id, ask(state, id)?))
        })?;
        let Some(answered) = answered else {
            return Ok(None);
        };
        match tokio::time::timeout(within, answered).await {
            Ok(said) => said.unwrap_or_else(|_| Err(Refused::new(LOST))).map(Some),
            Err(_) => {
                self.with(|state, _| state.streams.get_mut(&id).map(forget));
                Err(Refused::new(late))
            }
        }
    }

    /// Whether a connected worker can fetch a repository from its code host with its own sign-in, or the one lent it, as it finds
    /// now.
    pub async fn check_repository(
        &self,
        worker_id: &str,
        url: &str,
        header: Option<&str>,
    ) -> Result<RepositoryAccess, Refused> {
        let check_id = crate::new_id("wrc").map_err(|error| Refused::new(error.message))?;
        let late = "The worker didn’t say whether it can fetch the repository in time.";
        let ask = |state: &mut State, id: u64| {
            let stream = state.streams.get_mut(&id);
            let stream = stream.ok_or_else(|| Refused::new("The worker’s connection ended."))?;
            if !stream.fetches {
                let why = "Update this worker: it fetches from code hosts from its next release.";
                return Err(Refused::new(why));
            }
            if !is_remote_url(url) {
                let why = "That isn’t an address a worker fetches from.";
                return Err(Refused::new(why));
            }
            if !header.is_none_or(is_remote_header) {
                return Err(Refused::new("That isn’t a sign-in a worker’s git sends."));
            }
            let (answer, answered) = oneshot::channel();
            stream.checks.insert(check_id.clone(), answer);
            let check = wire::AgentRepositoryCheck {
                check_id: check_id.clone(),
                url: url.to_owned(),
                header: header.unwrap_or_default().to_owned(),
            };
            state.say(id, agent_home_frame::Payload::RepositoryCheck(check));
            Ok(Some(answered))
        };
        let forget = |stream: &mut Stream| drop(stream.checks.remove(&check_id));
        let said = self
            .asked(worker_id, CHECKED_WITHIN, late, ask, forget)
            .await?;
        said.ok_or_else(|| Refused::new(LOST))
    }

    /// Tells a connected worker that keeps task folders which of these projects' to keep: each other it lets go, save one a run has
    /// open there, torn down first where it keeps a teardown for it. Those it let go, and how each teardown went; none from a worker
    /// that doesn't keep them.
    pub async fn keep_folders(
        &self,
        worker_id: &str,
        project_ids: &[String],
        folders: &[TaskFolder],
    ) -> Result<LetGo, Refused> {
        let keep_id = crate::new_id("wfk").map_err(|error| Refused::new(error.message))?;
        let late = "The worker didn’t say which task folders it let go in time.";
        let ask = |state: &mut State, id: u64| {
            let stream = state.streams.get_mut(&id);
            let stream = stream.ok_or_else(|| Refused::new("The worker’s connection ended."))?;
            if !stream.keeps_folders {
                return Ok(None);
            }
            let is_project = |id: &String| is_protocol_id(id, "proj_");
            let is_folder = |one: &TaskFolder| {
                is_project(&one.project_id) && is_protocol_id(&one.folder_id, "ws_")
            };
            if !project_ids.iter().all(is_project) || !folders.iter().all(is_folder) {
                return Err(Refused::new("Those aren’t task folders a worker keeps."));
            }
            let (answer, answered) = oneshot::channel();
            let keep = Keep {
                answer,
                project_ids: project_ids.iter().cloned().collect(),
            };
            stream.keeps.insert(keep_id.clone(), keep);
            let folders = folders.iter().map(|one| wire::AgentTaskFolder {
                project_id: one.project_id.clone(),
                workspace_id: one.folder_id.clone(),
            });
            let keep = wire::AgentTaskFoldersKeep {
                keep_id: keep_id.clone(),
                project_ids: project_ids.to_vec(),
                folders: folders.collect(),
            };
            state.say(id, agent_home_frame::Payload::FoldersKeep(keep));
            Ok(Some(answered))
        };
        let forget = |stream: &mut Stream| drop(stream.keeps.remove(&keep_id));
        let said = self
            .asked(worker_id, KEPT_WITHIN, late, ask, forget)
            .await?;
        Ok(said.unwrap_or_default())
    }

    /// Stops the run a connected worker of an older release holds that the workspace has no use for any more: confirmed stopped, it is
    /// free; unconfirmed, its stream ends and the run stays outstanding, for it to reconcile as it reconnects. One that runs tasks
    /// side by side holds nothing a start waits for.
    pub fn stop_run(&self, worker_id: &str) -> bool {
        self.with(|state, _| {
            let is_one = state
                .streams_of(worker_id)
                .any(|(_, one)| !one.side_by_side);
            let last = state.streams_of(worker_id).next_back();
            let at = last.filter(|(_, one)| is_one && one.run().is_some());
            let id = at.map(|(id, _)| id);
            if let Some(id) = id {
                state.stop(id);
            }
            id.is_some()
        })
    }

    /// Tells a worker connected now that the person removed it, so it takes itself off its computer: whether it was there, idle, to
    /// hear it.
    pub fn remove(&self, worker_id: &str) -> bool {
        self.with(|state, on| {
            if state.holds_any(worker_id) {
                return false;
            }
            let streams: Vec<u64> = state.streams_of(worker_id).map(|(id, _)| id).collect();
            let Some(first) = streams.first() else {
                return false;
            };
            let removed = wire::AgentWorkerRemoved {};
            state.say(*first, agent_home_frame::Payload::Removed(removed));
            for id in streams {
                state.release(on, id, "The person removed this worker.", None);
            }
            true
        })
    }

    /// Every stream of every worker ended, as the workspace's side of them closes.
    pub(crate) async fn close(&self) {
        self.with(|state, on| {
            for id in state.streams.keys().copied().collect::<Vec<_>>() {
                state.release(on, id, LOST, None);
            }
        });
        self.on().scope.close().await;
    }
}

impl State {
    /// A worker as its streams say it: the latest's words, and whether it can take a task now.
    fn connected(&self, worker_id: &str) -> Option<Connected> {
        let last = self.latest_of(worker_id)?;
        let is_side_by_side = self.streams_of(worker_id).all(|(_, one)| one.side_by_side);
        // Side by side, it takes another whenever it isn't updating; otherwise while its one stream is free. Asked to update, it
        // takes none until it has.
        let is_busy = self.awaits_update(worker_id)
            || match is_side_by_side {
                true => self.updating.contains(worker_id),
                false => self.streams_of(worker_id).any(|(_, one)| self.is_busy(one)),
            };
        let connection = self.connections.get(&last.connection);
        let running = self
            .streams_of(worker_id)
            .filter(|(_, one)| one.holds().is_some());
        Some(Connected {
            worker_id: worker_id.to_owned(),
            said: self.said_of(last).clone(),
            capacity: connection.and_then(super::state::Connection::capacity_now),
            capabilities: last.capabilities.clone(),
            is_busy,
            is_side_by_side,
            running: running.count(),
            keeps_folders: last.keeps_folders,
        })
    }

    /// The stream that holds a run of a worker's now.
    pub(crate) fn stream_with(&self, worker_id: &str, run_id: &str) -> Option<u64> {
        let is_it = |stream: &Stream| {
            let run = stream.run();
            run.is_some_and(|run| run.assignment.run_id == run_id)
        };
        let mut streams = self.streams_of(worker_id);
        streams.find(|(_, one)| is_it(one)).map(|(id, _)| id)
    }

    /// Whether a run is this worker's still, running on a stream of it now.
    pub(crate) fn owns(&self, on: &Shared, worker_id: &str, run_id: &str) -> bool {
        let id = self.stream_with(worker_id, run_id);
        let run = id.and_then(|id| self.streams.get(&id)?.run());
        run.is_some_and(|run| run.phase == Phase::Running)
            && on.ledger.permits_run(worker_id, run_id).unwrap_or(false)
    }

    /// The stream a run runs on now, for something to be asked of it; else why not: its worker is away, or `why_not`.
    pub(crate) fn stream_running(
        &self,
        on: &Shared,
        worker_id: &str,
        run_id: &str,
        why_not: &str,
    ) -> Result<u64, Refused> {
        if self
            .kept
            .get(run_id)
            .is_some_and(|kept| kept.stream.is_none())
        {
            return Err(Refused::new(super::process::AWAY));
        }
        let id = self.stream_with(worker_id, run_id);
        let id = id.filter(|_| self.owns(on, worker_id, run_id));
        id.ok_or_else(|| Refused::new(why_not))
    }

    /// Stops the run on a stream: its worker is asked, and confirms it on it.
    pub(crate) fn stop(&mut self, id: u64) {
        let Some(run) = self.streams.get_mut(&id).and_then(Stream::run_mut) else {
            return;
        };
        if run.phase == Phase::Stopping {
            return;
        }
        run.phase = Phase::Stopping;
        let why = Refused::new("The worker folder is stopping.");
        run.close_tools();
        run.files.close(&why);
        run.close_commands(&why);
        for (_, push) in run.pushes.drain() {
            // Whoever pushed may have gone.
            let _ = push.send(Err(why.clone()));
        }
        run.sending.cancel();
        run.accept = None;
        run.stopping.cancel();
        let why = "The worker did not confirm that the agent stopped.";
        run.deadline = Some((Instant::now() + STOPS_WITHIN, why));
        let run_id = run.assignment.run_id.clone();
        let stop = wire::AgentRunStop { run_id };
        self.say(id, agent_home_frame::Payload::Stop(stop));
    }

    /// Ends a kept run for good, what works in it with it.
    pub(crate) fn lose_kept(&mut self, run_id: &str, why: &Refused) {
        if let Some(kept) = self.kept.remove(run_id) {
            lose(kept.commands, why);
            kept.exit.settle(Err(why.clone()));
        }
    }

    /// Tells what takes up kept runs that one was lost, which it records in the ledger.
    pub(crate) fn lose(&mut self, on: &Shared, worker_id: &str, run_id: &str) {
        let Some(kept) = on.kept() else {
            return;
        };
        let (worker_id, run_id) = (worker_id.to_owned(), run_id.to_owned());
        self.later(move |pool| {
            pool.record("recording a worker's run lost", move || {
                kept.lost(&worker_id, &run_id)
            });
        });
    }

    /// When a stream is given up unless something comes first.
    pub(crate) fn deadline(&self, id: u64) -> Option<(Instant, Failure)> {
        let stream = self.streams.get(&id)?;
        let connection = self.connections.get(&stream.connection)?;
        let quiet = connection.heard + connection.quiet;
        let why = "The worker’s connection went quiet.";
        let quiet = (quiet, Failure::new(tonic::Code::Unavailable, why));
        let late = stream.run().and_then(|run| {
            let snapshot = "The worker did not return its folder changes.";
            let snapshot = run.snapshot.as_ref().map(|one| (one.until, snapshot));
            let commands = run.commands.values();
            let commands = commands.filter_map(|one| one.until.map(|until| (until, UNANSWERED)));
            let all = run.deadline.into_iter().chain(snapshot);
            let all: Option<Deadline> = all
                .chain(run.files.deadlines())
                .chain(commands)
                .min_by_key(|(until, _)| *until);
            all
        });
        Some(match late {
            Some((until, why)) if until < quiet.0 => {
                (until, Failure::new(tonic::Code::DeadlineExceeded, why))
            }
            _ => quiet,
        })
    }

    /// Ends a stream, and what was only it: a run its worker keeps is held here for its next.
    pub(crate) fn release(&mut self, on: &Shared, id: u64, why: &str, status: Option<Status>) {
        let Some(stream) = self.streams.remove(&id) else {
            return;
        };
        stream.out.end(status);
        stream.over.cancel();
        let worker_id = stream.worker_id;
        let ended =
            |what: &str| Refused::gone(format!("The worker’s connection ended before {what}"));
        // Whoever asked may have gone, here and below.
        for (_, check) in stream.checks {
            let _ = check.send(Err(ended("its check answered.")));
        }
        for (_, keep) in stream.keeps {
            let _ = keep
                .answer
                .send(Err(ended("it said which task folders it let go.")));
        }
        let mut on_it = self.streams.values();
        if !on_it.any(|other| other.connection == stream.connection) {
            self.connections.remove(&stream.connection);
            self.latest.retain(|_, latest| *latest != stream.connection);
        }
        if stream.updating {
            self.updating.remove(&worker_id);
        }
        if self.latest_of(&worker_id).is_none() {
            self.last_stream_ended(on, &worker_id);
        }
        // What it held is over: an update asked meanwhile is told on a stream of it waiting for work, where one is, now rather than
        // at its next stream or retry, which may never come.
        let freed = worker_id.clone();
        self.later(move |pool| pool.with(|state, on| state.dispatch(on, &freed)));
        let why = Refused::new(why);
        match stream.holding {
            Holding::Nothing => {}
            // A run it reconciled whose end it didn't record is the worker's still: its other streams, already said hello, are
            // offered it again in a while, as a new one would be.
            Holding::Reconciling(_) => self.offer_in(&worker_id, RECONCILE_AGAIN),
            Holding::Run(run) => self.let_go(on, &worker_id, *run, &why),
        }
    }

    /// What becomes of the run on a stream that ended.
    fn let_go(&mut self, on: &Shared, worker_id: &str, mut run: super::state::Run, why: &Refused) {
        let run_id = run.assignment.run_id.clone();
        run.sending.cancel();
        run.stopping.cancel();
        run.close_tools();
        run.files.close(why);
        if let Some(answer) = run.snapshot.take().and_then(|snapshot| snapshot.answer) {
            let _ = answer.send(Err(why.clone()));
        }
        for (_, push) in run.pushes.drain() {
            let _ = push.send(Err(why.clone()));
        }
        // Kept by its worker, its helpers at work in it: held here for the worker's next stream to take up again, nothing of it ended
        // but what was of this stream. One stopping, or not yet the workspace's, ends as any run does.
        if run.phase != Phase::Stopping
            && let Some(kept) = self.kept.get_mut(&run_id)
        {
            kept.stream = None;
            // One lost again before its worker took it up still has what works in it here.
            kept.commands.extend(run.detach_commands(why));
            return;
        }
        run.close_commands(why);
        if self.kept.contains_key(&run_id) {
            self.lose_kept(&run_id, why);
        } else if run.resumed && run.phase == Phase::Starting {
            self.lose(on, worker_id, &run_id);
        }
        if let Some(ready) = run.ready.take() {
            let _ = ready.send(Err(why.clone()));
        }
        run.exit.settle(Err(why.clone()));
    }

    fn last_stream_ended(&mut self, on: &Shared, worker_id: &str) {
        let stays = CancellationToken::new();
        if let Some(before) = self.leaving.insert(worker_id.to_owned(), stays.clone()) {
            before.cancel();
        }
        let (worker_id, wait) = (worker_id.to_owned(), on.leaves_after);
        self.later(move |pool| {
            let own = pool.clone();
            pool.fork("waiting for a worker to come back", async move {
                tokio::select! {
                    biased;
                    () = stays.cancelled() => return,
                    () = tokio::time::sleep(wait) => {}
                }
                own.with(|state, on| {
                    if !stays.is_cancelled() {
                        state.leaving.remove(&worker_id);
                        state.tell_connected(on, &worker_id, false);
                    }
                });
            });
        });
    }

    fn tell_connected(&mut self, on: &Shared, worker_id: &str, connected: bool) {
        let (ledger, connects) = (on.ledger.clone(), on.connects.clone());
        let worker_id = worker_id.to_owned();
        self.later(move |_| {
            let seen = match connected {
                true => ledger.connected(&worker_id),
                false => ledger.left(&worker_id),
            };
            // What it keeps of when a worker was seen never cuts a worker's connection off.
            if let Err(error) = seen {
                tracing::debug!(%error, "When a worker was seen couldn't be kept");
            }
            if let Some(connects) = connects {
                connects(&worker_id, connected);
            }
        });
    }

    /// A worker's first stream said hello: whether it connected now, rather than came back a moment after its last ended.
    pub(crate) fn first_stream(&mut self, on: &Shared, worker_id: &str) -> bool {
        if let Some(leaving) = self.leaving.remove(worker_id) {
            leaving.cancel();
            return false;
        }
        self.tell_connected(on, worker_id, true);
        true
    }

    fn offer_in(&mut self, worker_id: &str, wait: Duration) {
        let worker_id = worker_id.to_owned();
        self.later(move |pool| {
            pool.in_a_while("offering a worker its runs again", wait, move |pool| {
                pool.with(|state, on| state.offer_again(on, &worker_id));
            });
        });
    }

    /// As [`Self::offer_owed`], off any frame: a ledger that couldn't say is asked again in a while.
    fn offer_again(&mut self, on: &Shared, worker_id: &str) {
        if self.offer_owed(on, worker_id).is_err() {
            self.offer_in(worker_id, RECONCILE_AGAIN);
        }
    }

    /// Gives what a worker may still be at, and no stream of it holds, to its streams waiting for work: a run it kept going and the
    /// workspace wants, taken up; any other, reconciled. One it kept waits while nothing here takes kept runs yet.
    pub(crate) fn offer_owed(&mut self, on: &Shared, worker_id: &str) -> Result<(), Failure> {
        let kept = on.kept();
        if kept.is_none() && on.takes_kept_runs {
            return Ok(());
        }
        let outstanding = on.ledger.outstanding(worker_id).map_err(|error| {
            let status = failed(&error, LEDGER_BUSY);
            Failure::new(status.code(), status.message())
        })?;
        let held = self.streams_of(worker_id);
        let held: HashSet<String> = held
            .filter_map(|(_, one)| one.holds().map(str::to_owned))
            .collect();
        for owed in outstanding {
            if held.contains(&owed.run_id) {
                continue;
            }
            let Some(waiting) = self.free_of(worker_id) else {
                return Ok(());
            };
            self.offer(on, kept.as_ref(), worker_id, waiting, owed);
        }
        Ok(())
    }

    fn offer(
        &mut self,
        on: &Shared,
        kept: Option<&Arc<dyn KeepsRuns>>,
        worker_id: &str,
        waiting: u64,
        owed: Assignment,
    ) {
        let bring = |run_id: &str| kept.and_then(|kept| kept.bring_back(worker_id, run_id));
        if self.unheld.remove(&owed.run_id) {
            let home = bring(&owed.run_id);
            return self.reconcile(waiting, owed, home);
        }
        let (named, keeps_more) = match self.kept_by.get(worker_id) {
            Some((named, more)) => (named.contains(&owed.run_id), *more),
            None => (false, false),
        };
        // From version 2 a worker's runs are its own, and its hello names those it kept as it said it: one its stream let go of just
        // after isn't named, and may be kept all the same. Each is asked for as one named is, and the worker says whether it has it;
        // only an older worker's hello is the last word on what it kept.
        let speaks = self
            .streams
            .get(&waiting)
            .map_or(0, |stream| stream.version);
        let is_asked = named || speaks >= 2;
        // One the workspace kept through its last stream ending, its helpers with it: taken up again as it was, where the worker still
        // keeps it; lost where it came back without it.
        let is_held = |one: &super::state::Kept| one.worker_id == worker_id && one.stream.is_none();
        if self.kept.get(&owed.run_id).is_some_and(is_held) {
            if is_asked {
                self.reattach(waiting, &owed.run_id);
            } else if !keeps_more {
                self.lose_kept(&owed.run_id, &Refused::new(KEPT_RUN_GONE));
                let home = bring(&owed.run_id);
                self.lose(on, worker_id, &owed.run_id);
                self.reconcile(waiting, owed, home);
            }
            return;
        }
        let mut is_lost = false;
        // With nothing here to take it up, one not named is reconciled.
        if named || (is_asked && kept.is_some()) {
            match kept.map(|kept| kept.wants(worker_id, &owed)) {
                None | Some(Wants::Wait) => return,
                Some(Wants::TakesUp {
                    tool_port,
                    repositories,
                }) => return self.take_up(waiting, owed, tool_port, repositories),
                Some(Wants::Nothing) => {}
            }
        } else {
            // It keeps more than it named: one it didn't may be kept, for a later hello to name.
            if keeps_more {
                return;
            }
            // Not before the workspace can say what its copy lacks of it, where it kept anything of it: then said, as it stops.
            if kept.is_some_and(|kept| kept.wants(worker_id, &owed) == Wants::Wait) {
                return;
            }
            is_lost = true;
        }
        // What its folder there holds since the workspace's last checkpoint comes back before it goes, where the workspace kept that.
        let home = bring(&owed.run_id);
        if is_lost {
            self.lose(on, worker_id, &owed.run_id);
        }
        self.reconcile(waiting, owed, home);
    }

    fn reconcile(&mut self, id: u64, owed: Assignment, home: Option<Home>) {
        if let Some(stream) = self.streams.get_mut(&id) {
            stream.holding = Holding::Reconciling(owed);
            stream.home = Some(home);
            // Its own task asks, once it knows what for: its worker waits meanwhile.
            stream.changed.notify_one();
        }
    }

    /// Notes what a send carried into a worker's copy of a project's history: the next send to it leaves that out.
    pub(crate) fn note_sent(&mut self, worker_id: &str, project_id: &str, commits: Vec<String>) {
        let key = (worker_id.to_owned(), project_id.to_owned());
        let before = self.sent.remove(&key).unwrap_or_default();
        let all = once(commits.into_iter().chain(before), MOST_SENT);
        self.sent.insert(key, all);
    }
}

impl super::state::Run {
    pub(crate) fn close_tools(&mut self) {
        for tunnel in self.tunnels.drain(..) {
            tunnel.cancel();
        }
    }
}

impl From<LedgerError> for Failure {
    fn from(error: LedgerError) -> Self {
        let status = failed(&error, "The worker sent an invalid agent frame.");
        Self::new(status.code(), status.message())
    }
}
