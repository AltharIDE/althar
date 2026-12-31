//! A worker's side of its agent stream, as the pool sees it (packages/worker-protocol/tests/agentRuns): the frames it sends and
//! those the workspace says back, the ledger a real one. No TLS and no gRPC, which `tests/` has; and time is the test's own.

mod commands;
mod folders;
mod kept;
mod runs;
mod workers;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use bytes::Bytes;
use futures_util::StreamExt;
use prost::Message;
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::{Code, Status};

use crate::ledger::{Ledger, LedgerError, Run as Assignment};
use crate::peer::Peer;
use crate::protocol::wire::{self, agent_home_frame as said, agent_worker_frame as says};
use crate::runs::outbox::{Frames, Outbox};
use crate::runs::pool::{Home as Comes, KeepsRuns, Options, Pool, Wants};
use crate::runs::process::Process;
use crate::runs::receive;
use crate::runs::starts::{Opens, Placement};

const PATH: &str = "/private/worker/workspaces/task";

fn id(prefix: &str, digit: char) -> String {
    format!("{prefix}_{}", digit.to_string().repeat(32))
}

fn project() -> String {
    id("proj", '3')
}

fn folder() -> String {
    id("ws", '4')
}

fn commit(digit: char) -> String {
    digit.to_string().repeat(40)
}

/// What takes up what its workers kept, as each test says.
#[derive(Default)]
struct Keeps {
    wants: Mutex<Option<Wants>>,
    taken: Mutex<Vec<Process>>,
    lost: Mutex<Vec<String>>,
    comes: Mutex<Option<Comes>>,
}

impl KeepsRuns for Keeps {
    fn wants(&self, _: &str, _: &Assignment) -> Wants {
        self.wants.lock().unwrap().clone().unwrap_or(Wants::Nothing)
    }

    fn taken(&self, _: &str, _: &Assignment, process: Process) {
        self.taken.lock().unwrap().push(process);
    }

    fn lost(&self, _: &str, run_id: &str) -> Result<(), LedgerError> {
        self.lost.lock().unwrap().push(run_id.to_owned());
        Ok(())
    }

    fn bring_back(&self, _: &str, _: &str) -> Option<Comes> {
        self.comes.lock().unwrap().take()
    }
}

struct Home {
    _profile: TempDir,
    ledger: Ledger,
    background: Background,
    scope: Scope,
    pool: Pool,
    worker_id: String,
    peer: Peer,
    connected: Arc<Mutex<Vec<bool>>>,
}

impl Home {
    fn new() -> Self {
        Self::with(|_| {})
    }

    fn with(change: impl FnOnce(&mut Options)) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let clock = SystemClock::shared();
        let ledger = Ledger::open(profile.path(), &id("home", '5'), clock.clone()).unwrap();
        let certificate = "a".repeat(64);
        let worker_id = ledger.enroll(&certificate, Some(&project())).unwrap();
        let (background, scope) = (Background::new(clock), Scope::new());
        let home_id = id("home", '5').into();
        let mut options = Options::new(home_id, ledger.clone(), background.clone());
        options.takes_kept_runs = false;
        let connected = Arc::new(Mutex::new(Vec::new()));
        let told = connected.clone();
        options.connects = Some(Arc::new(move |_, on| told.lock().unwrap().push(on)));
        change(&mut options);
        Self {
            pool: Pool::new(options, &scope),
            peer: Peer::known(&certificate),
            _profile: profile,
            ledger,
            background,
            scope,
            worker_id,
            connected,
        }
    }

    /// A stream of the worker's, its hello not yet said.
    fn stream(&self) -> Call {
        let (says, frames) = mpsc::unbounded_channel();
        let (out, heard) = Outbox::new();
        let served = receive::serve(
            self.pool.clone(),
            self.peer.clone(),
            UnboundedReceiverStream::new(frames),
            out,
        );
        self.background
            .run("a worker's agent stream", &self.scope, |_| served);
        Call { says, heard }
    }

    fn hello(&self) -> wire::AgentWorkerHello {
        wire::AgentWorkerHello {
            worker_id: self.worker_id.clone(),
            version: 2,
            capabilities: vec![wire::AgentWorkerCapability {
                project_id: project(),
                provider_id: "codex".to_owned(),
                workspace_setup: true,
                managed_commands: true,
                managed_preview: true,
                workspace_sets: true,
                helper_agents: true,
                skill_files: true,
                helper_skill_files: true,
                helper_checkouts: true,
                file_reads: true,
                workspace_index: true,
                file_writes: true,
                many_commands: true,
                terminals: true,
                folder_files: true,
                folder_runs: true,
                ref_puts: true,
                kept_helpers: true,
                file_parts: true,
            }],
            journal_id: id("wjn", '6'),
            side_by_side: true,
            connection_id: id("wcn", '7'),
            keeps_history: true,
            fetches_from_code_host: true,
            keeps_task_folders: true,
            brings_home: true,
            ..Default::default()
        }
    }

    /// As a worker a version behind says hello: one stream, a run at a time, its agent the run's own.
    fn older(&self) -> wire::AgentWorkerHello {
        wire::AgentWorkerHello {
            version: 1,
            side_by_side: false,
            connection_id: String::new(),
            ..self.hello()
        }
    }

    async fn greeted(&self, hello: wire::AgentWorkerHello) -> Call {
        let mut call = self.stream();
        call.send(says::Payload::Hello(hello));
        call.until(|frame| matches!(frame, said::Payload::Hello(_)))
            .await;
        call
    }

    async fn connected(&self) -> Call {
        self.greeted(self.hello()).await
    }

    fn placement(provider_id: &str) -> Placement {
        Placement {
            project_id: project(),
            provider_id: provider_id.to_owned(),
            folder_id: folder(),
        }
    }

    /// Asks for a run, and waits for its start to be said on the stream.
    async fn starting(
        &self,
        call: &mut Call,
        provider_id: &str,
        opens: Opens,
    ) -> (Starting, wire::AgentRunStart) {
        let (pool, worker_id) = (self.pool.clone(), self.worker_id.clone());
        let placement = Self::placement(provider_id);
        let starting = async move { pool.start(&worker_id, &placement, opens).await };
        let mut starting: Starting = Box::pin(starting);
        let start = tokio::select! {
            biased;
            refused = &mut starting => panic!("{:?}", refused.map(|_| "ready")),
            start = call.until(|frame| matches!(frame, said::Payload::Start(_))) => start,
        };
        let said::Payload::Start(start) = start else {
            unreachable!()
        };
        (starting, start)
    }

    /// A task's folder open on the worker, with no agent of its own.
    async fn opened(&self, call: &mut Call) -> Process {
        let (starting, start) = self.starting(call, "", keeping()).await;
        call.ready(&start.run_id);
        starting.await.unwrap()
    }
}

type Starting =
    std::pin::Pin<Box<dyn Future<Output = Result<Process, crate::runs::settled::Refused>> + Send>>;

fn keeping() -> Opens {
    Opens {
        keep: true,
        task_folder: true,
        ..Opens::default()
    }
}

struct Call {
    says: mpsc::UnboundedSender<Result<Bytes, Status>>,
    heard: Frames,
}

impl Call {
    fn send(&self, payload: says::Payload) {
        let payload = Some(payload);
        let frame = wire::AgentWorkerFrame { payload }.encode_to_vec();
        // The stream may have ended.
        let _ = self.says.send(Ok(frame.into()));
    }

    fn ready(&self, run_id: &str) {
        self.send(says::Payload::Ready(wire::AgentRunReady {
            run_id: run_id.to_owned(),
            workspace_path: PATH.to_owned(),
            ..Default::default()
        }));
    }

    fn exits(&self, run_id: &str, outcome: wire::AgentRunOutcome, exit_code: Option<u32>) {
        self.send(says::Payload::Exit(wire::AgentRunExit {
            run_id: run_id.to_owned(),
            outcome: outcome.into(),
            exit_code,
            ..Default::default()
        }));
    }

    fn beats(&self, sequence: u32) {
        self.send(says::Payload::Heartbeat(wire::AgentWorkerHeartbeat {
            sequence,
            ..Default::default()
        }));
    }

    /// The next thing the workspace says; none once it ended the stream.
    async fn next(&mut self) -> Option<Result<said::Payload, Status>> {
        // As long as anything here may take, in the test's own time.
        let heard = tokio::time::timeout(Duration::from_hours(3), self.heard.next()).await;
        let heard = heard.expect("the workspace says nothing more")?;
        Some(heard.map(|bytes| {
            wire::AgentHomeFrame::decode(bytes)
                .unwrap()
                .payload
                .unwrap()
        }))
    }

    /// The next thing it says of a kind, what comes before let go.
    async fn until(&mut self, is_it: impl Fn(&said::Payload) -> bool) -> said::Payload {
        loop {
            match self.next().await {
                Some(Ok(frame)) if is_it(&frame) => return frame,
                Some(Ok(_)) => {}
                ended => panic!("the stream ended: {ended:?}"),
            }
        }
    }

    /// How the stream ends, what comes before let go.
    async fn ends(&mut self) -> Option<(Code, String)> {
        loop {
            match self.next().await {
                Some(Ok(_)) => {}
                Some(Err(status)) => return Some((status.code(), status.message().to_owned())),
                None => return None,
            }
        }
    }

    async fn fails(&mut self, code: Code, message: &str) {
        assert_eq!(self.ends().await, Some((code, message.to_owned())));
    }
}

/// The next frame of a kind, as what it carries.
macro_rules! hears {
    ($call:expr, $kind:ident) => {
        match $call
            .until(|frame| {
                matches!(
                    frame,
                    crate::protocol::wire::agent_home_frame::Payload::$kind(_)
                )
            })
            .await
        {
            crate::protocol::wire::agent_home_frame::Payload::$kind(said) => said,
            _ => unreachable!(),
        }
    };
}
use hears;

/// Lets what was begun go as far as it can now.
async fn settles() {
    tokio::time::sleep(Duration::from_millis(5)).await;
}

fn sha(bytes: &[u8]) -> Vec<u8> {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .to_vec()
}
