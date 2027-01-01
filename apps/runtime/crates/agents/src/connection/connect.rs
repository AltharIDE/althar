//! One connection to one agent over ACP (docs/architecture/03). It negotiates capabilities, starts sessions in the mode
//! it is told (never a bypass mode, ADR-007), runs one turn at a time per session, answers permission requests with the
//! narrowest option that carries out the caller's decision, resumes a turn a rejection stopped, and classifies every
//! failure.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Queue, Scope, Work};
use althar_kit::machine::groups::ASKS;
use althar_kit::machine::groups::StopReport;
use futures_util::future::BoxFuture;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::sync::watch;

use super::background::ASYNC_TASKS;
use super::client::{Client, Listening, Parts};
use super::prompt::Takes;
use super::rpc::{Rpc, closed_error};
use super::session::Session;
use super::start::{Abilities, NewSessionOptions, start};
use super::steering::steers;
use super::wire::{self, Input, Output, Tap};
use super::{Asks, Checkpoint, Decides};
use crate::failures::{AgentError, AgentExited, AgentRequestFailed, AgentStartFailed, Failure};
use crate::processes::{Capture, Exited, Owned, ProcessExit, Processes, SpawnOptions, Told};
use crate::registry::{LaunchSpec, PermissionMeanings};

/// The version of ACP Althar speaks.
const PROTOCOL_VERSION: u64 = 1;

/// How long an agent's process is given to go once asked.
const GRACE: Duration = Duration::from_secs(2);

/// How long what was let go of is given to be closed as the runtime stops.
const LEFT_WITHIN: Duration = Duration::from_secs(10);

/// How the agent is reached.
pub enum Transport {
    /// It runs as a process Althar owns.
    Process {
        /// What it is started by.
        spec: Box<LaunchSpec>,
        /// Where.
        cwd: PathBuf,
        /// External connections are checked again when their reported version changes.
        expected_version: Option<String>,
        /// Hears the raw protocol, numbered, in both directions.
        capture: Option<Capture>,
        /// Hears what the process writes to stderr, for the app's log.
        stderr: Option<Told>,
    },
    /// It runs in this process, at the other end of two streams.
    InProcess {
        /// What it reads.
        input: Input,
        /// What it says.
        output: Output,
    },
    /// It runs on a worker.
    Remote {
        /// What it reads.
        input: Input,
        /// What it says.
        output: Output,
        /// Over once it has gone, with how.
        exited: BoxFuture<'static, ProcessExit>,
        /// Stops it.
        stop: BoxFuture<'static, ()>,
        /// As a process's.
        expected_version: Option<String>,
    },
}

/// What a connection is made with.
pub struct ConnectOptions {
    /// How the agent is reached.
    pub transport: Transport,
    /// Receives folder changes before a remote turn can finish.
    pub checkpoint: Option<Checkpoint>,
    /// Decides a permission request, from the project's rules (docs/architecture/03). It is dropped if the agent
    /// withdraws the request.
    pub on_permission: Decides,
    /// What the agent's permission options mean: the registry's `permissions`.
    pub permissions: PermissionMeanings,
    /// The words that open a failure it says as a message rather than an error: the registry's `failsInText`.
    pub fails_in_text: Option<String>,
    /// Answers a question the agent asks the person. Without it the agent is offered no way to ask (no form
    /// elicitation), so it asks in what it says or decides for itself. It is dropped if the agent withdraws the question
    /// or Althar cancels the turn, and not when the connection closes: a question waits on (ADR-021).
    pub on_question: Option<Asks>,
    /// Told of the agent's process as soon as it runs, before anything is asked of it: a runtime that goes while an agent
    /// is slow to answer has its record already. The connection goes on once it is over, and fails where it fails.
    pub on_spawn: Option<Spawned>,
}

/// Hears of an agent's process as it is started, and why it can't go on.
pub type Spawned = Box<dyn FnOnce(ProcessInfo) -> BoxFuture<'static, Result<(), String>> + Send>;

/// The MCP servers an agent can reach.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct McpTransports {
    /// Over HTTP.
    pub http: bool,
    /// Over server-sent events.
    pub sse: bool,
}

/// What an agent says of itself as it is connected to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    /// Its name.
    pub name: String,
    /// Its version, where it says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The version of ACP it speaks.
    pub protocol_version: u64,
    /// It can load an earlier session.
    pub load_session: bool,
    /// It is told when a session closes.
    pub close_session: bool,
    /// It says it accepts input during a turn (an extension some agents advertise in `_meta`).
    pub steering: bool,
    /// The servers it takes.
    pub mcp: McpTransports,
    /// How it can be signed in.
    pub auth_methods: Vec<String>,
    /// It takes images in a prompt (ACP's `promptCapabilities.image`); without it, a prompt is text only.
    pub images: bool,
    /// It takes a file's words in a prompt (ACP's `promptCapabilities.embeddedContext`); without it, a file goes as a link
    /// alone.
    pub embedded_context: bool,
}

impl AgentInfo {
    fn of(initialized: &Value) -> Self {
        let at = |path: &str| initialized.pointer(path);
        let said = |path: &str| at(path).and_then(Value::as_str).map(str::to_owned);
        let is = |path: &str| at(path) == Some(&Value::Bool(true));
        let methods = at("/authMethods").and_then(Value::as_array);
        let methods = methods.into_iter().flatten();
        let closes = at("/agentCapabilities/sessionCapabilities/close");
        Self {
            name: said("/agentInfo/name").unwrap_or_else(|| "unknown".to_owned()),
            version: said("/agentInfo/version"),
            protocol_version: at("/protocolVersion")
                .and_then(Value::as_u64)
                .unwrap_or_default(),
            load_session: is("/agentCapabilities/loadSession"),
            close_session: closes.is_some_and(|closes| !closes.is_null()),
            steering: steers(initialized),
            mcp: McpTransports {
                http: is("/agentCapabilities/mcpCapabilities/http"),
                sse: is("/agentCapabilities/mcpCapabilities/sse"),
            },
            auth_methods: methods
                .filter_map(|method| Some(method.get("id")?.as_str()?.to_owned()))
                .collect(),
            images: is("/agentCapabilities/promptCapabilities/image"),
            embedded_context: is("/agentCapabilities/promptCapabilities/embeddedContext"),
        }
    }

    fn abilities(&self) -> Abilities {
        Abilities {
            takes: Takes {
                images: self.images,
                embedded_context: self.embedded_context,
            },
            steering: self.steering,
            closes: self.close_session,
        }
    }
}

/// What Althar tells an agent it can do.
fn initialize(asks: bool) -> Value {
    let mut can = Map::new();
    // A way to ask only where someone answers: without it Claude Code turns AskUserQuestion off.
    if asks {
        can.insert("elicitation".to_owned(), json!({ "form": {} }));
    }
    // What the agent says of itself, such as a command stopped, as a notice rather than in its own words. Its context
    // compacting as a lifecycle of its own, with the summary it keeps, rather than a tool call or a notice.
    can.insert(
        "session".to_owned(),
        json!({ "notices": {}, "compaction": {} }),
    );
    let air = json!({ "version": 1, "capabilities": ["sessionFailure", ASYNC_TASKS] });
    let meta = json!({ "jetbrains": { "air": air }, "terminal_output_delta": true });
    can.insert("_meta".to_owned(), meta);
    json!({ "protocolVersion": PROTOCOL_VERSION, "clientCapabilities": can })
}

/// An agent's process, as the connection to it knows it.
#[derive(Clone, Debug)]
pub struct ProcessInfo {
    /// The pid it was started as.
    pub pid: u32,
    /// When the system says it started.
    pub os_started_at: Option<String>,
    /// A digest of the environment it started with.
    pub environment_digest: String,
    /// Its temporary folder, which `$TMPDIR`, `$TMP` and `$TEMP` name in its commands, where its launch made it one of
    /// its own.
    pub temp: Option<PathBuf>,
    stopped: watch::Receiver<Option<StopReport>>,
}

impl ProcessInfo {
    /// Over once the connection has stopped the process and all it started, with what it took: none where it was killed
    /// with Althar's own work.
    pub async fn stopped(&self) -> Option<StopReport> {
        let mut stopped = self.stopped.clone();
        *stopped.wait_for(Option::is_some).await.ok()?
    }
}

/// How an agent goes, to hold apart from its connection.
#[derive(Clone, Debug)]
pub struct Closed(watch::Receiver<Option<ProcessExit>>);

impl Closed {
    /// Over once the agent's process exits, or, of one with none, its connection closes.
    pub async fn wait(&self) -> ProcessExit {
        let mut gone = self.0.clone();
        let exit = gone.wait_for(Option::is_some).await;
        exit.ok().and_then(|exit| exit.clone()).unwrap_or_default()
    }
}

/// Where connections are made, and what one let go of without being closed is closed by.
#[derive(Clone)]
pub struct Connector {
    processes: Processes,
    leaving: Arc<Leaving>,
}

struct Leaving {
    background: Background,
    /// Longer than any connection: questions wait in it, and what was let go of is closed in it.
    scope: Arc<Scope>,
    works: Mutex<Vec<Work<()>>>,
}

impl Leaving {
    fn closes(&self, held: Held) {
        // Outside a runtime nothing can be asked of the agent: its process, dropped, is killed with all it started.
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let closing = async move {
            held.close().await;
        };
        let name = "closing an agent's connection";
        let work = self.background.fork(name, &self.scope, closing);
        let mut works = self.works.lock().unwrap_or_else(PoisonError::into_inner);
        works.retain(|work| !work.is_finished());
        works.push(work);
    }
}

impl Connector {
    /// Connections to agents whose processes `processes` starts.
    pub fn new(processes: &Processes) -> Self {
        Self {
            processes: processes.clone(),
            leaving: Arc::new(Leaving {
                background: processes.background().clone(),
                scope: Arc::new(Scope::new()),
                works: Mutex::default(),
            }),
        }
    }

    /// Waits, for a time, for the connections that were let go of to be closed, then lets everything of this go: the
    /// runtime stops.
    pub async fn close(&self) {
        let works = std::mem::take(
            &mut *self
                .leaving
                .works
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let over = async {
            for work in works {
                work.join().await;
            }
        };
        tokio::select! {
            () = over => {}
            () = self.leaving.background.clock().sleep(LEFT_WITHIN) => {}
        }
        self.leaving.scope.close().await;
    }

    /// Connects to an agent. Cut short, or where the agent can't be used, nothing of it is left running.
    pub async fn connect(&self, options: ConnectOptions) -> Result<Connection, AgentError> {
        let reached = self.reach(options.transport).await?;
        let background = &self.leaving.background;
        let out = Queue::unbounded();
        let rpc = Rpc::new(out.clone());
        let (gone, going) = watch::channel(None);
        let client = Client::new(Parts {
            background: background.clone(),
            rpc: rpc.clone(),
            asking: self.leaving.scope.clone(),
            permissions: options.permissions,
            fails_in_text: options.fails_in_text,
            on_permission: options.on_permission,
            on_question: options.on_question,
            checkpoint: options.checkpoint,
            gone: going.clone(),
            exits: reached.exits(),
            stderr: reached.owned.as_ref().map(Owned::stderr_tail),
        });
        let Reached {
            input,
            output,
            owned,
            exited,
            stop,
            expected_version,
            capture,
        } = reached;
        let work = &client.work;
        let ended = rpc.clone();
        let going_away = async move {
            let exit = match exited {
                Going::Process(exited) => exited.wait().await,
                Going::Remote(exited) => exited.await,
                Going::Stream => {
                    ended.closed().await;
                    ProcessExit::default()
                }
            };
            gone.send_replace(Some(exit));
        };
        background.run("an agent's exit", work, |_| going_away);
        let tap = Tap::new(capture);
        let hears = Arc::new(Listening(client.clone()));
        let reads = wire::read(output, tap.clone(), rpc.clone(), out.clone(), hears);
        background.run("reading an agent", work, |_| reads);
        background.run("writing to an agent", work, |looping| async move {
            // Over with the connection, its queue shut down.
            let _ = wire::write(looping, input, tap, rpc, out).await;
        });
        let (stopping, stopped) = watch::channel(None);
        let process = owned.as_ref().map(|owned| ProcessInfo {
            pid: owned.pid,
            os_started_at: owned.os_started_at.clone(),
            environment_digest: owned.environment_digest.clone(),
            temp: owned.temp().map(Into::into),
            stopped,
        });
        // Held from here on, so whatever ends this closes it.
        let mut connection = Connection {
            info: AgentInfo::of(&Value::Null),
            process,
            closed: Closed(going),
            held: Some(Held {
                client: client.clone(),
                owned,
                stop: Mutex::new(stop),
                stopping,
                closes: false,
            }),
            leaving: self.leaving.clone(),
        };
        if let (Some(told), Some(process)) = (options.on_spawn, connection.process.clone())
            && let Err(reason) = told(process).await
        {
            connection.close().await;
            let command = "The agent".to_owned();
            return Err(AgentError::StartFailed(AgentStartFailed {
                command,
                reason,
            }));
        }
        let asked = initialize(client.on_question.is_some());
        match client.call("initialize", asked).await {
            Ok(initialized) => connection.info = AgentInfo::of(&initialized),
            Err(error) => {
                connection.close().await;
                return Err(error);
            }
        }
        if let Some(held) = &mut connection.held {
            held.closes = connection.info.close_session;
        }
        if expected_version.is_some() && connection.info.version != expected_version {
            connection.close().await;
            let changed =
                "This agent changed version. Check its compatibility again in Settings → Agents.";
            return Err(AgentError::RequestFailed(AgentRequestFailed {
                method: "initialize".to_owned(),
                failure: Failure::InvalidRequest,
                message: changed.to_owned(),
                resets_at: None,
                raw: None,
            }));
        }
        Ok(connection)
    }

    async fn reach(&self, transport: Transport) -> Result<Reached, AgentError> {
        Ok(match transport {
            Transport::Process {
                spec,
                cwd,
                expected_version,
                capture,
                stderr,
            } => {
                let options = SpawnOptions {
                    stderr,
                    stop_with_owner: false,
                    // An agent and all it starts, its builds and tests, run in the background: Althar's window, and the
                    // person's other apps, first.
                    background: self.processes.agents_behind(),
                    in_full: None,
                };
                let mut owned = self.processes.spawn(&spec, &cwd, options).await?;
                let (input, output): (Input, Output) = match owned.take_stdio() {
                    Some((input, output)) => (Box::new(input), Box::new(output)),
                    None => (Box::new(tokio::io::sink()), Box::new(tokio::io::empty())),
                };
                Reached {
                    input,
                    output,
                    exited: Going::Process(owned.exited()),
                    owned: Some(owned),
                    stop: None,
                    expected_version,
                    capture,
                }
            }
            Transport::InProcess { input, output } => Reached {
                input,
                output,
                exited: Going::Stream,
                owned: None,
                stop: None,
                expected_version: None,
                capture: None,
            },
            Transport::Remote {
                input,
                output,
                exited,
                stop,
                expected_version,
            } => Reached {
                input,
                output,
                exited: Going::Remote(exited),
                owned: None,
                stop: Some(stop),
                expected_version,
                capture: None,
            },
        })
    }
}

/// How an agent says it has gone.
enum Going {
    Process(Exited),
    Remote(BoxFuture<'static, ProcessExit>),
    /// Its stream ends.
    Stream,
}

/// An agent reached, whatever by.
struct Reached {
    input: Input,
    output: Output,
    owned: Option<Owned>,
    exited: Going,
    stop: Option<BoxFuture<'static, ()>>,
    expected_version: Option<String>,
    capture: Option<Capture>,
}

impl Reached {
    fn exits(&self) -> bool {
        !matches!(self.exited, Going::Stream)
    }
}

/// What a connection holds until it is closed.
struct Held {
    client: Arc<Client>,
    owned: Option<Owned>,
    /// In a lock only so a connection can be shared: it is awaited once, as it closes.
    stop: Mutex<Option<BoxFuture<'static, ()>>>,
    stopping: watch::Sender<Option<StopReport>>,
    /// The agent is told when a session closes.
    closes: bool,
}

impl Held {
    /// Closes the sessions still open, then the connection, then stops the agent and all it started.
    async fn close(self) -> Option<StopReport> {
        self.client.release_all(self.closes).await;
        self.client.rpc.close(closed_error());
        // Where it can't be asked to stop (Windows), its input's end asks it: otherwise every stop waits its grace out, and
        // what is known once it has gone, as the models an agent lists, comes that much later.
        if !ASKS {
            self.client.rpc.hangs_up();
        }
        let report = match self.owned {
            Some(owned) => Some(owned.stop(GRACE).await),
            None => None,
        };
        let stop = self.stop.into_inner();
        if let Some(stop) = stop.unwrap_or_else(PoisonError::into_inner) {
            stop.await;
        }
        self.stopping.send_replace(report);
        self.client.work.close().await;
        report
    }
}

/// A connection to an agent. Let go of without being closed, it is closed all the same, behind whoever let it go.
pub struct Connection {
    info: AgentInfo,
    process: Option<ProcessInfo>,
    closed: Closed,
    held: Option<Held>,
    leaving: Arc<Leaving>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(held) = self.held.take() {
            self.leaving.closes(held);
        }
    }
}

impl Connection {
    /// What the agent says of itself.
    pub fn info(&self) -> &AgentInfo {
        &self.info
    }

    /// The agent's process, when it runs as one.
    pub fn process(&self) -> Option<&ProcessInfo> {
        self.process.as_ref()
    }

    /// How the agent goes, once its process exits or its connection closes.
    pub fn closed(&self) -> Closed {
        self.closed.clone()
    }

    /// Starts a session. One that fails to start is closed at once.
    pub async fn new_session(&self, options: NewSessionOptions) -> Result<Session, AgentError> {
        let Some(held) = &self.held else {
            return Err(AgentError::Exited(AgentExited::default()));
        };
        start(&held.client, self.info.abilities(), options).await
    }

    /// Closes it: its sessions first, then the agent, stopped with all it started. Cut short, it is closed all the same.
    /// How stopping its process went, where it has one.
    pub async fn close(mut self) -> Option<StopReport> {
        let held = self.held.take()?;
        let (told, report) = tokio::sync::oneshot::channel();
        let closing = async move {
            let _ = told.send(held.close().await);
        };
        let background = &self.leaving.background;
        let name = "closing an agent's connection";
        background.fork(name, &self.leaving.scope, closing);
        report.await.ok().flatten()
    }
}
