//! A worker's stream (`RunAgent`): its hello, then each frame it sends, in the order they came, checked against what the workspace
//! asked of it before anything is done with it (`connect`, packages/worker-protocol/src/agentRuns/agentRuns.ts). Anything it
//! wasn't asked, or that isn't what was asked, ends the stream.
//!
//! A frame asks the ledger before it changes anything, so one the ledger was busy for is taken again shortly, for two seconds at
//! most, with those behind it unread meanwhile. What the workspace's disk, or whoever reads an agent's output, is slower to take
//! than the worker to send keeps the next frame waiting the same way.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::BoxFuture;
use futures_util::{Stream as Frames, StreamExt};
use prost::Message;
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tonic::{Code, Status};

use crate::exchange::LEDGER_BUSY;
use crate::is_protocol_id;
use crate::ledger::{LedgerError, RunEnd};
use crate::peer::Peer;
use crate::protocol::wire::{self, agent_home_frame, agent_worker_frame::Payload};
use crate::protocol::{version_of, version_refused};
use crate::runs::brought::{Brought, Receiving};
use crate::runs::checkout::{
    MOST_BUNDLE, SET_ASIDE_MOST, commits_agree, is_object_id, size_words, transfer_time,
};
use crate::runs::commands::{MOST_CHUNK, Outcome};
use crate::runs::outbox::Outbox;
use crate::runs::pool::{Home, Pool, RepositoryAccess, Shared};
use crate::runs::previews::asked;
use crate::runs::process::{
    Exit, Facts, KEPT_RUN_GONE, LOST, Offers, Patch, Process, SNAPSHOT_WITHIN, SetAside,
    SetupReport, SetupResult,
};
use crate::runs::received::{Parts, Unkept};
use crate::runs::said::{Said, is_path, is_shown, is_whole_hello};
use crate::runs::settled::Refused;
use crate::runs::state::{
    Behind, Connection, Failure, Holding, Kept, LetGo, Phase, Run, State, Stream, TaskFolder, Torn,
    TornRepository,
};
use crate::runs::updates::{UPDATE_UNSUPPORTED, UpdateState};

/// How long a worker has to say hello.
const HELLO_WITHIN: Duration = Duration::from_secs(5);
/// How long a worker's connection may go without a heartbeat before its workspace ends every stream on it. The worker sends one
/// each second, and gives the connection up after as long without an answer (apps/worker's `CONNECTION_QUIET`).
const QUIET: Duration = Duration::from_secs(15);
/// What the workspace tells a worker of version 1, whose each stream is a connection of its own, its run's lease renewed with each
/// heartbeat answered: how long that stream lasts without one, here as there.
const OLDER_LEASE_MS: u32 = 8_000;
/// How often a busy ledger is asked again, and for how long.
const AGAIN: Duration = Duration::from_millis(25);
const BUSY_FOR: Duration = Duration::from_secs(2);
/// What a stream says as it ends because a run it reconciled didn't all come back: its worker keeps its folder, and is asked again.
const BROUGHT_SHORT: &str = "Not all of the task’s last changes came back: they stay on the worker, and are asked for again as it reconnects.";
const NOT_RECONCILED: &str = "The worker has not reconciled its previous agent run.";
/// What a worker on an older release sends back at once, as its checkpoint's patch.
const OLDER_PATCH: u64 = 16 * 1024 * 1024;
/// The most a worker's words for a repository it can't fetch, or a push that didn't go, may be.
const MOST_PROBLEM: usize = 512;
/// The most of what a worker's teardown printed the workspace keeps, from its end.
const MOST_TORN: usize = 2_048;
const MOST_MCP: usize = 16;

/// Why a frame wasn't taken.
enum Stopped {
    /// The stream ends for it.
    Failed(Failure),
    /// The ledger failed before the frame had changed anything: taken again where it was only busy.
    Ledger(LedgerError),
    /// The stream ended meanwhile.
    Over,
}

impl From<Failure> for Stopped {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

impl From<LedgerError> for Stopped {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

/// What a frame leaves to be done outside the pool's lock, before the next is read.
enum Next {
    Nothing,
    /// What its run's own agent printed, for whoever reads it.
    Prints(Vec<u8>, mpsc::Sender<Bytes>, CancellationToken),
    /// Changes of a folder are to come.
    Arrives(Box<wire::AgentSnapshotResult>),
    /// Bytes of one of their parts.
    Part(usize, Vec<u8>),
    /// Something of the run it reconciles.
    Brings(Box<Payload>),
    /// How the run it reconciles ended.
    Reconciled(wire::AgentRunExit),
}

/// Changes of a folder as they arrive.
struct Arriving {
    tree: String,
    head: String,
    from_head: bool,
    index_tree: Option<String>,
    parts: Parts,
}

struct Task {
    pool: Pool,
    peer: Peer,
    out: Outbox,
    over: CancellationToken,
    changed: Arc<Notify>,
    /// Its number and whose it is, once it said hello.
    of: Option<(u64, String)>,
    arriving: Option<Arriving>,
    /// What to ask for of the run it reconciles, once the workspace knows.
    home: Option<Home>,
    /// The reconcile was sent.
    is_asked: bool,
    receiving: Option<Receiving>,
    /// What came of it lands, before its end is recorded.
    landing: Option<(BoxFuture<'static, bool>, wire::AgentRunExit)>,
    /// What the workspace has of it ended with it.
    is_finished: bool,
}

/// Whether the run a stream reconciles is its project's to give the worker still.
fn is_permitted(pool: &Pool, of: Option<&(u64, String)>) -> Result<bool, LedgerError> {
    let Some((id, worker_id)) = of else {
        return Ok(false);
    };
    let run_id = pool.with(|state, _| {
        let stream = state.streams.get(id);
        stream.and_then(Stream::holds).map(str::to_owned)
    });
    let ledger = &pool.on().ledger;
    run_id.map_or(Ok(false), |run_id| ledger.permits_run(worker_id, &run_id))
}

fn unreadable() -> Failure {
    Failure::invalid("The worker sent an invalid agent frame.")
}

/// Serves a worker's stream until it is over, saying the workspace's own frames through `out`.
pub(crate) async fn serve(
    pool: Pool,
    peer: Peer,
    frames: impl Frames<Item = Result<Bytes, Status>> + Send,
    out: Outbox,
) {
    let mut task = Task {
        pool,
        peer,
        out,
        over: CancellationToken::new(),
        changed: Arc::new(Notify::new()),
        of: None,
        arriving: None,
        home: None,
        is_asked: false,
        receiving: None,
        landing: None,
        is_finished: false,
    };
    let ended = task.run(frames).await;
    task.finish(ended);
}

/// Let go of as its connection was cut, before it was over: what the workspace has of it ends all the same.
impl Drop for Task {
    fn drop(&mut self) {
        if !self.is_finished {
            self.finish(Ok(()));
        }
    }
}

impl Task {
    /// Until it is over: why, where it is for something here.
    async fn run(
        &mut self,
        frames: impl Frames<Item = Result<Bytes, Status>> + Send,
    ) -> Result<(), Failure> {
        let mut frames = std::pin::pin!(frames);
        let greeted_by = Instant::now() + HELLO_WITHIN;
        loop {
            let of = self.of.as_ref().map(|(id, _)| *id);
            let (until, late) = match of {
                None => {
                    let why = "The worker did not say hello in time.";
                    (greeted_by, Failure::new(Code::DeadlineExceeded, why))
                }
                Some(id) => match self.pool.with(|state, _| state.deadline(id)) {
                    Some(deadline) => deadline,
                    None => return Ok(()),
                },
            };
            tokio::select! {
                biased;
                () = self.over.cancelled() => return Ok(()),
                () = tokio::time::sleep_until(until) => {
                    // Put off meanwhile, as by its worker's heartbeat on another stream of the connection: this one goes on.
                    let now = of.and_then(|id| self.pool.with(|state, _| state.deadline(id)));
                    if now.is_none_or(|(until, _)| until <= Instant::now()) {
                        return Err(late);
                    }
                }
                () = self.changed.notified() => self.owed(),
                home = asking(&mut self.home) => self.ask(home)?,
                landed = landing(&mut self.landing) => return self.landed(landed).await,
                frame = frames.next() => match frame {
                    Some(Ok(bytes)) => match self.taken(&bytes).await {
                        Ok(()) => {}
                        Err(Stopped::Over) => return Ok(()),
                        Err(Stopped::Failed(failure)) => return Err(failure),
                        Err(Stopped::Ledger(error)) => return Err(error.into()),
                    },
                    None => {
                        let why = "The worker closed its agent stream.";
                        return Err(Failure::new(Code::Cancelled, why));
                    }
                    // The stream broke, or a frame was too long.
                    Some(Err(_)) => return Ok(()),
                },
                // Gone, or it cancelled the call: after all it had sent.
                () = self.out.gone() => return Ok(()),
            }
        }
    }

    /// Ends the stream, and what of a run it reconciles hadn't all come: it stays on the worker.
    fn finish(&mut self, ended: Result<(), Failure>) {
        self.is_finished = true;
        match (&self.of, ended) {
            (Some((id, _)), Ok(())) => self.pool.end(*id, LOST),
            (Some((id, _)), Err(failure)) => self.pool.fail(*id, &failure),
            (None, Ok(())) => self.out.end(None),
            (None, Err(failure)) => self
                .out
                .end(Some(Status::new(failure.code, failure.message))),
        }
        let (receiving, home) = (self.receiving.take(), self.home.take());
        let landing = self.landing.take();
        let why = "The worker’s connection ended before the task’s last changes there came back.";
        // Landing goes on: what of it was the workspace's to write is written whole, and it is asked for again.
        self.pool
            .fork("letting go of what a worker sent", async move {
                if let Some(receiving) = receiving {
                    receiving.end(false).await;
                }
                if let Some(home) = home
                    && let Ok(Some(bringing)) = home.await
                {
                    (bringing.lands)(Brought::Short(why.to_owned()), None).await;
                }
                if let Some((landing, _)) = landing {
                    landing.await;
                }
            });
    }

    /// Takes a frame, again where the ledger was busy.
    async fn taken(&mut self, bytes: &[u8]) -> Result<(), Stopped> {
        let mut since = None;
        let next = loop {
            match self.take(bytes) {
                Err(Stopped::Ledger(error)) if error.is_busy() => {
                    let since: &mut Instant = since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= BUSY_FOR {
                        return Err(Stopped::Ledger(error));
                    }
                    tokio::select! {
                        () = self.over.cancelled() => return Err(Stopped::Over),
                        () = tokio::time::sleep(AGAIN) => {}
                    }
                }
                taken => break taken?,
            }
        };
        match next {
            Next::Nothing => Ok(()),
            Next::Prints(data, to, stopping) => {
                tokio::select! {
                    biased;
                    () = stopping.cancelled() => {}
                    () = self.out.gone() => {}
                    // Nobody reads it: it is let go.
                    _ = to.send(data.into()) => {}
                }
                Ok(())
            }
            Next::Arrives(said) => self.arrives(*said).await,
            Next::Part(at, data) => self.part(at, &data).await,
            Next::Brings(said) => {
                let Some(receiving) = &mut self.receiving else {
                    return Err(Failure::denied(NOT_RECONCILED).into());
                };
                receiving.take(*said).await.map_err(|_| {
                    let why = "The worker sent changes of its run the workspace didn’t ask for.";
                    Failure::invalid(why).into()
                })
            }
            Next::Reconciled(exit) => self.reconciled(exit).await,
        }
    }

    fn take(&mut self, bytes: &[u8]) -> Result<Next, Stopped> {
        let enrolled = self.peer.enrolled(&self.pool.on().ledger)?;
        let is_its = |id: &String| self.of.as_ref().is_none_or(|(_, of)| of == id);
        let Some(worker_id) = enrolled.filter(is_its) else {
            let why = "The worker certificate is not enrolled.";
            return Err(Failure::new(Code::Unauthenticated, why).into());
        };
        let frame = wire::AgentWorkerFrame::decode(bytes);
        let payload = frame
            .ok()
            .map(|frame| frame.payload)
            .ok_or_else(unreadable)?;
        let Some((id, _)) = &self.of else {
            return self.greeted(payload, worker_id);
        };
        let id = *id;
        let not_its = || Failure::denied("This stream does not own that agent run.");
        let payload = payload.ok_or_else(not_its)?;
        let (asked, landing) = (self.is_asked, self.landing.is_some());
        let has_receiving = self.receiving.is_some();
        let next = self.pool.with(|state, on| {
            let Some(stream) = state.streams.get(&id) else {
                return Err(Stopped::Over);
            };
            match payload {
                Payload::FoldersKept(kept) => return Ok(state.folders_kept(id, &kept)?),
                Payload::RepositoryChecked(checked) => {
                    return Ok(state.repository_checked(id, &checked)?);
                }
                Payload::UpdateState(said) => {
                    state.updated(on, id, &said)?;
                    return Ok(Next::Nothing);
                }
                _ => {}
            }
            // A project grant can end independently of the worker certificate. The same stream confirms the stop, while anything
            // further from its withdrawn run is refused.
            let ongoing = stream.run().map(|run| run.assignment.run_id.clone());
            let mut permits = true;
            if let Some(run_id) = &ongoing {
                permits = on.ledger.permits_run(&worker_id, run_id)?;
                if !permits {
                    state.stop(id);
                    if !matches!(payload, Payload::Heartbeat(_) | Payload::Exit(_)) {
                        return Ok(Next::Nothing);
                    }
                }
            }
            if let Payload::Heartbeat(heartbeat) = &payload {
                return Ok(state.heartbeat(on, id, heartbeat)?);
            }
            let holding = state.streams.get(&id).map(|stream| &stream.holding);
            if let Some(Holding::Reconciling(owed)) = holding {
                let is_part = matches!(
                    payload,
                    Payload::Snapshot(_)
                        | Payload::Patch(_)
                        | Payload::Commits(_)
                        | Payload::IndexPatch(_)
                        | Payload::FileListing(_)
                        | Payload::FileResult(_)
                        | Payload::FileChunk(_)
                );
                if has_receiving && !landing && is_part {
                    return Ok(Next::Brings(Box::new(payload)));
                }
                return match payload {
                    Payload::Exit(exit)
                        if asked
                            && !landing
                            && exit.run_id == owed.run_id
                            && exit_of(&exit).is_some() =>
                    {
                        Ok(Next::Reconciled(exit))
                    }
                    _ => Err(Failure::denied(NOT_RECONCILED).into()),
                };
            }
            state.of_run(on, id, &worker_id, permits, payload)
        })?;
        // Its project no longer grants it the run: nothing more of it lands, though its stop is still taken.
        if matches!(next, Next::Brings(_)) && !is_permitted(&self.pool, self.of.as_ref())? {
            self.withdraw();
            return Ok(Next::Nothing);
        }
        Ok(next)
    }

    fn withdraw(&mut self) {
        if let Some(withdrawn) = self.receiving.as_mut().and_then(Receiving::withdraw) {
            self.pool
                .fork("letting go of what a worker sent", async move {
                    withdrawn.await;
                });
        }
    }

    fn greeted(&mut self, payload: Option<Payload>, worker_id: String) -> Result<Next, Stopped> {
        let hello = match payload {
            Some(Payload::Hello(hello)) if hello.worker_id == worker_id => hello,
            _ => return Err(Failure::denied("The worker identity did not match.").into()),
        };
        let (out, over, changed) = (self.out.clone(), self.over.clone(), self.changed.clone());
        let greeted = self
            .pool
            .with(|state, on| state.greet(on, hello, out, over, changed));
        self.of = Some((greeted?, worker_id));
        Ok(Next::Nothing)
    }

    /// Whether a run to reconcile was given it.
    fn owed(&mut self) {
        let Some((id, _)) = &self.of else {
            return;
        };
        let home = self
            .pool
            .with(|state, _| state.streams.get_mut(id)?.home.take());
        if let Some(home) = home {
            let nothing = || Box::pin(std::future::ready(Ok(None))) as Home;
            self.home = Some(home.unwrap_or_else(nothing));
        }
    }

    /// Asks the worker for the run it reconciles, now that the workspace knows what of it to ask for.
    fn ask(
        &mut self,
        home: Result<Option<crate::runs::brought::BringingBack>, Refused>,
    ) -> Result<(), Failure> {
        let Ok(bringing) = home else {
            let why = "The workspace couldn’t read what it has of the task’s folder: it asks again as the worker comes back.";
            return Err(Failure::new(Code::Unavailable, why));
        };
        let Some((id, worker_id)) = self.of.clone() else {
            return Ok(());
        };
        let found = self.pool.with(|state, _| {
            let stream = state.streams.get(&id)?;
            match &stream.holding {
                Holding::Reconciling(owed) => Some((owed.clone(), stream.brings_home)),
                _ => None,
            }
        });
        let bringing = bringing.filter(|one| !one.asked.is_empty() || one.canvases);
        let Some((owed, brings_home)) = found else {
            return Ok(());
        };
        let ledger = self.pool.on().ledger.clone();
        let run_id = owed.run_id.clone();
        let permitted = Arc::new(move || ledger.permits_run(&worker_id, &run_id).unwrap_or(false));
        if let Some(bringing) = bringing {
            // A worker of a release that sends none, or one whose project no longer grants it the run: asked for nothing, its end
            // recorded as it says it, and the workspace's copy is from its last checkpoint.
            if !permitted() || !brings_home {
                let what = if permitted() {
                    Brought::Older
                } else {
                    Brought::Withdrawn
                };
                let lands = (bringing.lands)(what, None);
                self.pool
                    .fork("letting go of what a worker sent", async move {
                        lands.await;
                    });
            } else {
                self.receiving = Receiving::new(&owed.run_id, bringing, permitted);
            }
        }
        let asks = self.receiving.as_ref().map(Receiving::asks);
        let (checkouts, canvases) = asks.unwrap_or_default();
        self.is_asked = true;
        let reconcile = wire::AgentRunReconcile {
            run_id: owed.run_id,
            workspace_id: owed.folder_id,
            project_id: owed.project_id,
            checkouts,
            canvases,
        };
        self.pool
            .with(|state, _| state.say(id, agent_home_frame::Payload::Reconcile(reconcile)));
        Ok(())
    }

    /// Records how the run it reconciles ended, once what came of it is the workspace's.
    async fn reconciled(&mut self, exit: wire::AgentRunExit) -> Result<(), Stopped> {
        if exit_of(&exit).is_some_and(|exit| exit.outcome == Outcome::Unconfirmed) {
            let why = "The previous agent run has not stopped.";
            return Err(Failure::out_of_turn(why).into());
        }
        // Nothing asked of it, or its project no longer grants the worker the run: its stop is recorded, nothing landing.
        let (pool, of) = (self.pool.clone(), self.of.clone());
        if self.receiving.is_some() && !asked(|| is_permitted(&pool, of.as_ref())).await? {
            self.withdraw();
            self.receiving = None;
        }
        match self.receiving.take() {
            None => self.record(&exit).await,
            // What came lands first: the worker lets the folder go once the end is recorded, its heartbeats going meanwhile. Where not
            // all of it came, or landed, the end isn't recorded: the stream ends, the folder stays, and it is asked again.
            Some(receiving) => {
                self.landing = Some((Box::pin(receiving.end(true)), exit));
                Ok(())
            }
        }
    }

    async fn landed(&mut self, (landed, exit): (bool, wire::AgentRunExit)) -> Result<(), Failure> {
        self.landing = None;
        if !landed {
            return Err(Failure::new(Code::Unavailable, BROUGHT_SHORT));
        }
        match self.record(&exit).await {
            Ok(()) | Err(Stopped::Over) => Ok(()),
            Err(Stopped::Failed(failure)) => Err(failure),
            Err(Stopped::Ledger(_)) => Err(Failure::new(Code::Unavailable, LEDGER_BUSY)),
        }
    }

    /// Records the end of the run it reconciled, which ends its stream.
    async fn record(&mut self, exit: &wire::AgentRunExit) -> Result<(), Stopped> {
        let (pool, of) = (self.pool.clone(), self.of.clone());
        let is_current = asked(|| match &of {
            Some((_, worker_id)) => finished(pool.on(), worker_id, exit),
            None => Ok(false),
        });
        if !is_current.await? {
            let why = "The previous agent run is no longer current.";
            return Err(Failure::out_of_turn(why).into());
        }
        if let Some((id, _)) = &self.of {
            self.pool.with(|state, on| {
                // It is over: nothing of it is offered again.
                if let Some(stream) = state.streams.get_mut(id) {
                    stream.holding = Holding::Nothing;
                }
                state.release(on, *id, LOST, None);
            });
        }
        Err(Stopped::Over)
    }

    /// Readies what changes of a folder arrive in.
    async fn arrives(&mut self, said: wire::AgentSnapshotResult) -> Result<(), Stopped> {
        let mut sizes = vec![
            (said.size, said.sha256.as_slice()),
            (said.commits_size, said.commits_sha256.as_slice()),
        ];
        let index = said.index.as_ref();
        sizes.extend(index.map(|index| (index.size, index.sha256.as_slice())));
        match Parts::new(&sizes).await {
            Ok(parts) => {
                self.arriving = Some(Arriving {
                    tree: said.tree,
                    head: said.head,
                    from_head: said.patch_from_head,
                    index_tree: said.index.map(|index| index.tree),
                    parts,
                });
                self.whole().await
            }
            // No room for them here: said so, and the changes stay on the worker.
            Err(unkept) => self.answer_snapshot(Err(unkept)),
        }
    }

    async fn part(&mut self, at: usize, data: &[u8]) -> Result<(), Stopped> {
        let is_taken = match &mut self.arriving {
            Some(arriving)
                if data.len() <= MOST_CHUNK && (at < 2 || arriving.index_tree.is_some()) =>
            {
                arriving.parts.write(at, data).await
            }
            _ => false,
        };
        if !is_taken {
            let why = "The worker sent invalid folder transfer bytes.";
            return Err(Failure::invalid(why).into());
        }
        self.whole().await
    }

    /// Hands changes to whoever asked for them, once they are all here.
    async fn whole(&mut self) -> Result<(), Stopped> {
        let is_complete = |arriving: &mut Arriving| arriving.parts.is_complete();
        let Some(arriving) = self.arriving.take_if(is_complete) else {
            return Ok(());
        };
        let kept = arriving.parts.finish().await.map(|parts| {
            let mut parts = parts.into_iter();
            let mut part = || parts.next().unwrap_or_default();
            Patch {
                tree: arriving.tree,
                head: arriving.head,
                patch: part(),
                commits: part(),
                from_head: arriving.from_head,
                index: arriving.index_tree.map(|tree| (tree, part())),
            }
        });
        self.answer_snapshot(kept)
    }

    fn answer_snapshot(&mut self, kept: Result<Patch, Unkept>) -> Result<(), Stopped> {
        let answer = match kept {
            Ok(patch) => Ok(patch),
            Err(Unkept::Here(why)) => Err(Refused::new(why)),
            Err(Unkept::Damaged) => {
                let why = "The worker returned the wrong folder transfer digest.";
                return Err(Failure::invalid(why).into());
            }
        };
        if let Some((id, _)) = &self.of {
            self.pool.with(|state, _| {
                let stream = state.streams.get_mut(id);
                let snapshot = stream
                    .and_then(Stream::run_mut)
                    .and_then(|run| run.snapshot.take());
                if let Some(asked) = snapshot.and_then(|snapshot| snapshot.answer) {
                    // Whoever asked may have gone: what came is let go with it.
                    let _ = asked.send(answer);
                }
            });
        }
        Ok(())
    }
}

/// What it waits for of what to ask, where it waits.
async fn asking(
    home: &mut Option<Home>,
) -> Result<Option<crate::runs::brought::BringingBack>, Refused> {
    let Some(asking) = home else {
        return std::future::pending().await;
    };
    let known = asking.await;
    *home = None;
    known
}

async fn landing(
    landing: &mut Option<(BoxFuture<'static, bool>, wire::AgentRunExit)>,
) -> (bool, wire::AgentRunExit) {
    match landing {
        Some((landing, exit)) => (landing.await, exit.clone()),
        None => std::future::pending().await,
    }
}

/// How a run ended, where its worker says it as one ends.
fn exit_of(said: &wire::AgentRunExit) -> Option<Exit> {
    let (outcome, code) = Outcome::of(said.outcome, said.exit_code)?;
    (!said.worker_busy || outcome == Outcome::StartFailed).then(|| Exit {
        outcome,
        code,
        problem: said.problem.clone(),
    })
}

fn finished(on: &Shared, worker_id: &str, said: &wire::AgentRunExit) -> Result<bool, LedgerError> {
    let Some(exit) = exit_of(said) else {
        return Ok(false);
    };
    let end = match exit.outcome {
        Outcome::Exited => RunEnd::Exited,
        Outcome::Stopped => RunEnd::Stopped,
        Outcome::StartFailed => RunEnd::StartFailed,
        Outcome::Unconfirmed => return Ok(false),
    };
    let code = exit.code.map(i64::from);
    on.ledger.finish(worker_id, &said.run_id, end, code)
}

fn words(said: &str) -> String {
    match althar_kit::js::slice_to(althar_kit::js::trim(said), MOST_PROBLEM) {
        said if said.is_empty() => "Git didn’t say why.".to_owned(),
        said => said,
    }
}

impl State {
    /// Takes a worker's hello: the number of its stream from then on.
    fn greet(
        &mut self,
        on: &Shared,
        hello: wire::AgentWorkerHello,
        out: Outbox,
        over: CancellationToken,
        changed: Arc<Notify>,
    ) -> Result<u64, Stopped> {
        let worker_id = hello.worker_id.clone();
        // Its own version, or one behind, which it serves all the same; further apart, refused, saying which to update.
        let Some(speaks) = version_of(hello.version, hello.version, on.version) else {
            let behind = match hello.version > on.version {
                true => Behind::Workspace,
                false => Behind::Worker,
            };
            self.refused.insert(worker_id, behind);
            return Err(Failure::denied(version_refused(hello.version, on.version)).into());
        };
        self.refused.remove(&worker_id);
        if !is_whole_hello(&hello, speaks) {
            let why = "The worker sent invalid agent capabilities.";
            return Err(Failure::invalid(why).into());
        }
        // An older release has one stream; one that runs tasks side by side opens one beside each at work.
        let is_apart = |(_, one): (u64, &Stream)| !(hello.side_by_side && one.side_by_side);
        if self.streams_of(&worker_id).any(is_apart) {
            let why = "This worker already has an agent stream.";
            return Err(Failure::new(Code::AlreadyExists, why).into());
        }
        if !is_protocol_id(&hello.journal_id, "wjn_")
            || !on.ledger.bind(&worker_id, &hello.journal_id)?
        {
            let why = "The worker does not have its enrolled execution journal.";
            return Err(Failure::denied(why).into());
        }
        // Its connection's streams end where it is a newer one: their runs are kept there, for this hello to name.
        let said = Said::of(&hello, speaks < on.version);
        let connection = self.join(on, &hello, said);
        let kept: HashSet<String> = hello.detached_runs.iter().cloned().collect();
        self.kept_by
            .insert(worker_id.clone(), (kept, hello.more_detached));
        let is_first = self.latest_of(&worker_id).is_none();
        let id = self.number();
        let reserves = hello.reserve_before_transfer;
        let histories = hello.histories.into_iter().filter(|_| hello.keeps_history);
        let stream = Stream {
            worker_id: worker_id.clone(),
            connection,
            version: speaks,
            fetches: hello.fetches_from_code_host,
            keeps_folders: hello.keeps_task_folders,
            tears_down: hello.keeps_task_folders && hello.tears_down,
            side_by_side: hello.side_by_side,
            brings_home: hello.brings_home,
            reserves,
            keeps_history: hello.keeps_history,
            histories: histories.map(|one| (one.project_id, one.commits)).collect(),
            capabilities: hello.capabilities,
            out,
            over,
            changed,
            holding: Holding::Nothing,
            home: None,
            updating: false,
            sequence: 0,
            checks: HashMap::new(),
            keeps: HashMap::new(),
        };
        self.streams.insert(id, stream);
        let connected = is_first && self.first_stream(on, &worker_id);
        let greeting = wire::AgentHomeHello {
            home_id: on.workspace_id.to_string(),
            worker_id: worker_id.clone(),
            // The version they speak: a worker a version behind hears its own, and talks on.
            version: speaks,
            // A worker of version 1 renews its run's lease with each heartbeat answered on its stream; one of version 2 has none,
            // and its runs outlast their streams.
            lease_ms: if speaks < 2 { OLDER_LEASE_MS } else { 0 },
            reserve_before_transfer: reserves,
            // What comes back goes through its disk: each part up to the protocol's 4 GiB.
            takes_large_checkpoints: true,
            // A kept run's helpers are taken up again with it: its worker keeps them through the stream ending.
            keeps_helpers: true,
            // Its own, where it serves a worker a version behind: an older worker's updater took no release past it.
            home_version: on.version,
        };
        self.say(id, agent_home_frame::Payload::Hello(greeting));
        let release = Some(hello.release).filter(|release| !release.is_empty());
        let updates = hello.updates_on_request;
        let greeted = self.goes_on(on, id, &worker_id, release, updates, connected);
        // Taken already, so never taken again: a ledger busy here ends the stream, which its worker opens again.
        if let Err(failure) = greeted {
            let status = Status::new(failure.code, failure.message);
            self.release(on, id, LOST, Some(status));
            return Err(Stopped::Over);
        }
        Ok(id)
    }

    /// What a worker that said hello is given: what it may still be at, and an update asked for.
    fn goes_on(
        &mut self,
        on: &Shared,
        id: u64,
        worker_id: &str,
        release: Option<String>,
        updates: bool,
        connected: bool,
    ) -> Result<(), Failure> {
        // A worker can replace its waiting stream as soon as it keeps the released folder. Reattached first, that folder would block
        // the very update it was released for, even mid-update.
        let asked = self.updates.get(worker_id);
        let update_first =
            asked.is_some_and(|one| one.released || one.state == UpdateState::Started);
        if !update_first {
            self.offer_owed(on, worker_id)?;
        }
        let is_free = |state: &Self| state.streams.get(&id).is_some_and(Stream::is_idle);
        // An update asked for: back on a new release, it's done; otherwise asked again here, where it can be.
        let asked = self
            .updates
            .get(worker_id)
            .filter(|one| one.state.is_under_way());
        if let Some(asked) = asked {
            let is_new = release.is_some()
                && (release == on.release || (asked.from.is_some() && release != asked.from));
            if is_new {
                let version = release.clone().unwrap_or_default();
                self.set_update(worker_id, UpdateState::Done(version));
            } else if !updates {
                let failed = UpdateState::Failed(UPDATE_UNSUPPORTED.to_owned());
                self.set_update(worker_id, failed);
            } else if is_free(self) {
                // Told before and back on the same release: told again here, its updater going on where it was.
                self.dispatch(on, worker_id);
            }
        }
        if update_first {
            self.offer_owed(on, worker_id)?;
        }
        if self
            .streams
            .get(&id)
            .is_some_and(|stream| self.is_free(stream))
        {
            self.wake(worker_id);
        }
        // Its workspace's own release, named as it connects on another, or comes back from an update on another: it updates to it before
        // its next task. Each new connection names it again. A worker whose updater takes none of its workspace's (0.3.4 and before) is
        // asked all the same, and takes no new task meanwhile, so its updater finds no run holding it.
        let before = self.updates.get(worker_id).map(|one| &one.state);
        let is_done = matches!(before, Some(UpdateState::Done(_)));
        let is_under_way = before.is_some_and(UpdateState::is_under_way);
        if on.release.is_some()
            && updates
            && release.is_some()
            && release != on.release
            && (connected || is_done)
            && !is_under_way
        {
            self.ask_update(worker_id, release);
            if is_free(self) {
                self.dispatch(on, worker_id);
            }
        }
        Ok(())
    }

    /// The connection a stream that said hello is on: the worker's latest, where the hello names it; a new one, which ends the
    /// streams of any older, where it doesn't. A worker of version 1 has one a stream.
    fn join(&mut self, on: &Shared, hello: &wire::AgentWorkerHello, said: Said) -> u64 {
        let latest = self.latest.get(&hello.worker_id).copied();
        let is_it = |id: &u64| {
            let connection = self.connections.get(id);
            !hello.connection_id.is_empty()
                && connection.is_some_and(|one| one.name == hello.connection_id)
        };
        let id = latest.filter(is_it).unwrap_or_else(|| self.number());
        let quiet = match hello.connection_id.is_empty() {
            true => Duration::from_millis(u64::from(OLDER_LEASE_MS)),
            false => QUIET,
        };
        let now = Instant::now();
        let connection = self.connections.entry(id).or_insert_with(|| Connection {
            name: hello.connection_id.clone(),
            quiet,
            heard: now,
            said: Said::default(),
            capacity: None,
            account_reserved: false,
            sampled: now,
        });
        connection.said = said;
        connection.heard = now;
        connection.sample(hello.capacity.as_ref());
        if !hello.connection_id.is_empty() && latest != Some(id) {
            self.latest.insert(hello.worker_id.clone(), id);
            // Its worker gave the older up, and its runs there are kept, for this one's hello to name.
            let older = self.streams.iter();
            let older = older.filter(|(_, one)| Some(one.connection) == latest);
            for older in older.map(|(id, _)| *id).collect::<Vec<_>>() {
                let why = "The worker connected again.";
                self.release(on, older, why, Some(Status::unavailable(why)));
            }
        }
        id
    }

    fn folders_kept(
        &mut self,
        id: u64,
        said: &wire::AgentTaskFoldersKept,
    ) -> Result<Next, Failure> {
        // Only as an answer to a keep told on this stream, which may run beside a run.
        let stream = self.streams.get_mut(&id);
        let Some(asked) = stream.and_then(|stream| stream.keeps.remove(&said.keep_id)) else {
            let why = "The worker said which task folders it let go unasked.";
            return Err(Failure::out_of_turn(why));
        };
        let torn = said.torn.iter().map(|one| torn_of(one, &asked.project_ids));
        let Some(torn) = torn.collect::<Option<Vec<_>>>() else {
            let why = "The worker said how a teardown went that it can’t have run.";
            return Err(Failure::invalid(why));
        };
        // Whoever told it may have gone.
        let _ = asked.answer.send(Ok(LetGo {
            dropped: said.dropped.iter().map(folder_of).collect(),
            torn,
        }));
        Ok(Next::Nothing)
    }

    fn repository_checked(
        &mut self,
        id: u64,
        said: &wire::AgentRepositoryChecked,
    ) -> Result<Next, Failure> {
        // Only as an answer to a check asked on this stream, which may run beside a run.
        let stream = self.streams.get_mut(&id);
        let Some(asked) = stream.and_then(|stream| stream.checks.remove(&said.check_id)) else {
            let why = "The worker answered a repository check that wasn’t asked.";
            return Err(Failure::out_of_turn(why));
        };
        // Whoever asked may have gone.
        let _ = asked.send(Ok(match said.fetches {
            true => RepositoryAccess::Fetches,
            false => RepositoryAccess::Refused(words(&said.problem)),
        }));
        Ok(Next::Nothing)
    }

    fn heartbeat(
        &mut self,
        on: &Shared,
        id: u64,
        said: &wire::AgentWorkerHeartbeat,
    ) -> Result<Next, Failure> {
        let not_greeted = || Failure::out_of_turn("The worker stream has no hello yet.");
        let stream = self.streams.get_mut(&id).ok_or_else(not_greeted)?;
        if stream.sequence.checked_add(1) != Some(said.sequence) {
            let why = "The worker heartbeat was out of order.";
            return Err(Failure::invalid(why));
        }
        stream.sequence = said.sequence;
        let waits = stream.run().is_none() && !stream.updating;
        // Said once for its connection, every stream of it at work or not.
        let connection = self.connections.get_mut(&stream.connection);
        let connection = connection.ok_or_else(not_greeted)?;
        connection.said.heard(said);
        if said.capacity.is_some() {
            connection.sample(said.capacity.as_ref());
        }
        connection.heard = Instant::now();
        let known = &connection.said;
        // Only to one that runs them and has its check, one its workspace set up: what it finds of them is what its agents are given.
        let looks = waits && known.runs_servers && known.signed_in.is_some();
        let gets = waits && known.any_project;
        let told = |all: &Vec<String>, is_told: bool| match is_told {
            true => all.clone(),
            false => Vec::new(),
        };
        let reply = wire::AgentWorkerHeartbeat {
            sequence: said.sequence,
            wanted_agents: told(&self.wanted_agents, gets),
            wanted_server_programs: told(&self.wanted_programs, looks),
            // On every stream, at work or not: one that loses the workspace's own addresses tries these next.
            relay_names: self.relay_names.clone(),
            // And its addresses as they are now: a worker connected at one keeps those the workspace took since for when it no
            // longer answers there.
            home_addresses: on.addresses(),
            ..Default::default()
        };
        self.say(id, agent_home_frame::Payload::Heartbeat(reply));
        Ok(Next::Nothing)
    }

    /// Takes a frame of the run on a stream. `permits` is whether its project grants it the worker still.
    fn of_run(
        &mut self,
        on: &Shared,
        id: u64,
        worker_id: &str,
        permits: bool,
        payload: Payload,
    ) -> Result<Next, Stopped> {
        let run = self.streams.get_mut(&id).and_then(Stream::run_mut);
        let owns = permits && run.as_ref().is_some_and(|run| run.phase == Phase::Running);
        match payload {
            Payload::FilePutResult(_)
            | Payload::RefsResult(_)
            | Payload::FileListing(_)
            | Payload::FileResult(_)
            | Payload::FileChunk(_) => {
                self.files_said(id, owns, payload)?;
                return Ok(Next::Nothing);
            }
            Payload::ManagedReady(_)
            | Payload::ManagedOutput(_)
            | Payload::ManagedExit(_)
            | Payload::TerminalFront(_) => {
                self.managed_said(id, owns, payload)?;
                return Ok(Next::Nothing);
            }
            Payload::BranchPushed(said) => {
                let run = run.filter(|run| run.assignment.run_id == said.run_id);
                let Some(asked) = run.and_then(|run| run.pushes.remove(&said.push_id)) else {
                    let why = "The worker said how a push went that wasn’t asked for.";
                    return Err(Failure::out_of_turn(why).into());
                };
                // Whoever pushed may have gone.
                let _ = asked.send(match said.pushed {
                    true => Ok(()),
                    false => Err(Refused::new(words(&said.problem))),
                });
                return Ok(Next::Nothing);
            }
            _ => {}
        }
        let said_of = match &payload {
            Payload::Accepted(said) => Some(&said.run_id),
            Payload::Ready(said) | Payload::Resumed(said) => Some(&said.run_id),
            Payload::Output(said)
            | Payload::Patch(said)
            | Payload::Commits(said)
            | Payload::IndexPatch(said) => Some(&said.run_id),
            Payload::Exit(said) => Some(&said.run_id),
            Payload::Snapshot(said) => Some(&said.run_id),
            _ => None,
        };
        let run = run.filter(|run| said_of == Some(&run.assignment.run_id));
        let Some(run) = run else {
            let why = "This stream does not own that agent run.";
            return Err(Failure::denied(why).into());
        };
        match payload {
            Payload::Accepted(_) => {
                if run.phase == Phase::Stopping {
                    return Ok(Next::Nothing);
                }
                let accept = run.accept.take().filter(|_| run.phase == Phase::Starting);
                let Some(accept) = accept else {
                    let why = "The worker sent an unexpected run reservation.";
                    return Err(Failure::invalid(why).into());
                };
                // What sends it may be over, as it was let go.
                let _ = accept.send(());
                Ok(Next::Nothing)
            }
            Payload::Ready(said) => Ok(self.ready(id, worker_id, said, false)?),
            Payload::Resumed(said) => Ok(self.ready(id, worker_id, said, true)?),
            Payload::Output(said) => {
                let is_whole = (1..=MOST_CHUNK).contains(&said.data.len());
                if run.phase == Phase::Starting || !is_whole {
                    let why = "The worker sent invalid agent output.";
                    return Err(Failure::invalid(why).into());
                }
                // Its own agent is none where it is a folder opened for others: anything it prints is let go.
                if run.phase == Phase::Stopping || run.assignment.provider_id.is_empty() {
                    return Ok(Next::Nothing);
                }
                let (to, stopping) = (run.output.clone(), run.stopping.clone());
                Ok(Next::Prints(said.data, to, stopping))
            }
            Payload::Snapshot(said) => Ok(self.snapshot(id, said)?),
            Payload::Patch(said) => Ok(part_of(run, 0, said)?),
            Payload::Commits(said) => Ok(part_of(run, 1, said)?),
            Payload::IndexPatch(said) => Ok(part_of(run, 2, said)?),
            Payload::Exit(said) => self.exited(on, id, worker_id, &said),
            _ => Err(unreadable().into()),
        }
    }

    fn snapshot(&mut self, id: u64, said: wire::AgentSnapshotResult) -> Result<Next, Failure> {
        let keeps_history = self.streams.get(&id).is_some_and(|one| one.keeps_history);
        let run = self.streams.get_mut(&id).and_then(Stream::run_mut);
        let Some(run) = run else {
            return Err(unreadable());
        };
        let Some(asked) = &mut run.snapshot else {
            let why = "There is no request for folder changes.";
            return Err(Failure::out_of_turn(why));
        };
        if asked.is_arriving {
            let why = "The worker already sent its patch metadata.";
            return Err(Failure::invalid(why));
        }
        if said.workspace_id != asked.folder_id {
            let why = "The worker returned changes for a different repository.";
            return Err(Failure::invalid(why));
        }
        if said.unavailable {
            let why = if is_shown(&said.problem, 600) {
                said.problem
            } else if keeps_history {
                "The worker could not read its folder changes.".to_owned()
            } else {
                format!(
                    "The worker could not read its folder changes. Where they’re large, update the worker: on its older release it sends back at most {} of new commits and {} of other changes at once.",
                    size_words(MOST_BUNDLE / 2),
                    size_words(OLDER_PATCH)
                )
            };
            let answer = run.snapshot.take().and_then(|asked| asked.answer);
            if let Some(answer) = answer {
                // Whoever asked may have gone.
                let _ = answer.send(Err(Refused::new(why)));
            }
            return Ok(Next::Nothing);
        }
        let is_index = |index: &wire::AgentSnapshotIndex| {
            is_object_id(&index.tree)
                && index.tree.len() == asked.base_tree.len()
                && index.sha256.len() == 32
                && (index.tree == asked.base_tree) == (index.size == 0)
        };
        let is_whole = is_object_id(&said.tree)
            && is_object_id(&said.head)
            && said.sha256.len() == 32
            && said.commits_sha256.len() == 32
            && commits_agree(&said.head, &asked.base_head, said.commits_size, asked.holds)
            && asked.index == said.index.is_some()
            && said.index.as_ref().is_none_or(is_index);
        if !is_whole {
            let why = "The worker sent invalid folder transfer metadata.";
            return Err(Failure::invalid(why));
        }
        asked.is_arriving = true;
        // Large changes have longer to arrive, at a slow link's pace.
        let index = said.index.as_ref().map_or(0, |index| index.size);
        let sizes = [said.size, said.commits_size, index].map(u64::from);
        asked.until = Instant::now() + SNAPSHOT_WITHIN + transfer_time(sizes.iter().sum());
        Ok(Next::Arrives(Box::new(said)))
    }

    /// Takes a worker's word that a run is ready, or that it took one up again.
    fn ready(
        &mut self,
        id: u64,
        worker_id: &str,
        said: wire::AgentRunReady,
        resumed: bool,
    ) -> Result<Next, Failure> {
        let invalid = || Failure::invalid("The worker sent invalid agent readiness.");
        let unasked = || Failure::invalid("The worker took up helpers it wasn’t asked to.");
        let run = self.streams.get_mut(&id).and_then(Stream::run_mut);
        let run = run.ok_or_else(invalid)?;
        if resumed != run.resumed {
            let why = "The worker said it resumed a run it wasn’t asked to take up.";
            return Err(Failure::invalid(why));
        }
        let run_id = run.assignment.run_id.clone();
        let kept = self.kept.get(&run_id);
        let asked: HashSet<&String> = kept.iter().flat_map(|kept| kept.commands.keys()).collect();
        // From a worker of version 2, the helpers it took up a frame at a time, the last with the rest of what it says.
        if said.more_helpers {
            if !resumed || run.took_up.len() + said.helpers.len() > asked.len() {
                return Err(unasked());
            }
            if run.phase == Phase::Starting {
                run.took_up.extend(said.helpers);
            }
            return Ok(Next::Nothing);
        }
        if run.phase == Phase::Stopping && is_path(&said.workspace_path) {
            return Ok(Next::Nothing);
        }
        if !is_ready(run, &said) {
            return Err(invalid());
        }
        let mut took_up = std::mem::take(&mut run.took_up);
        took_up.extend(said.helpers.iter().cloned());
        let once: HashSet<&String> = took_up.iter().map(|one| &one.command_id).collect();
        if once.len() != took_up.len() || !once.is_subset(&asked) {
            return Err(unasked());
        }
        run.deadline = None;
        run.sending.cancel();
        run.phase = Phase::Running;
        let sent = std::mem::take(&mut run.sent);
        let (project_id, keeps) = (run.assignment.project_id.clone(), run.keeps);
        if let Some(kept) = self.kept.get_mut(&run_id) {
            // The process the workspace was given of it is the same: its helpers taken up go on from here, the rest are gone.
            kept.stream = Some(id);
            self.adopt_commands(id, &took_up);
            return Ok(Next::Nothing);
        }
        let facts = Arc::new(facts_of(run, said));
        let printed = super::starts::printed(run);
        let kept = keeps.then(|| Kept {
            worker_id: worker_id.to_owned(),
            assignment: run.assignment.clone(),
            tool_port: run.tool_port,
            repositories: run.repositories.clone(),
            exit: run.exit.clone(),
            stream: Some(id),
            commands: HashMap::new(),
        });
        let (ready, exit) = (run.ready.take(), run.exit.clone());
        if let Some(kept) = kept {
            self.kept.insert(run_id.clone(), kept);
        }
        // Taken into its copy of the history: the next send to it leaves that out, whatever its waiting stream said.
        if !resumed {
            self.note_sent(worker_id, &project_id, sent);
        }
        let worker_id = worker_id.to_owned();
        self.later(move |pool| {
            let process = Process {
                pool: pool.clone(),
                worker_id,
                run_id,
                facts,
                exit,
                output: printed,
            };
            if let Some(ready) = ready {
                // Let go of meanwhile: whoever waited stops it.
                let _ = ready.send(Ok(process));
            }
        });
        Ok(Next::Nothing)
    }

    /// Takes how the run on a stream ended, which ends the stream.
    fn exited(
        &mut self,
        on: &Shared,
        id: u64,
        worker_id: &str,
        said: &wire::AgentRunExit,
    ) -> Result<Next, Stopped> {
        let Some(exit) = exit_of(said) else {
            let why = "The worker sent an invalid agent outcome.";
            return Err(Failure::invalid(why).into());
        };
        let stream = self.streams.get(&id).ok_or(Stopped::Over)?;
        let (version, run) = (stream.version, stream.run().ok_or(Stopped::Over)?);
        let run_id = run.assignment.run_id.clone();
        let is_unconfirmed = exit.outcome == Outcome::Unconfirmed;
        // A folder kept through its stream ending, the workspace's process of it given: an end its worker can't confirm is that
        // stream lost, not the run's end. A worker of version 1 says one where its lease ran out while the workspace slept, and keeps
        // the run going all the same: it is held here as for any stream lost. One of version 2 never ends a run for its stream: what
        // it says is the run's end, as when it is asked for one it no longer has.
        let is_kept = self.kept.contains_key(&run_id);
        if version < 2 && is_unconfirmed && is_kept && run.phase != Phase::Stopping {
            self.release(on, id, LOST, None);
            return Err(Stopped::Over);
        }
        let is_taking_up = run.resumed && run.phase == Phase::Starting;
        if !is_unconfirmed && !finished(on, worker_id, said)? {
            let why = "The agent run is no longer current.";
            return Err(Failure::out_of_turn(why).into());
        }
        // Asked to take up one it no longer holds, its folder kept: reconciled on its next stream.
        let is_gone = version >= 2 && is_unconfirmed && is_taking_up;
        if is_gone {
            self.unheld.insert(run_id.clone());
        }
        let Some(stream) = self.streams.get_mut(&id) else {
            return Err(Stopped::Over);
        };
        let Holding::Run(mut run) = std::mem::replace(&mut stream.holding, Holding::Nothing) else {
            return Err(Stopped::Over);
        };
        run.sending.cancel();
        run.stopping.cancel();
        if let Some(ready) = run.ready.take() {
            // Whoever waited may have gone, here and below.
            let _ = ready.send(Err(if said.worker_busy {
                let why = "This worker account is busy. Wait for its current task to finish.";
                Refused::busy(why)
            } else if is_shown(&said.problem, 600) {
                // Its own words where it gave them, such as the disk the task's checkout needs there.
                Refused::new(said.problem.clone())
            } else {
                let why = "The worker could not start the agent. Check the worker log and provider setup.";
                Refused::new(why)
            }));
            if is_taking_up {
                self.lose(on, worker_id, &run_id);
            }
        }
        let why = Refused::new("The worker folder ended.");
        run.files.close(&why);
        run.close_commands(&why);
        run.close_tools();
        for (_, push) in run.pushes.drain() {
            let _ = push.send(Err(why.clone()));
        }
        if let Some(answer) = run.snapshot.take().and_then(|asked| asked.answer) {
            let why = "The agent ended before its changes were received.";
            let _ = answer.send(Err(Refused::new(why)));
        }
        run.exit.settle(Ok(exit));
        // What ran there hears that its worker has it no more, rather than that its folder ended.
        let gone = Refused::new(KEPT_RUN_GONE);
        self.lose_kept(&run_id, if is_gone { &gone } else { &why });
        self.release(on, id, LOST, None);
        Err(Stopped::Over)
    }
}

fn part_of(run: &Run, at: usize, said: wire::AgentRunBytes) -> Result<Next, Failure> {
    let Some(asked) = &run.snapshot else {
        let why = "There is no request for folder changes.";
        return Err(Failure::out_of_turn(why));
    };
    if !asked.is_arriving {
        let why = "The worker sent invalid folder transfer bytes.";
        return Err(Failure::invalid(why));
    }
    Ok(Next::Part(at, said.data))
}

/// Whether a worker's word that a run is ready is one of this run as it was asked for.
fn is_ready(run: &Run, said: &wire::AgentRunReady) -> bool {
    let path = said.workspace_path.as_str();
    let within = format!("{path}/");
    let names: HashSet<_> = said.mcp_commands.iter().map(|one| &one.name).collect();
    let is_name = |name: &str| {
        (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    };
    let is_mcp = |one: &wire::AgentWorkerMcpCommand| {
        is_name(&one.name)
            && is_path(&one.executable)
            && !one.executable.contains(char::is_control)
            && one.executable != path
            && !one.executable.starts_with(&within)
    };
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let skills = match run.needs_skills {
        true => format!("{folder}/.{}.skills", run.assignment.run_id),
        false => String::new(),
    };
    let is_port = match run.tool_port {
        None => said.tools_port == 0,
        Some(_) => (1..=65_535).contains(&said.tools_port),
    };
    // Its task's folder kept there ran no setup again; only a start that opened it as one may say it was kept.
    let is_setup = if run.resumed {
        said.setup.is_none() && !said.kept
    } else if said.kept {
        run.task_folder && said.setup.is_none()
    } else {
        is_set_up(run, said.setup.as_ref())
    };
    run.phase == Phase::Starting
        && run.accept.is_none()
        && is_path(path)
        && is_setup
        && is_set_aside(run, &said.set_aside)
        && said.mcp_commands.iter().all(is_mcp)
        && names.len() <= MOST_MCP
        && names.len() == said.mcp_commands.len()
        && said.skills_path == skills
        && is_port
}

/// Only a task's own folder, opened as it starts, says what it set aside: by the run that did, each once, at most as many for each
/// of its repositories as the worker says.
fn is_set_aside(run: &Run, said: &[wire::AgentSetAside]) -> bool {
    let once: HashSet<_> = said
        .iter()
        .map(|one| (&one.workspace_id, &one.run_id))
        .collect();
    let is_of = |one: &wire::AgentSetAside| {
        is_object_id(&one.commit)
            && is_protocol_id(&one.run_id, "war_")
            && match run.repositories.is_empty() {
                true => one.workspace_id.is_empty(),
                false => run.repositories.contains(&one.workspace_id),
            }
    };
    said.is_empty()
        || (!run.resumed
            && run.task_folder
            && said.len() <= SET_ASIDE_MOST * run.repositories.len().max(1)
            && once.len() == said.len()
            && said.iter().all(is_of))
}

fn is_set_up(run: &Run, said: Option<&wire::AgentWorkspaceSetupResult>) -> bool {
    let Some(said) = said else {
        return !run.needs_setup;
    };
    let is_whole = |code: u32, timed_out: bool, tail: &[u8], most: usize| {
        code <= 255 && tail.len() <= most && (!timed_out || code != 0)
    };
    if !run.needs_setup {
        return false;
    }
    if run.setup_repositories.is_empty() {
        let tail = &said.output_tail;
        return said.repositories.is_empty()
            && is_whole(said.exit_code, said.timed_out, tail, MOST_CHUNK);
    }
    let once: HashSet<_> = said
        .repositories
        .iter()
        .map(|one| &one.workspace_id)
        .collect();
    said.exit_code == 0
        && !said.timed_out
        && said.output_tail.is_empty()
        && said.repositories.len() == run.setup_repositories.len()
        && once.len() == said.repositories.len()
        && said.repositories.iter().all(|one| {
            run.setup_repositories.contains(&one.workspace_id)
                && is_whole(one.exit_code, one.timed_out, &one.output_tail, 192)
        })
}

fn facts_of(run: &Run, said: wire::AgentRunReady) -> Facts {
    let offers = &run.capability;
    let named = |text: String| Some(text).filter(|text| !text.is_empty());
    let set_aside = said.set_aside.into_iter().map(|one| SetAside {
        folder_id: named(one.workspace_id),
        run_id: one.run_id,
        commit: one.commit,
    });
    let result = |code, timed_out, output| SetupResult {
        code,
        timed_out,
        output,
    };
    let setup = said.setup.map(|setup| match setup.repositories.is_empty() {
        true => SetupReport::One(result(setup.exit_code, setup.timed_out, setup.output_tail)),
        false => {
            let each = setup.repositories.into_iter().map(|one| {
                let how = result(one.exit_code, one.timed_out, one.output_tail);
                (one.workspace_id, how)
            });
            SetupReport::Each(each.collect())
        }
    });
    let mcp = said.mcp_commands.into_iter();
    Facts {
        workspace_path: said.workspace_path,
        tool_port: u16::try_from(said.tools_port).ok().filter(|port| *port > 0),
        setup,
        is_kept_folder: said.kept,
        set_aside: set_aside.collect(),
        skills_path: named(said.skills_path),
        local_mcp: mcp.map(|one| (one.name, one.executable)).collect(),
        repositories: run.repositories.clone(),
        offers: Offers {
            index: offers.workspace_index,
            file_reads: offers.file_reads,
            file_parts: offers.file_reads && offers.file_parts,
            file_writes: offers.file_writes,
            folder_files: offers.folder_files,
            ref_puts: offers.ref_puts,
            pushes: run.task_folder,
        },
    }
}

fn folder_of(said: &wire::AgentTaskFolder) -> TaskFolder {
    TaskFolder {
        project_id: said.project_id.clone(),
        folder_id: said.workspace_id.clone(),
    }
}

/// How the teardown a worker ran as it let a task folder go went, as its answer says it: of a folder of a project the keep named, a
/// set's by each repository's folder; none where it says any other, or what no teardown says.
fn torn_of(said: &wire::AgentTaskFolderTorn, project_ids: &HashSet<String>) -> Option<Torn> {
    let (folder, result) = (said.folder.as_ref()?, said.result.as_ref()?);
    let is_folder = |id: &str| is_protocol_id(id, "ws_");
    let repositories = &result.repositories;
    let is_its = project_ids.contains(&folder.project_id)
        && is_folder(&folder.workspace_id)
        && repositories.iter().all(|one| is_folder(&one.workspace_id));
    if !is_its {
        return None;
    }
    let one = |id: &str, code, timed_out, tail: &[u8]| TornRepository {
        folder_id: id.to_owned(),
        code,
        timed_out,
        printed: String::from_utf8_lossy(&tail[tail.len().saturating_sub(MOST_TORN)..])
            .into_owned(),
    };
    let each = repositories.iter();
    let each = each.map(|r| one(&r.workspace_id, r.exit_code, r.timed_out, &r.output_tail));
    let repositories = match repositories.is_empty() {
        true => vec![one(
            &folder.workspace_id,
            result.exit_code,
            result.timed_out,
            &result.output_tail,
        )],
        false => each.collect(),
    };
    Some(Torn {
        folder: folder_of(folder),
        repositories,
    })
}
