//! What works in a task's folder on a worker beside the run itself (packages/worker-protocol/src/agentRuns/{agentManaged,
//! agentKept}.ts): the person's commands, the agents, its lead among them, and terminals. One in a run its worker keeps outlives
//! the stream it was started on: what it says is counted as it comes, for the worker to say again what came after once the run is
//! taken up again; what it is sent is kept a while, for the workspace to send again what the worker didn't take.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use ring::digest::{SHA256, digest};
use tokio::io::DuplexStream;
use tokio::sync::{Mutex as Turns, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::is_protocol_id;
use crate::protocol::wire::{self, AgentRunOutcome, agent_home_frame, agent_worker_frame};
use crate::runs::checkout::{Checkout, fetch_time, send_limit, transfer_time};
use crate::runs::outbox::Outbox;
use crate::runs::pool::{Pool, Shared};
use crate::runs::process::{AWAY, SkillFile, skill_bundle};
use crate::runs::said::is_shown;
use crate::runs::settled::{Refused, Settled};
use crate::runs::state::{Failure, Phase, Run, State, covers};

/// The most commands, helpers and terminals at once in a folder on a worker of an older release; a newer one runs as many as it
/// has room for.
pub const OLDER_WORKER_COMMANDS: usize = 8;
/// What of what the workspace sent one of a kept run it keeps after sending it, for a worker whose stream lost the last of it.
const RESENDABLE: u64 = 8 * 1024 * 1024;
/// The most one frame carries.
pub(crate) const MOST_CHUNK: usize = 2_048;
/// The largest a terminal's side may be, in characters, as the worker keeps it.
const MOST_SIDE: u32 = 4_096;
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);
const UPLOADS_WITHIN: Duration = Duration::from_mins(3);
const UNCONFIRMED: &str = "The worker did not confirm the managed command in time.";
/// Why one of a kept run ended as the run was taken up again: its worker no longer had it, or not what it said since.
pub const HELPER_GONE: &str =
    "The worker came back without this agent, or without what it said while it was away.";

/// Hears what one says, as it comes. Called while the pool works: it hands the bytes on and does nothing else.
pub type Hears = Arc<dyn Fn(&[u8]) + Send + Sync>;
/// Hears what runs in front of a terminal's shell, by name, each time it changes; as [`Hears`] is called.
pub type Fronts = Arc<dyn Fn(&str) + Send + Sync>;

/// How one ended, as its worker says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManagedExit {
    pub outcome: Outcome,
    pub code: Option<u8>,
}

/// How a run, or something in it, ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Exited,
    Stopped,
    StartFailed,
    /// Its worker couldn't tell that it stopped.
    Unconfirmed,
}

impl Outcome {
    /// What a worker says one is, where it goes with the code it says.
    pub(crate) fn of(outcome: i32, code: Option<u32>) -> Option<(Self, Option<u8>)> {
        let outcome = match AgentRunOutcome::try_from(outcome) {
            Ok(AgentRunOutcome::Exited) => {
                let code = u8::try_from(code?).ok()?;
                return Some((Self::Exited, Some(code)));
            }
            Ok(AgentRunOutcome::Stopped) => Self::Stopped,
            Ok(AgentRunOutcome::StartFailed) => Self::StartFailed,
            Ok(AgentRunOutcome::Unconfirmed) => Self::Unconfirmed,
            _ => return None,
        };
        code.is_none().then_some((outcome, None))
    }
}

/// What is started.
#[derive(Clone)]
pub enum Kind {
    /// The person's, in a shell.
    Command(String),
    /// An agent, by its id: its own copy sent first, and the skills it is given.
    Helper {
        provider_id: String,
        skills: Option<Vec<SkillFile>>,
        checkout: Option<Box<Checkout>>,
    },
    /// The person's shell in a terminal of this size.
    Terminal {
        cols: u32,
        rows: u32,
        fronts: Fronts,
    },
}

/// One to start.
#[derive(Clone)]
pub struct Starts {
    /// `proc_` and 32 hexadecimal digits.
    pub id: String,
    /// Its folder beneath the run's.
    pub directory: String,
    pub kind: Kind,
    pub hears: Hears,
}

/// A terminal's size, and whether what it prints is held while what shows it can't keep up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    cols: u32,
    rows: u32,
    held: bool,
}

/// What one is sent, kept from `from`, and how far of it went to the stream it has now.
#[derive(Default)]
struct Sending {
    kept: VecDeque<Bytes>,
    from: u64,
    written: u64,
    sent: u64,
}

impl Sending {
    fn write(&mut self, bytes: &[u8]) {
        self.kept.push_back(Bytes::copy_from_slice(bytes));
        self.written += bytes.len() as u64;
    }

    /// What wasn't sent yet, a frame's worth at most.
    fn next(&self) -> Option<Bytes> {
        let mut at = self.from;
        for chunk in &self.kept {
            let end = at + chunk.len() as u64;
            if self.sent < end {
                // Within the chunk, whose length is a usize.
                let start = usize::try_from(self.sent.saturating_sub(at)).unwrap_or(0);
                return Some(chunk.slice(start..chunk.len().min(start + MOST_CHUNK)));
            }
            at = end;
        }
        None
    }

    /// Lets go of what was sent and is past being sent again: `resendable` of it at most stays.
    fn forget(&mut self, resendable: u64) {
        while let Some(first) = self.kept.front() {
            let end = self.from + first.len() as u64;
            if end > self.sent || end + resendable > self.written {
                return;
            }
            self.from = end;
            self.kept.pop_front();
        }
    }
}

/// One started in a run.
pub(crate) struct Command {
    kind: Role,
    /// It outlives its stream, as its run does.
    keeps: bool,
    /// It has a checkout of its own on the worker.
    checkout: bool,
    pub phase: Phase,
    hears: Hears,
    fronts: Option<Fronts>,
    received: u64,
    sending: Sending,
    shape: Option<Shape>,
    exit: Settled<ManagedExit>,
    ready: Option<oneshot::Sender<Result<(), Refused>>>,
    /// Nobody waits for its start any more: stopped as it comes.
    abandoned: bool,
    pub until: Option<Instant>,
    /// Over as it stops or ends: what is being sent for its start goes no further.
    delivery: CancellationToken,
    /// Its previews, over as it stops, ends or loses its stream.
    pub previews: CancellationToken,
    /// What it is sent goes one frame after another.
    turns: Arc<Turns<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Command,
    Helper,
    Terminal,
}

impl Command {
    fn close(mut self, why: &Refused) {
        self.delivery.cancel();
        self.previews.cancel();
        if let Some(ready) = self.ready.take() {
            // Nobody may wait for it any more.
            let _ = ready.send(Err(why.clone()));
        }
        self.exit.settle(Err(why.clone()));
    }

    pub(crate) fn is_running(&self) -> bool {
        self.phase == Phase::Running
    }
}

fn managed(run_id: &str, id: &str) -> wire::AgentManagedRef {
    wire::AgentManagedRef {
        run_id: run_id.to_owned(),
        command_id: id.to_owned(),
    }
}

fn side(asked: u32) -> u32 {
    asked.clamp(1, MOST_SIDE)
}

impl Run {
    /// Ends all that works in it, on its stream's end or its own.
    pub(crate) fn close_commands(&mut self, why: &Refused) {
        for (_, command) in self.commands.drain() {
            command.close(why);
        }
    }

    /// Its stream ended and its worker keeps it: what is at work in it goes on there, given back for the next stream to take up;
    /// anything else of it ends here.
    pub(crate) fn detach_commands(
        &mut self,
        why: &Refused,
    ) -> std::collections::HashMap<String, Command> {
        let mut kept = std::collections::HashMap::new();
        for (id, mut command) in self.commands.drain() {
            if command.keeps && command.is_running() {
                command.until = None;
                // Its previews were this stream's: one opened again goes through the next.
                command.previews.cancel();
                command.previews = CancellationToken::new();
                kept.insert(id, command);
            } else {
                command.close(why);
            }
        }
        kept
    }

    /// Whether a helper with a checkout of its own is at work in it, by its id.
    pub(crate) fn owns_checkout(&self, id: &str) -> bool {
        let command = self.commands.get(id);
        command.is_some_and(|command| command.checkout && command.is_running())
    }

    /// Why one more can't start here: a release's most at once, or one by its id already.
    fn crowded(&self, id: &str) -> Option<String> {
        if self.commands.contains_key(id) {
            return Some("This command is already running on the worker.".to_owned());
        }
        let most = OLDER_WORKER_COMMANDS;
        (!self.capability.many_commands && self.commands.len() >= most).then(|| {
            format!("Update this worker to run more than {most} of a task’s commands, helpers and terminals at once: its release runs at most {most}.")
        })
    }
}

/// Ends each kept with a run that is lost, or over.
pub(crate) fn lose(commands: impl IntoIterator<Item = (String, Command)>, why: &Refused) {
    for (_, command) in commands {
        command.close(why);
    }
}

/// The helpers of a kept run as the workspace names them to the worker that takes it up: with what it has of what each said.
pub(crate) fn named<'a>(
    commands: impl Iterator<Item = (&'a String, &'a Command)>,
) -> Vec<wire::AgentHelperResume> {
    let named = commands.map(|(id, command)| wire::AgentHelperResume {
        command_id: id.clone(),
        output_received: command.received,
    });
    let mut named: Vec<_> = named.collect();
    named.sort_by(|a, b| a.command_id.cmp(&b.command_id));
    named
}

impl State {
    /// The command of a run, on the stream that has the run now, or kept while none does.
    fn command(
        &mut self,
        worker_id: &str,
        run_id: &str,
        id: &str,
    ) -> Option<(Option<u64>, &mut Command)> {
        let on = self.stream_with(worker_id, run_id);
        if let Some(stream) = on {
            let run = self.streams.get_mut(&stream)?.run_mut()?;
            return run.commands.get_mut(id).map(|found| (on, found));
        }
        let kept = self.kept.get_mut(run_id)?;
        kept.commands.get_mut(id).map(|found| (None, found))
    }

    /// Takes up again what a kept run's worker still has, each where it left off; the rest are gone.
    pub(crate) fn adopt_commands(&mut self, id: u64, took_up: &[wire::AgentHelperResumed]) {
        let gone = Refused::new(HELPER_GONE);
        let Some(run) = self
            .streams
            .get_mut(&id)
            .and_then(super::state::Stream::run_mut)
        else {
            return;
        };
        let run_id = run.assignment.run_id.clone();
        let Some(kept) = self.kept.get_mut(&run_id) else {
            return;
        };
        let mut says = Vec::new();
        for (command_id, mut command) in std::mem::take(&mut kept.commands) {
            let taken = took_up.iter().find(|one| one.command_id == command_id);
            let of = managed(&run_id, &command_id);
            let Some(taken) = taken else {
                command.close(&gone);
                continue;
            };
            let sending = &mut command.sending;
            if taken.input_received < sending.from || taken.input_received > sending.written {
                // The rest of what it was sent isn't kept: it is stopped.
                command.exit.settle(Err(gone.clone()));
                command.keeps = false;
                command.phase = Phase::Stopping;
                command.until = Some(Instant::now() + ANSWERS_WITHIN);
                says.push(agent_home_frame::Payload::ManagedStop(of));
                run.commands.insert(command_id, command);
                continue;
            }
            sending.sent = taken.input_received;
            // Each stream after its first hears a terminal's shape again.
            if let Some(shape) = command.shape {
                says.extend(shaped(&of, shape));
            }
            run.commands.insert(command_id.clone(), command);
            let run_id = run_id.clone();
            self.after.push(Box::new(move |pool: &Pool| {
                let worker = pool.clone();
                let name = "sending a worker what it hasn't taken";
                pool.fork(name, async move {
                    // What it is sent waits for its next stream where this one is lost first.
                    let _ = worker.pump(&run_id, &command_id).await;
                });
            }));
        }
        for says_one in says {
            self.say(id, says_one);
        }
    }

    /// Takes what a worker says of one, on its stream. `owns` is whether the run is the worker's still.
    pub(crate) fn managed_said(
        &mut self,
        id: u64,
        owns: bool,
        said: agent_worker_frame::Payload,
    ) -> Result<(), Failure> {
        use agent_worker_frame::Payload;
        let Some(run) = self
            .streams
            .get_mut(&id)
            .and_then(super::state::Stream::run_mut)
        else {
            let why = "There is no active worker folder for this command.";
            return Err(Failure::denied(why));
        };
        if run.phase == Phase::Stopping {
            return Ok(());
        }
        let is_front = matches!(said, Payload::TerminalFront(_));
        let of = match &said {
            Payload::ManagedReady(of) => Some(of),
            Payload::ManagedOutput(output) => output.managed.as_ref(),
            Payload::ManagedExit(exit) => exit.managed.as_ref(),
            Payload::TerminalFront(front) => front.managed.as_ref(),
            _ => None,
        };
        let of = of.filter(|of| of.run_id == run.assignment.run_id).cloned();
        let is_its = of.is_some();
        let of = of.unwrap_or_default();
        let command = run.commands.get_mut(&of.command_id);
        let Some(command) = command.filter(|_| owns && is_its) else {
            // What runs in front of a terminal that closed in between is no one's now.
            if is_front && is_its {
                return Ok(());
            }
            let why = "The worker sent an unassigned managed command.";
            return Err(Failure::invalid(why));
        };
        match said {
            Payload::TerminalFront(front) => {
                let Some(fronts) = command
                    .fronts
                    .as_ref()
                    .filter(|_| command.phase != Phase::Starting && is_shown(&front.name, 64))
                else {
                    let why = "The worker sent what runs in a terminal that isn’t one.";
                    return Err(Failure::invalid(why));
                };
                fronts(&front.name);
            }
            Payload::ManagedReady(_) => {
                if command.phase != Phase::Starting {
                    let why = "The worker sent unexpected command readiness.";
                    return Err(Failure::invalid(why));
                }
                command.until = None;
                command.phase = Phase::Running;
                if let Some(ready) = command.ready.take() {
                    // Let go of as it came: `abandoned` says so, or its handle's drop does.
                    let _ = ready.send(Ok(()));
                }
                if command.abandoned {
                    self.stop_command(id, &of.command_id);
                }
            }
            Payload::ManagedOutput(output) => {
                let whole = (1..=MOST_CHUNK).contains(&output.data.len());
                if command.phase == Phase::Starting || !whole {
                    let why = "The worker sent invalid command output.";
                    return Err(Failure::invalid(why));
                }
                command.received += output.data.len() as u64;
                (command.hears)(&output.data);
            }
            Payload::ManagedExit(exit) => {
                let read = Outcome::of(exit.outcome, exit.exit_code);
                let is_early = command.phase == Phase::Starting;
                let Some((outcome, code)) =
                    read.filter(|(outcome, _)| !is_early || *outcome != Outcome::Exited)
                else {
                    let why = "The worker sent an invalid command result.";
                    return Err(Failure::invalid(why));
                };
                let command = run.commands.remove(&of.command_id);
                let keeps_all = run.keeps_all;
                if let Some(command) = command {
                    command.exit.settle(Ok(ManagedExit { outcome, code }));
                    let why = "The worker could not start this command. Check its project folder and worker log.";
                    command.close(&Refused::new(why));
                }
                // A worker of version 2 keeps a command's end, and what it said before it, until it hears the workspace has them:
                // said again on its next stream where this one drops first.
                if keeps_all {
                    self.say(id, agent_home_frame::Payload::ManagedEnded(of));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Asks its worker to stop one at work on this stream: its exit comes back on it.
    fn stop_command(&mut self, id: u64, command_id: &str) {
        let Some(run) = self
            .streams
            .get_mut(&id)
            .and_then(super::state::Stream::run_mut)
        else {
            return;
        };
        let of = managed(&run.assignment.run_id, command_id);
        let Some(command) = run.commands.get_mut(command_id) else {
            return;
        };
        if command.phase == Phase::Stopping {
            return;
        }
        command.phase = Phase::Stopping;
        command.delivery.cancel();
        command.previews.cancel();
        command.until = Some(Instant::now() + ANSWERS_WITHIN);
        self.say(id, agent_home_frame::Payload::ManagedStop(of));
    }
}

fn shaped(of: &wire::AgentManagedRef, shape: Shape) -> [agent_home_frame::Payload; 2] {
    let size = wire::AgentTerminalSize {
        managed: Some(of.clone()),
        cols: shape.cols,
        rows: shape.rows,
    };
    let flow = wire::AgentTerminalFlow {
        managed: Some(of.clone()),
        paused: shape.held,
    };
    [
        agent_home_frame::Payload::TerminalSize(size),
        agent_home_frame::Payload::TerminalFlow(flow),
    ]
}

/// One at work in a run on a worker. Let go of, it goes on: it is stopped by `stop` alone.
#[derive(Clone)]
pub struct Managed {
    pool: Pool,
    worker_id: String,
    run_id: String,
    pub id: String,
    pub exit: Settled<ManagedExit>,
    /// A helper's own copy of the task there, and its skills.
    pub checkout_path: Option<String>,
    pub skills_path: Option<String>,
}

/// Stops one whose start nobody waits for any more, as it comes.
struct Awaited<'a> {
    pool: &'a Pool,
    worker_id: &'a str,
    run_id: &'a str,
    id: &'a str,
    is_over: bool,
}

impl Drop for Awaited<'_> {
    fn drop(&mut self) {
        if self.is_over {
            return;
        }
        self.pool.with(|state, _| {
            let found = state.command(self.worker_id, self.run_id, self.id);
            let Some((on, command)) = found else {
                return;
            };
            command.abandoned = true;
            if let (Some(stream), Phase::Running) = (on, command.phase) {
                state.stop_command(stream, self.id);
            }
        });
    }
}

/// What goes to a helper before it starts.
struct Upload {
    start: wire::AgentHelperStart,
    checkout: Option<Box<Checkout>>,
    skills: Option<Vec<u8>>,
    of: wire::AgentManagedRef,
    /// How long it has, from its turn.
    within: Duration,
    out: Outbox,
    delivery: CancellationToken,
    uploads: Arc<Turns<()>>,
}

impl Pool {
    /// Starts one in a run, once its worker says it runs. Let go of before then, it is stopped as it comes.
    pub(crate) async fn start_in(
        &self,
        worker_id: &str,
        run_id: &str,
        folder: &str,
        starts: Starts,
    ) -> Result<Managed, Refused> {
        let id = starts.id.clone();
        let (has_checkout, has_skills) = match &starts.kind {
            Kind::Helper {
                checkout, skills, ..
            } => (checkout.is_some(), skills.is_some()),
            _ => (false, false),
        };
        let (ready, readied) = oneshot::channel();
        let (exit, upload) =
            self.with(|state, on| state.begin_command(on, worker_id, run_id, starts, ready))?;
        let mut awaited = Awaited {
            pool: self,
            worker_id,
            run_id,
            id: &id,
            is_over: false,
        };
        if let Some(upload) = upload {
            let pool = self.clone();
            let run_id = run_id.to_owned();
            self.fork("sending a worker's helper its copy", async move {
                pool.upload(&run_id, upload).await;
            });
        }
        let readied = readied.await;
        awaited.is_over = true;
        drop(awaited);
        readied.unwrap_or_else(|_| Err(Refused::new("The worker connection was lost.")))?;
        let scope = format!("{run_id}-{id}");
        Ok(Managed {
            pool: self.clone(),
            worker_id: worker_id.to_owned(),
            run_id: run_id.to_owned(),
            exit,
            checkout_path: has_checkout.then(|| format!("{folder}/{scope}")),
            skills_path: has_skills.then(|| format!("{folder}/.{scope}.skills")),
            id,
        })
    }

    async fn upload(&self, run_id: &str, upload: Upload) {
        let delivery = upload.delivery.clone();
        let command_id = upload.of.command_id.clone();
        let sent = tokio::select! {
            biased;
            () = delivery.cancelled() => return,
            sent = self.uploads(run_id, upload) => sent,
        };
        if sent.is_none() {
            let why = "Could not send the checkout or selected skills to the worker helper.";
            self.with(|state, _| {
                let on = state.streams.iter().find(|(_, stream)| {
                    let run = stream.run();
                    run.is_some_and(|run| {
                        run.assignment.run_id == run_id && run.commands.contains_key(&command_id)
                    })
                });
                if let Some(id) = on.map(|(id, _)| *id) {
                    state.later(move |pool| pool.fail(id, &Failure::invalid(why)));
                }
            });
        }
    }

    /// None where what it is sent isn't what was said, or its stream went.
    async fn uploads(&self, run_id: &str, upload: Upload) -> Option<()> {
        use agent_home_frame::Payload;
        let Upload {
            start,
            checkout,
            skills,
            of,
            within,
            out,
            uploads,
            ..
        } = upload;
        let _turn = uploads.lock().await;
        self.with(|state, _| {
            for stream in state.streams.values_mut() {
                let changed = stream.changed.clone();
                let run = stream
                    .run_mut()
                    .filter(|run| run.assignment.run_id == run_id);
                let command = run.and_then(|run| run.commands.get_mut(&of.command_id));
                if let Some(command) = command {
                    command.until = Some(Instant::now() + within);
                    changed.notify_one();
                }
            }
        });
        out.say_in(out.turn().await?, Payload::HelperStart(start));
        let input = |data: &[u8]| wire::AgentManagedInput {
            managed: Some(of.clone()),
            data: data.to_vec(),
        };
        if let Some(checkout) = checkout {
            super::starts::sent(&out, &checkout, |data| {
                Payload::HelperCheckoutChunk(input(data))
            })
            .await?;
        }
        for data in skills.iter().flat_map(|skills| skills.chunks(MOST_CHUNK)) {
            out.say_in(out.turn().await?, Payload::HelperSkillsChunk(input(data)));
        }
        Some(())
    }

    /// Sends what one hasn't had yet to the stream it has, a frame at a time; what isn't sent as its stream goes waits for the next,
    /// where it is kept.
    async fn pump(&self, run_id: &str, id: &str) -> Result<(), Refused> {
        let stopped = || Refused::new("The worker helper has stopped.");
        let find = |state: &mut State| {
            let holds = state.streams.values().find(|stream| {
                let run = stream.run();
                run.is_some_and(|run| run.assignment.run_id == run_id)
            });
            let on = holds.map(|stream| (stream.worker_id.clone(), stream.out.clone()));
            let kept = state
                .kept
                .get(run_id)
                .is_some_and(|kept| kept.commands.contains_key(id));
            (on, kept)
        };
        let turns = self.with(|state, _| {
            let (on, _) = find(state);
            let worker_id = on.map(|(worker_id, _)| worker_id);
            let worker_id =
                worker_id.or_else(|| state.kept.get(run_id).map(|kept| kept.worker_id.clone()))?;
            let (_, command) = state.command(&worker_id, run_id, id)?;
            Some(command.turns.clone())
        });
        let turns = turns.ok_or_else(stopped)?;
        let _turn = turns.lock().await;
        loop {
            let (on, is_kept) = self.with(|state, _| find(state));
            let Some((worker_id, out)) = on else {
                return if is_kept { Ok(()) } else { Err(stopped()) };
            };
            let turn = out.turn().await;
            let done = self.with(|state, on| {
                let owns = state.owns(on, &worker_id, run_id);
                let Some((stream, command)) = state.command(&worker_id, run_id, id) else {
                    return Some(Err(stopped()));
                };
                let (Some(stream), Some(turn)) = (stream, turn) else {
                    // Its stream went meanwhile: what is left waits for the next, or for nothing.
                    return if command.keeps {
                        None
                    } else {
                        Some(Err(stopped()))
                    };
                };
                if !owns || !command.is_running() {
                    return Some(Err(stopped()));
                }
                let Some(data) = command.sending.next() else {
                    return Some(Ok(()));
                };
                command.sending.sent += data.len() as u64;
                let resendable = if command.keeps { RESENDABLE } else { 0 };
                command.sending.forget(resendable);
                let input = wire::AgentManagedInput {
                    managed: Some(managed(run_id, id)),
                    data: data.to_vec(),
                };
                if let Some(stream) = state.streams.get(&stream) {
                    stream
                        .out
                        .say_in(turn, agent_home_frame::Payload::HelperInput(input));
                }
                None
            });
            if let Some(done) = done {
                return done;
            }
        }
    }
}

impl State {
    #[allow(clippy::too_many_lines, reason = "each check in the order it is made")]
    fn begin_command(
        &mut self,
        on: &Shared,
        worker_id: &str,
        run_id: &str,
        starts: Starts,
        ready: oneshot::Sender<Result<(), Refused>>,
    ) -> Result<(Settled<ManagedExit>, Option<Upload>), Refused> {
        let refused = |why: &str| Err(Refused::new(why));
        let id = self.stream_running(
            on,
            worker_id,
            run_id,
            "The worker no longer owns this checkout.",
        )?;
        let Some(stream) = self.streams.get_mut(&id) else {
            return refused("The worker no longer owns this checkout.");
        };
        let (keeps_history, out) = (stream.keeps_history, stream.out.clone());
        let offers = stream.capabilities.clone();
        let changed = stream.changed.clone();
        let Some(run) = stream.run_mut() else {
            return refused("The worker no longer owns this checkout.");
        };
        let keeps_all = run.keeps_all;
        let (role, keeps) = match &starts.kind {
            Kind::Command(_) => (Role::Command, keeps_all),
            Kind::Helper { .. } => (Role::Helper, run.keeps),
            Kind::Terminal { .. } => (Role::Terminal, keeps_all),
        };
        match &starts.kind {
            Kind::Command(_) if !run.capability.managed_commands => {
                return refused("Update this worker to start project commands.");
            }
            Kind::Terminal { .. } if !run.capability.terminals => {
                return refused("Update this worker to open terminals in its task folders.");
            }
            Kind::Helper {
                provider_id,
                skills,
                checkout,
            } => {
                let project = &run.capability.project_id;
                let offer = offers
                    .iter()
                    .find(|one| covers(one, project) && one.provider_id == *provider_id);
                let Some(offer) = offer else {
                    return refused(
                        "This worker doesn’t have the helper’s agent for this project.",
                    );
                };
                if !offer.helper_agents
                    || (skills.is_some() && !offer.helper_skill_files)
                    || (checkout.is_some() && !offer.helper_checkouts)
                {
                    return refused("Update this worker to start this helper on it.");
                }
            }
            _ => {}
        }
        if let Some(full) = run.crowded(&starts.id) {
            return Err(Refused::new(full));
        }
        let is_command = |command: &String| {
            command.len() <= MOST_CHUNK
                && !althar_kit::js::trim(command).is_empty()
                && !command.contains('\0')
        };
        let is_whole = is_protocol_id(&starts.id, "proc_") && starts.directory.len() <= 1_024;
        if !is_whole || matches!(&starts.kind, Kind::Command(command) if !is_command(command)) {
            return refused(match role {
                Role::Terminal => "This terminal has an invalid folder.",
                _ => "This command is too large or has an invalid folder.",
            });
        }
        let of = managed(run_id, &starts.id);
        let mut shape = None;
        let mut fronts = None;
        let mut upload = None;
        let delivery = CancellationToken::new();
        let has_checkout = matches!(
            &starts.kind,
            Kind::Helper {
                checkout: Some(_),
                ..
            }
        );
        let says = match starts.kind {
            Kind::Command(command) => Some(agent_home_frame::Payload::ManagedStart(
                wire::AgentManagedStart {
                    managed: Some(of),
                    directory: starts.directory,
                    command,
                },
            )),
            Kind::Terminal {
                cols,
                rows,
                fronts: hears,
            } => {
                let (cols, rows) = (side(cols), side(rows));
                shape = Some(Shape {
                    cols,
                    rows,
                    held: false,
                });
                fronts = Some(hears);
                Some(agent_home_frame::Payload::TerminalStart(
                    wire::AgentTerminalStart {
                        managed: Some(of),
                        directory: starts.directory,
                        cols,
                        rows,
                    },
                ))
            }
            Kind::Helper {
                provider_id,
                skills,
                checkout,
            } => {
                let is_too_large = |one: &Checkout| !one.is_whole(send_limit(keeps_history));
                if checkout.as_deref().is_some_and(is_too_large) {
                    return refused("The helper’s checkout is too large or incomplete.");
                }
                let skills = skills.map(|skills| skill_bundle(&skills)).transpose()?;
                let start = wire::AgentHelperStart {
                    managed: Some(of.clone()),
                    directory: starts.directory,
                    provider_id,
                    skills: skills.as_deref().map(described),
                    checkout: checkout.as_deref().map(Checkout::source),
                };
                if checkout.is_none() && skills.is_none() {
                    Some(agent_home_frame::Payload::HelperStart(start))
                } else {
                    // As long as its copy's send takes, and, where the worker fetches it from the code host, the hour it gives
                    // that.
                    let within = UPLOADS_WITHIN
                        + transfer_time(checkout.as_ref().map_or(0, |one| one.size))
                        + fetch_time(checkout.as_deref());
                    upload = Some(Upload {
                        start,
                        checkout,
                        skills,
                        of,
                        within,
                        out,
                        delivery: delivery.clone(),
                        uploads: run.uploads.clone(),
                    });
                    None
                }
            }
        };
        let exit = Settled::new();
        let command = Command {
            kind: role,
            keeps,
            checkout: has_checkout,
            phase: Phase::Starting,
            hears: starts.hears,
            fronts,
            received: 0,
            sending: Sending::default(),
            shape,
            exit: exit.clone(),
            ready: Some(ready),
            abandoned: false,
            until: says.is_some().then(|| Instant::now() + ANSWERS_WITHIN),
            delivery,
            previews: CancellationToken::new(),
            turns: Arc::default(),
        };
        run.commands.insert(starts.id, command);
        changed.notify_one();
        if let Some(says) = says {
            self.say(id, says);
        }
        Ok((exit, upload))
    }
}

/// What is sent in pieces, as the message before them says it.
pub(crate) fn described(bytes: &[u8]) -> wire::AgentWorkspaceSetupSource {
    wire::AgentWorkspaceSetupSource {
        size: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
        sha256: digest(&SHA256, bytes).as_ref().to_vec(),
    }
}

/// What a stream ends for as one on it didn't answer in time.
pub(crate) const UNANSWERED: &str = UNCONFIRMED;

impl Managed {
    /// Stops it: done once its worker confirms it, or there and then where its worker is away, which stops it as it comes back.
    pub async fn stop(&self) -> Result<(), Refused> {
        let role = self.pool.with(|state, _| {
            let (on, command) = state.command(&self.worker_id, &self.run_id, &self.id)?;
            let role = command.kind;
            if let Some(stream) = on {
                state.stop_command(stream, &self.id);
            } else {
                // No stream has it: it isn't named as its run is taken up again, so its worker stops it.
                command.exit.settle(Ok(ManagedExit {
                    outcome: Outcome::Unconfirmed,
                    code: None,
                }));
                if let Some(kept) = state.kept.get_mut(&self.run_id) {
                    kept.commands.remove(&self.id);
                }
            }
            Some(role)
        });
        match self.exit.known_then().await?.outcome {
            Outcome::Unconfirmed => Err(Refused::new(match role {
                Some(Role::Terminal) => "The worker could not confirm that the terminal closed.",
                _ => "The worker could not confirm that the command stopped.",
            })),
            _ => Ok(()),
        }
    }

    /// Whether it is still at work there, or kept while its worker is away.
    pub fn is_at_work(&self) -> bool {
        self.pool.with(|state, on| {
            let owns = state.owns(on, &self.worker_id, &self.run_id);
            let found = state.command(&self.worker_id, &self.run_id, &self.id);
            found.is_some_and(|(on, command)| match on {
                Some(_) => command.keeps || (owns && command.is_running()),
                None => true,
            })
        })
    }

    /// Sends it bytes: an agent's messages, or what is typed. While its worker is away, they go as it is taken up again.
    pub async fn write(&self, bytes: &[u8]) -> Result<(), Refused> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.pool.with(|state, _| {
            let found = state.command(&self.worker_id, &self.run_id, &self.id);
            let command = found.map(|(_, command)| command);
            let Some(command) = command.filter(|one| one.is_running()) else {
                return Err(Refused::new("The worker helper has stopped."));
            };
            command.sending.write(bytes);
            Ok(())
        })?;
        self.pool.pump(&self.run_id, &self.id).await
    }

    fn shape(&self, change: impl FnOnce(&mut Shape)) {
        self.pool.with(|state, _| {
            let found = state.command(&self.worker_id, &self.run_id, &self.id);
            let Some((on, command)) = found.filter(|(_, command)| command.is_running()) else {
                return;
            };
            let Some(shape) = &mut command.shape else {
                return;
            };
            change(shape);
            let shape = *shape;
            if let Some(stream) = on {
                for says in shaped(&managed(&self.run_id, &self.id), shape) {
                    state.say(stream, says);
                }
            }
        });
    }

    /// A terminal's new size.
    pub fn resize(&self, cols: u32, rows: u32) {
        self.shape(|shape| (shape.cols, shape.rows) = (side(cols), side(rows)));
    }

    /// Holds what a terminal prints while what shows it can't keep up, and lets it go again.
    pub fn hold(&self, held: bool) {
        self.shape(|shape| shape.held = held);
    }

    /// A connection to what a command serves at a port there.
    pub async fn preview(&self, port: u16) -> Result<DuplexStream, Refused> {
        if port == 0 {
            return Err(Refused::new("Choose a valid worker preview port."));
        }
        let is_known = self.exit.known().is_some();
        let on = self.pool.with(|state, _| {
            let found = state.command(&self.worker_id, &self.run_id, &self.id);
            let (on, command) = found?;
            let over = command.previews.clone();
            Some(on.map(|stream| (stream, over)))
        });
        match on {
            Some(Some((stream, over))) => {
                let command = (self.run_id.as_str(), self.id.as_str());
                self.pool
                    .preview(stream, &self.worker_id, command, port, over)
                    .await
            }
            Some(None) if !is_known => Err(Refused::new(AWAY)),
            _ => Err(Refused::new("The command has stopped.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_sent_is_kept_a_while_to_be_sent_again_from_where_the_worker_says() {
        let mut sending = Sending::default();
        sending.write(&vec![1; MOST_CHUNK + 10]);
        sending.write(&[2; 5]);
        let mut lengths = Vec::new();
        while let Some(piece) = sending.next() {
            sending.sent += piece.len() as u64;
            lengths.push(piece.len());
        }
        assert_eq!(lengths, [MOST_CHUNK, 10, 5]);
        sending.forget(RESENDABLE);
        assert_eq!(sending.from, 0);
        // The worker says it took all but the last three.
        sending.sent = sending.written - 3;
        assert_eq!(sending.next().unwrap(), &[2_u8; 3][..]);
        sending.sent = sending.written;
        sending.forget(4);
        assert_eq!(sending.from, MOST_CHUNK as u64 + 10);
        sending.forget(0);
        assert!(sending.kept.is_empty() && sending.from == sending.written);
    }
}
