//! Opening a task's folder on a worker: what the task's repositories hold sent there, its setup run, and the run's own agent started,
//! or none; and taking up again one its worker kept (`start`, `resume` and `reattach`,
//! packages/worker-protocol/src/agentRuns/agentRuns.ts).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use prost::Message;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::is_protocol_id;
use crate::ledger::Run as Assignment;
use crate::protocol::wire::{self, agent_home_frame};
use crate::runs::checkout::{
    Checkout, MOST_SET, Repository, fetch_time, is_whole_set, send_limit, size_words, transfer_time,
};
use crate::runs::commands::{MOST_CHUNK, described, named};
use crate::runs::files::Files;
use crate::runs::outbox::Outbox;
use crate::runs::pool::{Pool, Shared};
use crate::runs::process::{Process, SkillFile, skill_bundle};
use crate::runs::said::{Tool, unready};
use crate::runs::settled::{Refused, Settled};
use crate::runs::state::{Failure, Holding, Phase, Run, State, Stream};

const STARTS_WITHIN: Duration = Duration::from_secs(30);
const CHECKED_OUT_WITHIN: Duration = Duration::from_mins(3);
const SET_UP_WITHIN: Duration = Duration::from_secs(10 * 60 + 30);
/// How long a start waits for a worker that runs tasks side by side to open its next waiting stream.
const NEXT_STREAM: Duration = Duration::from_secs(10);
const MOST_SETUP: usize = 128 * 1024;
/// How many of its own agent's frames wait to be read: 64 KiB of them.
const PRINTED: usize = 32;
/// The most helpers a frame of a resume names; the rest follow in more.
const RESUME_PAGE: usize = 64;
const LATE: &str = "The worker did not start the agent in time.";
const LATE_KEPT: &str = "The worker did not take up its kept run in time.";

/// Where a run is to start: its project, its agent (none, empty, for a task's folder opened with no agent of its own), and its
/// task's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub project_id: String,
    pub provider_id: String,
    pub folder_id: String,
}

/// Commands run in a folder, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Steps {
    pub directory: String,
    pub commands: Vec<String>,
}

/// What runs in a task's folder: in its one repository, or in each of a set's by its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Work {
    One(Steps),
    Each(Vec<(String, Steps)>),
}

/// A task folder's setup, with what the worker installs into its own folder first, without root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub work: Work,
    pub tools: Vec<Tool>,
}

/// What a run opens with.
#[derive(Clone, Debug, Default)]
pub struct Opens {
    /// It goes only to a slot whose own check found its agents' sandbox starts and this agent started there.
    pub needs_ready: bool,
    pub checkout: Option<Checkout>,
    pub tool_port: Option<u16>,
    pub setup: Option<Setup>,
    pub repositories: Option<Vec<Repository>>,
    pub skills: Option<Vec<SkillFile>>,
    /// Kept going on the worker, with its folder, through its workspace's stream ending: only for a folder opened with no agent of
    /// its own. A worker of version 2 keeps every run so, and runs no other.
    pub keep: bool,
    /// Opened as its task's own folder, on a worker that keeps one: the one it has of the task, brought to the send in place, its
    /// setup not run again; made only where it has none.
    pub task_folder: bool,
    /// What undoes what its setup started outside a task's folder: kept by a worker that keeps the folder, and run just before it
    /// goes.
    pub teardown: Option<Work>,
}

fn setups(each: Vec<(String, Steps)>) -> Vec<wire::AgentRepositorySetup> {
    let each = each.into_iter();
    let each = each.map(|(folder_id, steps)| wire::AgentRepositorySetup {
        workspace_id: folder_id,
        directory: steps.directory,
        commands: steps.commands,
    });
    each.collect()
}

fn setup_plan(setup: Setup) -> Vec<u8> {
    let tools = setup.tools.into_iter().map(|tool| wire::AgentWorkerTool {
        name: tool.name,
        version: tool.version,
    });
    let mut plan = wire::AgentWorkspaceSetup {
        tools: tools.collect(),
        ..Default::default()
    };
    match setup.work {
        Work::One(steps) => (plan.directory, plan.commands) = (steps.directory, steps.commands),
        Work::Each(each) => plan.repositories = setups(each),
    }
    plan.encode_to_vec()
}

fn teardown_plan(teardown: Work) -> wire::AgentWorkspaceTeardown {
    match teardown {
        Work::One(steps) => wire::AgentWorkspaceTeardown {
            directory: steps.directory,
            commands: steps.commands,
            repositories: Vec::new(),
        },
        Work::Each(each) => wire::AgentWorkspaceTeardown {
            repositories: setups(each),
            ..Default::default()
        },
    }
}

/// Whether what runs in each repository is of the set's, each once.
fn is_of_set(work: Option<&Work>, repositories: &[Repository], may_be_none: bool) -> bool {
    let Some(Work::Each(each)) = work else {
        return true;
    };
    let folders: HashSet<_> = each.iter().map(|(folder_id, _)| folder_id).collect();
    let is_there = |id: &&String| repositories.iter().any(|one| one.folder_id == **id);
    folders.len() == each.len() && (may_be_none || !each.is_empty()) && folders.iter().all(is_there)
}

/// Sends a checkout's bytes, a frame at a time: none where its stream went, or they aren't as many as was said.
pub(crate) async fn sent(
    out: &Outbox,
    checkout: &Checkout,
    frame: impl Fn(&[u8]) -> agent_home_frame::Payload,
) -> Option<()> {
    let mut left = checkout.size;
    let mut contents = (checkout.contents)();
    while let Some(bytes) = contents.next().await {
        for data in bytes.ok()?.chunks(MOST_CHUNK) {
            left = left.checked_sub(data.len() as u64)?;
            out.say_in(out.turn().await?, frame(data));
        }
    }
    (left == 0).then_some(())
}

/// What a run needs sent before it starts, in order.
struct Sends {
    run_id: String,
    plan: Option<Vec<u8>>,
    skills: Option<Vec<u8>>,
    checkouts: Vec<Checkout>,
    accepted: Option<oneshot::Receiver<()>>,
    over: CancellationToken,
    out: Outbox,
    stream: u64,
}

/// Stops a run whose start nobody waits for any more.
struct Awaited<'a> {
    pool: &'a Pool,
    stream: u64,
    run_id: &'a str,
    is_over: bool,
}

impl Drop for Awaited<'_> {
    fn drop(&mut self) {
        if self.is_over {
            return;
        }
        self.pool.with(|state, _| {
            let stream = state.streams.get(&self.stream);
            if stream.and_then(Stream::holds) == Some(self.run_id) {
                state.stop(self.stream);
            }
        });
    }
}

impl Pool {
    /// Opens a task's folder on a worker, once it says it is ready. Let go of before then, it is stopped.
    pub async fn start(
        &self,
        worker_id: &str,
        placement: &Placement,
        opens: Opens,
    ) -> Result<Process, Refused> {
        self.with(|state, on| state.may_start(on, worker_id, placement, &opens))?;
        // A worker that runs tasks side by side opens a stream beside each at work: one taken just now, the next.
        let until = Instant::now() + NEXT_STREAM;
        let mut opens = Some(opens);
        let (id, run_id, ready) = loop {
            let id = self.waiting_stream(worker_id, until).await?;
            let begun = self.with(|state, on| {
                let stream = state.streams.get(&id);
                let is_taken = stream.is_none_or(|one| {
                    one.side_by_side && !one.is_idle() && !state.updating.contains(worker_id)
                });
                // Taken by another start as both waited: the next one.
                if is_taken {
                    return None;
                }
                let opens = opens.take()?;
                Some(state.begin(on, id, placement, opens))
            });
            if let Some(begun) = begun {
                break begun?;
            }
        };
        let mut awaited = Awaited {
            pool: self,
            stream: id,
            run_id: &run_id,
            is_over: false,
        };
        let ready = ready.await;
        awaited.is_over = true;
        ready.unwrap_or_else(|_| Err(Refused::new("The worker connection is closed.")))
    }

    /// A stream of the worker waiting for work: the one there now, or, on a worker that opens one beside each at work, its next.
    async fn waiting_stream(&self, worker_id: &str, until: Instant) -> Result<u64, Refused> {
        loop {
            // Heard from before the streams are looked at, so none that comes between is missed.
            let wake =
                self.with(|state, _| state.wakes.entry(worker_id.to_owned()).or_default().clone());
            let woken = wake.notified();
            let mut woken = std::pin::pin!(woken);
            woken.as_mut().enable();
            let found = self.with(|state, _| {
                if let Some(free) = state.free_of(worker_id) {
                    return Some(Ok(free));
                }
                let mut streams = state.streams_of(worker_id);
                let Some((first, _)) = streams.next() else {
                    return Some(Err(Refused::new("The worker connection is closed.")));
                };
                // An older release has one stream: its start says it's busy.
                let is_side_by_side = state.streams_of(worker_id).all(|(_, one)| one.side_by_side);
                (!is_side_by_side || state.updating.contains(worker_id)).then_some(Ok(first))
            });
            if let Some(found) = found {
                return found;
            }
            if tokio::time::timeout_at(until, woken).await.is_err() {
                let why = "The worker didn’t open its next stream in time.";
                return Err(Refused::new(why));
            }
        }
    }

    async fn send_what_it_needs(&self, sends: Sends) {
        let stream = sends.stream;
        let over = sends.over.clone();
        let sent = tokio::select! {
            biased;
            () = over.cancelled() => return,
            sent = sends.all() => sent,
        };
        if sent.is_none() {
            let why = "Could not send the project folder to the worker.";
            self.fail(stream, &Failure::new(tonic::Code::Unavailable, why));
        }
    }
}

impl Sends {
    async fn all(self) -> Option<()> {
        use agent_home_frame::Payload;
        if let Some(accepted) = self.accepted {
            accepted.await.ok()?;
        }
        let bytes = |data: &[u8]| wire::AgentRunBytes {
            run_id: self.run_id.clone(),
            data: data.to_vec(),
        };
        for data in self.plan.iter().flat_map(|plan| plan.chunks(MOST_CHUNK)) {
            let turn = self.out.turn().await?;
            self.out.say_in(turn, Payload::SetupChunk(bytes(data)));
        }
        for data in self
            .skills
            .iter()
            .flat_map(|skills| skills.chunks(MOST_CHUNK))
        {
            let turn = self.out.turn().await?;
            self.out.say_in(turn, Payload::SkillsChunk(bytes(data)));
        }
        for checkout in &self.checkouts {
            sent(&self.out, checkout, |data| Payload::Checkout(bytes(data))).await?;
        }
        Some(())
    }
}

/// A run begun: on which stream, its id, and heard of once it is ready.
type Begun = (u64, String, oneshot::Receiver<Result<Process, Refused>>);

/// What a run on a stream is made of, beside what its worker offers it.
struct Made {
    assignment: Assignment,
    ready: Option<oneshot::Sender<Result<Process, Refused>>>,
    exit: Settled<super::process::Exit>,
    within: (Duration, &'static str),
    tool_port: Option<u16>,
    repositories: HashSet<String>,
    task_folder: bool,
    resumed: bool,
    /// Asked to be kept, on a worker of a release that keeps only those.
    keep: bool,
}

impl State {
    /// Whether a run may start on a worker as it is known now, before a stream of it is waited for.
    fn may_start(
        &self,
        on: &Shared,
        worker_id: &str,
        placement: &Placement,
        opens: &Opens,
    ) -> Result<(), Refused> {
        let refused = |why: &str| Err(Refused::new(why));
        let Placement {
            project_id,
            provider_id,
            folder_id,
        } = placement;
        let is_folder = provider_id.is_empty();
        if opens.tool_port == Some(0) {
            return refused("The worker needs a valid local tool server port.");
        }
        let known = self.latest_of(worker_id);
        let offers = known.map(|known| known.offers(project_id, provider_id).collect::<Vec<_>>());
        let offers = offers.unwrap_or_default();
        let permits = || on.ledger.permits(worker_id, project_id).unwrap_or(false);
        let Some(known) = known.filter(|_| !offers.is_empty() && permits()) else {
            return refused(if is_folder && known.is_some() && offers.is_empty() {
                "Update this worker to open a task’s folder there with no agent of its own."
            } else {
                "This agent isn’t available on the worker. See Settings › Computers."
            });
        };
        if !is_protocol_id(folder_id, "ws_") {
            return refused("The worker needs a valid folder ID.");
        }
        if opens.keep && !is_folder {
            return refused("Only a task’s folder is kept through the workspace’s absence.");
        }
        // From version 2 a run is a task's folder, and its agents run beside it, as helpers.
        if known.version >= 2 && !is_folder {
            return refused("This worker runs a task’s agents only as helpers in its folder.");
        }
        if opens.needs_ready
            && !is_folder
            && let Some(why) = unready(self.said_of(known).readiness.as_ref(), provider_id)
        {
            return Err(Refused::new(why));
        }
        let keeps = known.keeps_history;
        let is_whole = |one: &Checkout| one.is_whole(send_limit(keeps));
        if !opens.checkout.as_ref().is_none_or(is_whole) {
            return refused("The worker needs a valid, bounded Git bundle.");
        }
        let repositories = opens.repositories.as_deref().unwrap_or_default();
        let mut sends = opens
            .checkout
            .iter()
            .chain(repositories.iter().map(|one| &one.checkout));
        // Only a worker that says it fetches from the code host does: any other takes the whole send.
        if !known.fetches && sends.any(|one| one.remote.is_some()) {
            return refused(
                "Update this worker: it fetches a task’s code from its code host from its next release.",
            );
        }
        if opens.repositories.is_some() {
            let together: u64 = repositories.iter().map(|one| one.checkout.size).sum();
            // Each fits, but not all at once: an older worker takes a set only up to its own limit.
            if opens.checkout.is_none() && !keeps && together > MOST_SET {
                return Err(Refused::new(format!(
                    "The task’s repositories come to {} together; this worker takes at most {} at once on its release. Update the worker, or run this task on the workspace.",
                    size_words(together),
                    size_words(MOST_SET)
                )));
            }
            if opens.checkout.is_some() || !is_whole_set(repositories, folder_id, keeps) {
                return refused("The worker needs a valid, bounded set of Git repositories.");
            }
            if !offers.iter().any(|one| one.workspace_sets) {
                return refused("Update this worker to run a task with several repositories.");
            }
        }
        if opens.skills.is_some() && !offers.iter().any(|one| one.skill_files) {
            return refused("Update this worker to load the selected skills.");
        }
        if opens.setup.is_some() && !offers.iter().any(|one| one.workspace_setup) {
            return refused("Update this worker to run the project’s setup in its task checkout.");
        }
        Ok(())
    }

    /// Begins a run on a stream, recorded before anything of it is said there.
    #[allow(clippy::too_many_lines, reason = "each check in the order it is made")]
    fn begin(
        &mut self,
        on: &Shared,
        id: u64,
        placement: &Placement,
        opens: Opens,
    ) -> Result<Begun, Refused> {
        let closed = || Refused::new("The worker connection is closed.");
        let stream = self.streams.get(&id).ok_or_else(closed)?;
        let worker_id = stream.worker_id.clone();
        let (keeps_folders, tears_down) = (stream.keeps_folders, stream.tears_down);
        let (reserves, side_by_side) = (stream.reserves, stream.side_by_side);
        let out = stream.out.clone();
        if !stream.is_idle() {
            return Err(Refused::busy("The worker is already running an agent."));
        }
        // Told to update, it runs nothing until it says how that went: the task waits for it, as for a busy worker.
        if self.updating.contains(&worker_id) {
            let why = "The worker is updating. Its task starts once that’s done.";
            return Err(Refused::busy(why));
        }
        let unreadable = |_| Refused::busy(crate::exchange::LEDGER_BUSY);
        let folder_id = &placement.folder_id;
        // A returning task can need a fresh stream while another task keeps the update pending. Decided from the ledger before this
        // run begins, so a first start cannot admit itself.
        if self.awaits_update(&worker_id) {
            let ran = on
                .ledger
                .ran_here(&worker_id, folder_id)
                .map_err(unreadable)?;
            if !(side_by_side && ran) {
                let why =
                    "The worker updates before its next task. Its task starts once that’s done.";
                return Err(Refused::busy(why));
            }
        }
        let repositories = opens.repositories.unwrap_or_default();
        let is_set = !repositories.is_empty();
        let work = opens.setup.as_ref().map(|setup| &setup.work);
        if !is_of_set(work, &repositories, false) {
            let why = "The worker setup does not match its task repositories.";
            return Err(Refused::new(why));
        }
        if !is_of_set(opens.teardown.as_ref(), &repositories, true) {
            let why = "The worker teardown does not match its task repositories.";
            return Err(Refused::new(why));
        }
        let setup_repositories = match work {
            Some(Work::Each(each)) => each
                .iter()
                .map(|(folder_id, _)| folder_id.clone())
                .collect(),
            _ => HashSet::new(),
        };
        let plan = opens.setup.map(setup_plan);
        let is_setup = |plan: &Vec<u8>| (1..=MOST_SETUP).contains(&plan.len());
        if !plan.as_ref().is_none_or(is_setup) {
            let why = "The project setup is too large for the worker.";
            return Err(Refused::new(why));
        }
        let skills = opens
            .skills
            .map(|skills| skill_bundle(&skills))
            .transpose()?;
        let run_id = crate::new_id("war").map_err(|error| Refused::new(error.message))?;
        let assignment = Assignment {
            run_id: run_id.clone(),
            project_id: placement.project_id.clone(),
            provider_id: placement.provider_id.clone(),
            folder_id: folder_id.clone(),
        };
        if !on
            .ledger
            .begin(&worker_id, &assignment)
            .map_err(unreadable)?
        {
            // Its folder's earlier run there not ended yet, as the worker last said, or a command the worker runs alone: the start
            // waits for it as for a busy worker, and goes once it is over, rather than failing on its own predecessor and being
            // tried again into it. Neither, the worker isn't the project's.
            let earlier = on.ledger.outstanding(&worker_id).map_err(unreadable)?;
            if earlier.iter().any(|one| one.folder_id == *folder_id) {
                let why =
                    "An earlier run of this task there hasn’t ended yet. It starts once that has.";
                return Err(Refused::busy(why));
            }
            let permits = on.ledger.permits(&worker_id, &placement.project_id);
            if permits.map_err(unreadable)? {
                let why =
                    "The worker is running a command of its own. Its task starts once that’s done.";
                return Err(Refused::busy(why));
            }
            let why = "This worker isn’t set up for this project now.";
            return Err(Refused::new(why));
        }
        let sends: Vec<Checkout> = opens
            .checkout
            .iter()
            .chain(repositories.iter().map(|one| &one.checkout))
            .cloned()
            .collect();
        // A large send, such as a project's whole history the first time, has longer to arrive.
        let sending: u64 = sends.iter().map(|one| one.size).sum();
        let mut within = if sends.is_empty() && skills.is_none() {
            STARTS_WITHIN
        } else {
            CHECKED_OUT_WITHIN + transfer_time(sending) + fetch_time(&sends)
        };
        if plan.is_some() {
            within += SET_UP_WITHIN;
        }
        // Its task's own folder where the worker keeps them: an older one makes a folder for the run, as before.
        let task_folder = opens.task_folder && keeps_folders;
        let (ready, readied) = oneshot::channel();
        let mut run = self.run_of(
            id,
            Made {
                assignment,
                ready: Some(ready),
                exit: Settled::new(),
                within: (within, LATE),
                tool_port: opens.tool_port,
                repositories: repositories
                    .iter()
                    .map(|one| one.folder_id.clone())
                    .collect(),
                task_folder,
                resumed: false,
                keep: opens.keep,
            },
        );
        run.needs_setup = plan.is_some();
        run.needs_skills = skills.is_some();
        run.setup_repositories = setup_repositories;
        let carried = |one: &Checkout| [Some(one.head.clone()), one.basis.clone()];
        run.sent = sends.iter().flat_map(carried).flatten().collect();
        let accepted = reserves.then(|| {
            let (accept, accepted) = oneshot::channel();
            run.accept = Some(accept);
            accepted
        });
        let start = wire::AgentRunStart {
            run_id: run_id.clone(),
            project_id: placement.project_id.clone(),
            provider_id: placement.provider_id.clone(),
            workspace_id: folder_id.clone(),
            source: opens.checkout.as_ref().map(Checkout::source),
            tools: opens.tool_port.is_some(),
            setup: plan.as_deref().map(described),
            repositories: repositories
                .iter()
                .map(|one| wire::AgentWorkspaceRepository {
                    workspace_id: one.folder_id.clone(),
                    directory: one.directory.clone(),
                    source: Some(one.checkout.source()),
                })
                .collect(),
            skills: skills.as_deref().map(described),
            keep: opens.keep,
            task_folder,
            // Its teardown goes with its task's folder, to a worker that keeps one to run as the folder goes.
            teardown: opens
                .teardown
                .filter(|_| task_folder && tears_down)
                .map(teardown_plan),
        };
        debug_assert!(is_set || start.repositories.is_empty());
        let sends = Sends {
            run_id: run_id.clone(),
            plan,
            skills,
            checkouts: sends,
            accepted,
            over: run.sending.clone(),
            out,
            stream: id,
        };
        self.hold(id, run);
        self.say(id, agent_home_frame::Payload::Start(start));
        self.later(move |pool| {
            let own = pool.clone();
            pool.fork("sending a worker a task's folder", async move {
                own.send_what_it_needs(sends).await;
            });
        });
        Ok((id, run_id, readied))
    }

    fn hold(&mut self, id: u64, run: Run) {
        if let Some(stream) = self.streams.get_mut(&id) {
            stream.holding = Holding::Run(Box::new(run));
            stream.changed.notify_one();
        }
    }

    /// A run on a stream, its commands, files and tools as its worker's release offers them for its project.
    fn run_of(&self, id: u64, made: Made) -> Run {
        let stream = self.streams.get(&id);
        let version = stream.map_or(0, |stream| stream.version);
        let Assignment {
            project_id,
            provider_id,
            ..
        } = &made.assignment;
        let offered = stream.and_then(|stream| stream.offers(project_id, provider_id).next());
        let capability = offered.cloned().unwrap_or_default();
        let (output, printed) = mpsc::channel(PRINTED);
        let (within, late) = made.within;
        Run {
            // A folder kept through a dropped connection, helpers and all, where its worker keeps them: every run of a worker of
            // version 2, its commands and terminals too.
            keeps: version >= 2 || (made.keep && capability.kept_helpers),
            keeps_all: version >= 2,
            assignment: made.assignment,
            capability,
            phase: Phase::Starting,
            ready: made.ready,
            exit: made.exit,
            output,
            printed: Some(printed),
            deadline: Some((Instant::now() + within, late)),
            tool_port: made.tool_port,
            needs_setup: false,
            needs_skills: false,
            setup_repositories: HashSet::new(),
            repositories: made.repositories,
            task_folder: made.task_folder,
            resumed: made.resumed,
            took_up: Vec::new(),
            sent: Vec::new(),
            tunnels: Vec::new(),
            accept: None,
            sending: CancellationToken::new(),
            stopping: CancellationToken::new(),
            snapshot: None,
            commands: HashMap::new(),
            files: Files::default(),
            pushes: HashMap::new(),
            uploads: Arc::default(),
        }
    }

    /// Takes up on a stream a run its worker kept going, as the workspace wants it: ready once the worker says it resumed it.
    pub(crate) fn take_up(
        &mut self,
        id: u64,
        assignment: Assignment,
        tool_port: Option<u16>,
        repositories: Vec<String>,
    ) {
        let Some(stream) = self.streams.get(&id) else {
            return;
        };
        let (worker_id, task_folder) = (stream.worker_id.clone(), stream.keeps_folders);
        let (ready, readied) = oneshot::channel();
        let run = self.run_of(
            id,
            Made {
                assignment: assignment.clone(),
                ready: Some(ready),
                exit: Settled::new(),
                within: (STARTS_WITHIN, LATE_KEPT),
                tool_port,
                repositories: repositories.into_iter().collect(),
                // Taken up again, it may be its task's own folder: the worker says so where it isn't, as a push there asks.
                task_folder,
                resumed: true,
                keep: true,
            },
        );
        self.hold(id, run);
        let resume = wire::AgentRunResume {
            run_id: assignment.run_id.clone(),
            ..Default::default()
        };
        self.say(id, agent_home_frame::Payload::Resume(resume));
        self.later(move |pool| {
            let own = pool.clone();
            pool.fork("taking up a run a worker kept", async move {
                // Lost, as its stream ended or its worker no longer has it: said there.
                if let Ok(Ok(process)) = readied.await {
                    own.give_taken(&worker_id, &assignment, process);
                }
            });
        });
    }

    /// Takes up again on a stream a run the workspace kept through its last stream ending, helpers and all: each at work is named
    /// with what the workspace has of what it said, for the worker to say the rest. One lost again before the worker says so stays
    /// held.
    pub(crate) fn reattach(&mut self, id: u64, run_id: &str) {
        let task_folder = self.streams.get(&id).is_some_and(|one| one.keeps_folders);
        let Some(kept) = self.kept.get(run_id) else {
            return;
        };
        let helpers = named(kept.commands.iter());
        let made = Made {
            assignment: kept.assignment.clone(),
            ready: None,
            exit: kept.exit.clone(),
            within: (STARTS_WITHIN, LATE_KEPT),
            tool_port: kept.tool_port,
            repositories: kept.repositories.clone(),
            task_folder,
            resumed: true,
            keep: true,
        };
        let run = self.run_of(id, made);
        self.hold(id, run);
        // As many as a frame holds each, the last saying no more follow.
        let pages = helpers.chunks(RESUME_PAGE).count().max(1);
        let mut chunks = helpers.chunks(RESUME_PAGE);
        for page in 1..=pages {
            let resume = wire::AgentRunResume {
                run_id: run_id.to_owned(),
                helpers: chunks.next().unwrap_or_default().to_vec(),
                more: page < pages,
            };
            self.say(id, agent_home_frame::Payload::Resume(resume));
        }
    }
}

/// What a run's own agent prints, for the one process of it.
pub(crate) fn printed(run: &mut Run) -> Arc<Mutex<Option<mpsc::Receiver<bytes::Bytes>>>> {
    Arc::new(Mutex::new(run.printed.take()))
}
