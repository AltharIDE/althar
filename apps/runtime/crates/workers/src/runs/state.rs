//! What the pool knows, under its one lock: each worker's streams and connection, the run each stream holds, the runs kept while
//! no stream has them, and the updates asked for. Each thing done to it is whole before the lock is let go of; what must go on
//! outside it (`State::after`) runs once it is.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use tokio::sync::{Mutex as Turns, Notify, mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tonic::Code;

use crate::ledger::Run as Assignment;
use crate::protocol::wire::{self, agent_home_frame};
use crate::runs::commands::Command;
use crate::runs::files::Files;
use crate::runs::outbox::Outbox;
use crate::runs::pool::{Home, Pool, RepositoryAccess};
use crate::runs::process::{Exit, Patch, Process};
use crate::runs::said::{Capacity, Said};
use crate::runs::settled::{Refused, Settled};
use crate::runs::updates::Update;

/// How long what a worker said of its capacity holds: its heartbeats say it again every four seconds.
const CAPACITY_FRESH: Duration = Duration::from_secs(10);

/// What a stream ends for as its worker, or the workspace, does wrong by it: how gRPC says it.
#[derive(Clone, Debug)]
pub(crate) struct Failure {
    pub code: Code,
    pub message: String,
}

impl Failure {
    pub(crate) fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(Code::InvalidArgument, message)
    }

    pub(crate) fn denied(message: impl Into<String>) -> Self {
        Self::new(Code::PermissionDenied, message)
    }

    pub(crate) fn out_of_turn(message: impl Into<String>) -> Self {
        Self::new(Code::FailedPrecondition, message)
    }
}

/// When a stream is given up unless something comes first, and what it is said to end for.
pub(crate) type Deadline = (Instant, &'static str);

/// A worker's connection to its workspace, as its streams name it: one heartbeat, on whichever of them waits for work, keeps all
/// of them, and once it goes quiet they all end. Its runs don't: they are its worker's, taken up again as it connects again. A
/// worker of version 1 has one a stream.
pub(crate) struct Connection {
    pub name: String,
    /// How long it goes without a heartbeat before its streams end.
    pub quiet: Duration,
    pub heard: Instant,
    pub said: Said,
    pub capacity: Option<Capacity>,
    /// An older worker's account is held by a run of its own.
    pub account_reserved: bool,
    pub sampled: Instant,
}

impl Connection {
    pub(crate) fn sample(&mut self, capacity: Option<&wire::AgentWorkerCapacity>) {
        self.capacity = capacity.and_then(Capacity::of);
        self.account_reserved = capacity.is_some_and(|capacity| capacity.account_reserved);
        self.sampled = Instant::now();
    }

    fn is_fresh(&self) -> bool {
        self.sampled.elapsed() <= CAPACITY_FRESH
    }

    pub(crate) fn capacity_now(&self) -> Option<Capacity> {
        self.capacity.clone().filter(|_| self.is_fresh())
    }
}

/// What a stream is at.
pub(crate) enum Holding {
    /// It waits for work.
    Nothing,
    Run(Box<Run>),
    /// A run its worker may still be at: stopped, what the workspace asks of its folder sent back, and its end said.
    Reconciling(Assignment),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Starting,
    Running,
    Stopping,
}

/// What a worker's answer to the folders it was told to keep says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LetGo {
    pub dropped: Vec<TaskFolder>,
    pub torn: Vec<Torn>,
}

/// A task folder a worker keeps, by its project and the task's folder (its first repository's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskFolder {
    pub project_id: String,
    pub folder_id: String,
}

/// How a task folder's teardown went in one repository on its worker, as it let the folder go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TornRepository {
    /// The repository's folder: the task's own for one of one repository, or one of a set's.
    pub folder_id: String,
    pub code: u32,
    pub timed_out: bool,
    /// The end of what it printed.
    pub printed: String,
}

/// A task folder its worker tore down as it let it go, and how, by repository: it went whatever that says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Torn {
    pub folder: TaskFolder,
    pub repositories: Vec<TornRepository>,
}

/// A keep told on a stream, with the projects it named: what it let go is only ever of them.
pub(crate) struct Keep {
    pub answer: oneshot::Sender<Result<LetGo, Refused>>,
    pub project_ids: HashSet<String>,
}

/// A worker's stream (`RunAgent`), once it said hello.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a thing its release does"
)]
pub(crate) struct Stream {
    pub worker_id: String,
    pub connection: u64,
    /// The protocol version it speaks: from 2, its runs are its worker's, and outlast it.
    pub version: u32,
    /// It fetches a task's repository from its code host itself and answers repository checks.
    pub fetches: bool,
    /// It keeps each task's folder for the task.
    pub keeps_folders: bool,
    /// It tears a task's folder down before it lets it go: only it is sent a teardown.
    pub tears_down: bool,
    /// Its worker runs tasks side by side, a stream each.
    pub side_by_side: bool,
    /// It sends what a reconcile asks of its run's folder: one that doesn't is asked for nothing.
    pub brings_home: bool,
    /// It accepts a run before what it needs is sent.
    pub reserves: bool,
    pub keeps_history: bool,
    /// The commits it holds of each project's history.
    pub histories: HashMap<String, Vec<String>>,
    pub capabilities: Vec<wire::AgentWorkerCapability>,
    pub out: Outbox,
    /// Over with it, for what waits on it.
    pub over: CancellationToken,
    /// Told as something of it changed that its task waits by: a deadline, or what it holds.
    pub changed: Arc<Notify>,
    pub holding: Holding,
    /// What of the run it reconciles comes back, for its own task to find out and ask for.
    pub home: Option<Option<Home>>,
    /// Asked to update on this stream, and not yet said how it went.
    pub updating: bool,
    pub sequence: u32,
    /// Its worker's checks of repositories asked on this stream, by id, until it answers.
    pub checks: HashMap<String, oneshot::Sender<Result<RepositoryAccess, Refused>>>,
    pub keeps: HashMap<String, Keep>,
}

impl Stream {
    /// It waits for work.
    pub(crate) fn is_idle(&self) -> bool {
        matches!(self.holding, Holding::Nothing)
    }

    /// The run it serves, reconciles or takes up now.
    pub(crate) fn holds(&self) -> Option<&str> {
        match &self.holding {
            Holding::Nothing => None,
            Holding::Run(run) => Some(&run.assignment.run_id),
            Holding::Reconciling(run) => Some(&run.run_id),
        }
    }

    pub(crate) fn run(&self) -> Option<&Run> {
        match &self.holding {
            Holding::Run(run) => Some(run),
            _ => None,
        }
    }

    pub(crate) fn run_mut(&mut self) -> Option<&mut Run> {
        match &mut self.holding {
            Holding::Run(run) => Some(run),
            _ => None,
        }
    }

    /// What it offers a run of this placement: its agent's, or, for a folder with no agent of its own, any agent's for the project
    /// that opens one.
    pub(crate) fn offers(
        &self,
        project_id: &str,
        provider_id: &str,
    ) -> impl Iterator<Item = &wire::AgentWorkerCapability> {
        let its = move |one: &&wire::AgentWorkerCapability| {
            covers(one, project_id)
                && match provider_id {
                    "" => one.folder_runs,
                    _ => one.provider_id == provider_id,
                }
        };
        self.capabilities.iter().filter(its)
    }
}

pub(crate) fn covers(capability: &wire::AgentWorkerCapability, project_id: &str) -> bool {
    capability.project_id == project_id || capability.project_id == super::said::ANY_PROJECT
}

/// A checkpoint asked of a run's folder, until its worker has sent it.
pub(crate) struct Snapshot {
    pub base_head: String,
    pub base_tree: String,
    pub folder_id: String,
    pub index: bool,
    /// It named commits it holds: the worker sends none where the workspace holds its head already.
    pub holds: bool,
    pub answer: Option<oneshot::Sender<Result<Patch, Refused>>>,
    pub until: Instant,
    /// Its worker said what is to come.
    pub is_arriving: bool,
}

/// A run on a stream.
pub(crate) struct Run {
    pub assignment: Assignment,
    pub capability: wire::AgentWorkerCapability,
    pub phase: Phase,
    /// Who waits for it to be ready; none once told.
    pub ready: Option<oneshot::Sender<Result<Process, Refused>>>,
    pub exit: Settled<Exit>,
    /// What its own agent prints: none reads it for a folder with no agent of its own.
    pub output: mpsc::Sender<Bytes>,
    pub printed: Option<mpsc::Receiver<Bytes>>,
    /// Its start or its stop, unless its worker says so first.
    pub deadline: Option<Deadline>,
    pub tool_port: Option<u16>,
    pub needs_setup: bool,
    pub needs_skills: bool,
    pub setup_repositories: HashSet<String>,
    pub repositories: HashSet<String>,
    /// Opened as its task's own folder on a worker that keeps them: it may say it was kept, and pushes the task's branch.
    pub task_folder: bool,
    /// A kept run taken up on this stream: it is ready once the worker says it resumed it.
    pub resumed: bool,
    /// The helpers a worker of version 2 said it took up so far, a frame at a time, before the last of its answer.
    pub took_up: Vec<wire::AgentHelperResumed>,
    /// Its worker keeps it through a dropped connection, its helpers at work in it too.
    pub keeps: bool,
    /// Its commands and terminals too, as a worker of version 2 does.
    pub keeps_all: bool,
    /// What its send carried into the worker's copy of the project's history, once it is ready there.
    pub sent: Vec<String>,
    /// The tool connections open for it, each cut with it.
    pub tunnels: Vec<CancellationToken>,
    /// Told once the worker accepted it, for what it needs to be sent.
    pub accept: Option<oneshot::Sender<()>>,
    /// Over as it is ready or stops: what is being sent it goes no further.
    pub sending: CancellationToken,
    /// Over as it stops: its stream's task waits no more for what reads its output.
    pub stopping: CancellationToken,
    pub snapshot: Option<Snapshot>,
    pub commands: HashMap<String, Command>,
    pub files: Files,
    /// Its pushes of the task's branch under way, by id, until the worker says how each went.
    pub pushes: HashMap<String, oneshot::Sender<Result<(), Refused>>>,
    /// One selected helper's copy or skills go at a time.
    pub uploads: Arc<Turns<()>>,
}

/// A task's folder its worker keeps through a dropped connection, with what works in it, as the workspace holds it across its
/// streams.
pub(crate) struct Kept {
    pub worker_id: String,
    pub assignment: Assignment,
    pub tool_port: Option<u16>,
    pub repositories: HashSet<String>,
    pub exit: Settled<Exit>,
    /// The stream that has it now; none while its worker is away.
    pub stream: Option<u64>,
    /// What works in it, while no stream has it.
    pub commands: HashMap<String, Command>,
}

/// Something to go on with once the lock is let go of.
pub(crate) type After = Box<dyn FnOnce(&Pool) + Send>;

#[derive(Default)]
pub(crate) struct State {
    /// Every stream that said hello, the latest last.
    pub streams: BTreeMap<u64, Stream>,
    pub next: u64,
    pub connections: HashMap<u64, Connection>,
    /// Each worker's latest connection of version 2: one older than it is over.
    pub latest: HashMap<String, u64>,
    pub wanted_agents: Vec<String>,
    /// The programs the workspace's MCP servers start, the latest asked for first.
    pub wanted_programs: Vec<String>,
    /// The workspace's names for its workers at Althar's relay, in order.
    pub relay_names: Vec<String>,
    /// The workers refused for the protocol they speak, by which of the two to update.
    pub refused: HashMap<String, Behind>,
    /// Workers told to update and not yet said how that went: nothing starts on any of their streams meanwhile.
    pub updating: HashSet<String>,
    pub updates: HashMap<String, Update>,
    /// Updates the person said to make anyway: told at once, whatever runs there.
    pub anyway: HashSet<String>,
    /// Told as a worker's stream begins to wait for work.
    pub wakes: HashMap<String, Arc<Notify>>,
    /// The commits each worker took into its copy of each project's history since its streams last said so.
    pub sent: HashMap<(String, String), Vec<String>>,
    /// The runs each worker kept going, as its latest stream said them, and whether it keeps more than it said.
    pub kept_by: HashMap<String, (HashSet<String>, bool)>,
    pub kept: HashMap<String, Kept>,
    /// Runs a worker of version 2 was asked to take up and no longer holds, though it keeps their folder: reconciled next.
    pub unheld: HashSet<String>,
    /// Workers whose last stream ended, each until it is said gone.
    pub leaving: HashMap<String, CancellationToken>,
    pub after: Vec<After>,
}

/// Which of a worker and its workspace is to be updated, where the protocols they speak are too far apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behind {
    Worker,
    Workspace,
}

impl State {
    pub(crate) fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    pub(crate) fn streams_of<'a>(
        &'a self,
        worker_id: &'a str,
    ) -> impl DoubleEndedIterator<Item = (u64, &'a Stream)> {
        let all = self.streams.iter().map(|(id, stream)| (*id, stream));
        all.filter(move |(_, stream)| stream.worker_id == worker_id)
    }

    /// The stream that said last what its worker is: each says the same, the latest most recently.
    pub(crate) fn latest_of(&self, worker_id: &str) -> Option<&Stream> {
        let mut latest = self.streams.values().rev();
        latest.find(|stream| stream.worker_id == worker_id)
    }

    pub(crate) fn said_of(&self, stream: &Stream) -> &Said {
        static NOTHING: std::sync::LazyLock<Said> = std::sync::LazyLock::new(Said::default);
        // Each stream's connection lasts as long as it.
        let connection = self.connections.get(&stream.connection);
        connection.map_or(&NOTHING, |connection| &connection.said)
    }

    pub(crate) fn latest_said(&self, worker_id: &str) -> Option<&Said> {
        self.latest_of(worker_id).map(|stream| self.said_of(stream))
    }

    pub(crate) fn holds_any(&self, worker_id: &str) -> bool {
        self.streams_of(worker_id)
            .any(|(_, one)| one.holds().is_some())
    }

    /// Whether a stream waits for work, its worker told no update.
    pub(crate) fn is_free(&self, stream: &Stream) -> bool {
        stream.is_idle() && !self.updating.contains(&stream.worker_id)
    }

    pub(crate) fn free_of(&self, worker_id: &str) -> Option<u64> {
        let mut streams = self.streams_of(worker_id);
        let found = streams.find(|(_, one)| self.is_free(one));
        found.map(|(id, _)| id)
    }

    /// Whether a stream takes no task now: on an older release, one runs there; or its worker is updating.
    pub(crate) fn is_busy(&self, stream: &Stream) -> bool {
        let reserved = || {
            let connection = self.connections.get(&stream.connection);
            connection.is_some_and(|one| one.account_reserved && one.is_fresh())
        };
        !self.is_free(stream) || (!stream.side_by_side && reserved())
    }

    /// Says a frame on a stream; one that isn't being read ends.
    pub(crate) fn say(&mut self, id: u64, payload: agent_home_frame::Payload) {
        let Some(stream) = self.streams.get(&id) else {
            return;
        };
        if stream.out.say(payload) {
            stream.changed.notify_one();
        } else {
            let why = "The worker is not reading its messages.";
            self.after.push(Box::new(move |pool| {
                pool.fail(id, &Failure::new(Code::ResourceExhausted, why));
            }));
        }
    }

    /// Goes on with something once the lock is let go of.
    pub(crate) fn later(&mut self, after: impl FnOnce(&Pool) + Send + 'static) {
        self.after.push(Box::new(after));
    }

    /// Tells whoever waits for a worker's stream that one may be free.
    pub(crate) fn wake(&self, worker_id: &str) {
        if let Some(wake) = self.wakes.get(worker_id) {
            wake.notify_waiters();
        }
    }
}
