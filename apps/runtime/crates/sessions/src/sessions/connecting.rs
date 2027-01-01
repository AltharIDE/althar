//! One try at starting an agent and its session (`connectOnce`, packages/runtime/src/sessions/sessionConnections.ts): what
//! it is given worked out, its process recorded before it is spawned, its session set up in the mode Althar holds it to,
//! and its model and effort set. One that fails leaves nothing running and says why; whether it is made again is
//! `starting_over`'s.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use althar_agents::connection::{
    ConnectOptions, Connection, Decides, McpServer, NewSessionOptions, ProcessInfo, Refusals,
    Session, SessionEvent, Spawned, Transport,
};
use althar_agents::failures::{AgentError, AgentRequestFailed, AgentStartFailed, Failure};
use althar_agents::registry::{Agent, LaunchSpec, SessionOptions, SkillsVia};
use althar_agents::system::Variables;
use althar_kit::background::{Latch, Listening};
use althar_rt_place::agents::accounts::Account;
use althar_rt_place::agents::reaching::Start;
use althar_rt_place::policy::permissions::{Reach, RequestContext, Role};
use althar_rt_place::policy::questions::AskContext;
use althar_rt_store::ActError;
use althar_rt_store::missing_mcp::LeftOut;
use althar_tools::access::Access;
use althar_tools::catalog;
use althar_tools::server::{Granted, Prepare};
use althar_wire::generated::ToolRole;

use super::calls::StartCall;
use super::errors::{SessionError, SessionFailed};
use super::keeping::{Launching, process_runs};
use super::laid_skills::LaidSkills;
use super::loading::Loaded;
use super::on_worker::{AtWorker, BringsBack, There, Unfinished, start_within};
use super::outfitting::{FitFailed, Fitted, SkillsGiven};
use super::ports::ForSession;
use super::running::Holds;
use super::{Core, locked};
use crate::never_started::Unstarted as NotYet;
use crate::state::limits::SESSION_START_TIMEOUT;
use crate::state::options::{held_for, option_value};
use crate::state::thread::ThreadContext;

/// A session being started: its row is there already.
#[derive(Clone)]
pub(super) struct Connecting {
    pub loaded: Loaded,
    pub session_id: String,
    pub agent: Arc<Agent>,
    pub account: Account,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Connecting {
    pub fn thread(&self) -> &ThreadContext {
        &self.loaded.thread
    }

    /// Its session as one that hasn't started, should it never.
    pub fn unstarted(&self) -> NotYet {
        let thread = self.thread();
        NotYet {
            project_id: thread.project_id().to_owned(),
            thread_id: thread.thread_id().to_owned(),
            session_id: self.session_id.clone(),
            agent_id: self.agent.id.clone(),
            agent_name: self.agent.name.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
        }
    }
}

/// A session whose agent runs, that hasn't taken its thread yet: `activate` makes it take it, or `discard` lets go of it.
pub(super) struct Connected {
    pub connecting: Connecting,
    pub holds: Holds,
    pub session: Session,
    /// What it says between turns, from its making on.
    pub events: Listening<SessionEvent>,
    pub tools: Granted,
    pub request: RequestContext,
    /// What its sandbox lets through from the start, which its brief says.
    pub up_front: Option<Reach>,
}

/// Why a try didn't give a session.
pub(super) enum Unstarted {
    /// Its thread's stop came first.
    CalledOff,
    /// It took longer than a start may.
    TimedOut(Duration),
    /// Another run took its worker first, as the worker says why.
    Taken(String),
    Agent(AgentError),
    /// Every model its agent has is off (ADR-015).
    SwitchedOff(Box<SessionFailed>),
    /// Althar couldn't work out what to start it with.
    Fit(FitFailed),
}

impl From<AgentError> for Unstarted {
    fn from(error: AgentError) -> Self {
        Self::Agent(error)
    }
}

/// A try that failed, as what is said of it needs it.
pub(super) struct Failed {
    pub why: Unstarted,
    /// The record of the process it was started as.
    pub process_id: Option<String>,
    /// The program Althar brings for it isn't there, or of another version: what it is missing.
    pub program: Option<String>,
    /// What its launch's environment held, for a look at its program again.
    pub launched: Variables,
    /// It drives the person's own copy, not the one Althar brings.
    pub own_copy: bool,
    /// The worker it was to start on, as the person knows it.
    pub worker: Option<String>,
}

fn start_failed(agent: &Agent, reason: impl Into<String>) -> Unstarted {
    Unstarted::Agent(AgentError::StartFailed(AgentStartFailed {
        command: agent.name.clone(),
        reason: reason.into(),
    }))
}

/// The process an agent is about to be started as; none where it is reached another way.
fn launching_of(transport: &Transport) -> Option<Launching> {
    let Transport::Process { spec, .. } = transport else {
        return None;
    };
    Some(Launching {
        purpose: "agent",
        command: spec.command.clone(),
        args: spec.args.clone(),
    })
}

/// The process an agent is started as, from the moment it runs.
#[derive(Default)]
struct ItsProcess {
    process: Mutex<Option<ProcessInfo>>,
    /// Open once it is known, or there is none to know.
    known: Latch,
    /// Why it couldn't be recorded, where it couldn't.
    unkept: Mutex<Option<ActError>>,
}

/// What its launch's environment holds of what an adapter reads of Althar's: `spec` over what it inherits.
fn launch_env(spec: &LaunchSpec, parent: &Variables) -> Variables {
    let mut env = Variables::default();
    for name in &spec.inherit_env {
        if let Some(value) = parent.get(name) {
            env.set(name, value);
        }
    }
    env.with(&spec.env)
}

impl Core {
    /// Why the program Althar brings for the agent can't run, asked as a launch now would be: one that names a copy
    /// downloaded since is the one its adapter drives, so a look again while it arrives sees it as soon as it is there.
    pub(super) fn program_problem(&self, agent: &Agent, launched: &Variables) -> Option<String> {
        let driven_by = agent.cli.as_ref().and_then(|cli| cli.driven_by.as_deref());
        let mut env = Variables::default();
        if let Some(name) = driven_by {
            let now = agent.launch().ok();
            if let Some(copy) = now.as_ref().and_then(|spec| spec.env.get(name)) {
                env.set(name, copy);
            }
        }
        agent.program_problem(&env.with(launched))
    }

    /// Whether the launch drives a copy of the person's own: one Althar downloaded is kept under its agents' folder, and is
    /// Althar's to put right.
    fn drives_own(&self, agent: &Agent, launched: &Variables) -> bool {
        let driven_by = agent.cli.as_ref().and_then(|cli| cli.driven_by.as_deref());
        let driven = driven_by.and_then(|name| launched.get(name));
        driven.is_some_and(|copy| {
            let kept = self.programs.as_deref();
            !kept.is_some_and(|kept| Path::new(copy).starts_with(kept))
        })
    }

    /// Althar's tools for the session's role: the coordinator's plan tasks; a lead's and a reviewer's report their step.
    fn grant(&self, connecting: &Connecting, prepare: Option<Prepare>) -> Result<Granted, String> {
        let thread = connecting.thread();
        let access = Access {
            role: match thread.tool_role() {
                ToolRole::Coordinator => catalog::Role::Coordinator,
                ToolRole::Lead => catalog::Role::Lead,
                ToolRole::Reviewer => catalog::Role::Reviewer,
            },
            project_id: thread.project_id().to_owned(),
            thread_id: thread.thread_id().to_owned(),
            session_id: connecting.session_id.clone(),
            task_id: thread.task_id().map(str::to_owned),
            turn: None,
        };
        self.tools
            .grant(access, prepare)
            .map_err(|error| error.to_string())
    }

    /// Records the process about to be started, where there is one.
    async fn launching(
        &self,
        connecting: &Connecting,
        launching: Option<Launching>,
    ) -> Result<Option<String>, ActError> {
        let Some(launching) = launching else {
            return Ok(None);
        };
        let keeper = self.keeper.clone();
        let project = connecting.thread().project_id().to_owned();
        let session = connecting.session_id.clone();
        let kept = self.ledger.write(None, move |writing| {
            Ok::<_, ActError>(Some(
                keeper.launching(writing, &project, &session, launching)?,
            ))
        });
        kept.await
    }

    /// Starts the agent and its session once.
    pub(super) async fn connect_once(
        &self,
        connecting: &Connecting,
        call: &StartCall,
    ) -> Result<Result<Connected, Failed>, SessionError> {
        let agent = &connecting.agent;
        let at = self.placed(connecting).await?;
        // An agent here uses its account's home; a worker, its own sign-in.
        if at.is_none() {
            self.agents.prepare(&connecting.account).await;
        }
        let given = self.skills_for(connecting).await;
        let laid = LaidSkills::of(self, given.skills.clone());
        let mut failed = Failed {
            why: Unstarted::CalledOff,
            process_id: None,
            program: None,
            launched: Variables::default(),
            own_copy: false,
            worker: at.as_ref().map(|at| at.name.clone()),
        };
        let fitted = match self.fit(connecting, &given, at.as_ref()).await {
            Ok(fitted) => fitted,
            Err(FitFailed::Act(error)) => {
                laid.away().await;
                return Err(error.into());
            }
            Err(why) => {
                laid.away().await;
                failed.why = Unstarted::Fit(why);
                return Ok(Err(failed));
            }
        };
        let transport = match &at {
            Some(_) => None,
            None => {
                let start = Start {
                    cwd: connecting.thread().cwd().to_owned(),
                    env: fitted.env.clone(),
                    options: fitted.launch.clone(),
                    processes: self.natives_of(connecting),
                };
                match self.agents.reach(agent.clone(), start).await {
                    Ok(transport) => Some(transport),
                    Err(none) => {
                        laid.away().await;
                        failed.why = start_failed(agent, none.to_string());
                        return Ok(Err(failed));
                    }
                }
            }
        };
        if let Some(Transport::Process { spec, .. }) = &transport {
            let launched = launch_env(spec, &self.environment);
            failed.own_copy = self.drives_own(agent, &launched);
            // The program Althar brings for it, there and of the version its adapter needs, before it is spawned.
            failed.program = self.program_problem(agent, &launched);
            failed.launched = launched;
        }
        failed.process_id = match self
            .launching(connecting, transport.as_ref().and_then(launching_of))
            .await
        {
            Ok(process) => process,
            Err(error) => {
                laid.away().await;
                return Err(error.into());
            }
        };
        let up_front = match &at {
            Some(_) => None,
            None => self.up_front_for(connecting, &fitted).await,
        };
        let options = self.options_of(connecting, &fitted, up_front.as_ref());
        let mut request = fitted.request.clone();
        // What says how a sandbox holds describes the computer it runs on: this one, not a worker.
        if at.is_none() {
            request.sandbox = self.hold_of(connecting, &fitted, &options).await;
        }
        if let Some(program) = &failed.program {
            failed.why = start_failed(agent, program.clone());
            laid.away().await;
            return Ok(Err(failed));
        }
        let decides = Late::of(self.permissions.decides(request.clone()));
        // The connection stays here while its session is set up, so a start cut short closes it before anything is said.
        let mut made = None;
        let mut there = None;
        let (unfinished, brings) = (Unfinished::default(), BringsBack::default());
        let spawned = Arc::new(ItsProcess::default());
        let on_spawn = failed.process_id.clone();
        let on_spawn = on_spawn.map(|id| self.keeps_process(id, spawned.clone()));
        if on_spawn.is_none() {
            spawned.known.open();
        }
        let setting_up = async {
            if call.is_off() {
                return Err(Unstarted::CalledOff);
            }
            if fitted.holding.untrusted && agent.untrusted_repositories == Some(false) {
                return Err(not_for_untrusted());
            }
            let prepare = at
                .as_ref()
                .and_then(|at| self.brings_back(connecting, at, &brings));
            let tools = self
                .grant(connecting, prepare)
                .map_err(|error| start_failed(agent, error))?;
            let transport = match (&at, transport) {
                (None, Some(transport)) => transport,
                (Some(at), _) => {
                    let started = self.starts_there(connecting, at, &given, &unfinished);
                    let (transport, started) = Box::pin(started).await?;
                    there.insert(started).brings_by(&brings);
                    transport
                }
                (None, None) => return Err(start_failed(agent, "There is no way to it.")),
            };
            let folder = given.skills.as_ref();
            let folder = folder.map(|skills| skills.folder.to_string_lossy().into_owned());
            let skills = match &there {
                Some(there) => there.skills_path.clone(),
                None => folder,
            };
            let options = SessionOptions {
                skills: skills.clone(),
                ..options.clone()
            };
            let meta = agent.session_meta(fitted.holding.role(), &options);
            let start = SettingUp {
                connecting,
                fitted: &fitted,
                skills,
                request: &request,
                decides: &decides,
                meta,
            };
            let on = at.as_ref().zip(there.as_mut());
            let (session, lacks) = self
                .set_up(start, transport, on_spawn, &tools, &mut made, on)
                .await?;
            Ok::<_, Unstarted>((session, tools, lacks))
        };
        let clock = self.background.clock();
        let within = match &at {
            Some(_) => start_within(connecting.thread()),
            None => SESSION_START_TIMEOUT,
        };
        // Cut only once its process is known, which it soon is: what it started is waited for as it stops.
        let off = async {
            call.off().await;
            spawned.known.wait().await;
        };
        let started = tokio::select! {
            biased;
            () = off => Err(Unstarted::CalledOff),
            started = setting_up => started,
            () = clock.sleep(within) => Err(Unstarted::TimedOut(within)),
        };
        let ((session, events), tools, lacks, connection) = match (started, made) {
            (Ok((session, tools, lacks)), Some(connection)) => (session, tools, lacks, connection),
            (started, connection) => {
                if let Some(connection) = connection {
                    connection.close().await;
                }
                drop(there);
                // Its folder didn't open after all: a setup said to be under way there is said to have stopped.
                let says = locked(&unfinished).take();
                if let Some(says) = says {
                    says.unfinished().await;
                }
                // Cut off as it connected, it is closed behind.
                let process = locked(&spawned.process).take();
                if let Some(process) = process
                    && let Some(stopped) = process.stopped().await
                    && stopped.survivors
                {
                    // Something of it wouldn't stop: its record stays as one running, for the next launch to stop.
                    failed.process_id = None;
                }
                laid.away().await;
                if let Some(error) = locked(&spawned.unkept).take() {
                    return Err(error.into());
                }
                failed.why = match started {
                    Err(why) if !call.is_off() => why,
                    _ => Unstarted::CalledOff,
                };
                return Ok(Err(failed));
            }
        };
        let info = connection.info();
        tracing::info!(
            agent = connecting.agent.id, session = connecting.session_id,
            thread = connecting.thread().thread_id(), pid = connection.process().map(|process| process.pid),
            adapter = %format!("{} {}", info.name, info.version.as_deref().unwrap_or("")).trim(),
            "Agent started"
        );
        self.know_its_places(connecting, &connection, &session, &mut request);
        // It asks nothing before its first turn, so the rules know all of this by then.
        decides.are(self.permissions.decides(request.clone()));
        let on = at.as_ref().zip(there.as_ref());
        self.say_of_worker(connecting, on, lacks).await;
        let without = (at.as_ref()).is_some_and(|at| at.is_without_skills(connecting, &given));
        self.say_of_skills(connecting, &given, without).await;
        // What its brief says it was given is what it has.
        let laid = match without {
            true => {
                laid.away().await;
                LaidSkills::of(self, None)
            }
            false => laid,
        };
        Ok(Ok(Connected {
            connecting: connecting.clone(),
            holds: Holds {
                connection,
                skills: laid,
                there,
            },
            session,
            events,
            tools,
            request,
            up_front,
        }))
    }

    /// Connects, and sets a session up in the mode Althar holds it to, on the model and effort asked for.
    async fn set_up(
        &self,
        start: SettingUp<'_>,
        transport: Transport,
        on_spawn: Option<Spawned>,
        tools: &Granted,
        made: &mut Option<Connection>,
        on: Option<(&AtWorker, &mut There)>,
    ) -> Result<((Session, Listening<SessionEvent>), Vec<LeftOut>), Unstarted> {
        let (connecting, holding) = (start.connecting, start.fitted.holding);
        let (agent, thread) = (&connecting.agent, connecting.thread());
        // A reviewer is given no way to ask the person, and decides for itself.
        let asks = (!matches!(thread, ThreadContext::Reviewer(_))).then(|| {
            self.questions.asks(AskContext {
                project_id: thread.project_id().to_owned(),
                thread_id: thread.thread_id().to_owned(),
                task_id: start.request.task_id.clone(),
                session_id: connecting.session_id.clone(),
            })
        });
        let connecting_to = self.connector.connect(ConnectOptions {
            transport,
            checkpoint: on.as_ref().map(|(_, there)| there.checkpoint()),
            on_permission: match &on {
                Some((_, there)) => there.decides(start.decides.now()),
                None => start.decides.now(),
            },
            permissions: agent.permissions.clone(),
            fails_in_text: agent.fails_in_text.clone(),
            on_question: asks,
            on_spawn,
        });
        let connection = &*made.insert(connecting_to.await?);
        // The person's own servers ticked for this role (ADR-097). A repository's own are given only where the repository
        // is the person's: an outside author's never loads its MCP config.
        let session = ForSession {
            role: thread.tool_role(),
            project_id: thread.project_id(),
            session_id: &connecting.session_id,
            agent,
            folders: thread.folders().into_iter().map(str::to_owned).collect(),
        };
        let http = connection.info().mcp.http;
        let mut servers = vec![McpServer::Http {
            name: "althar".to_owned(),
            url: match &on {
                Some((_, there)) => there.tools_url(),
                None => tools.url().to_owned(),
            },
            headers: [("Authorization", tools.authorization())]
                .into_iter()
                .collect(),
        }];
        let persons = self.outfit.servers(session, http, !holding.offline).await;
        let mut cwd = thread.cwd().to_owned();
        let mut lacks = Vec::new();
        match on {
            None => servers.extend(persons),
            Some((at, there)) => {
                cwd.clone_from(&there.cwd);
                let given = self.servers_there(at, there, persons).await;
                let given = given.map_err(|error| start_failed(agent, error))?;
                servers.extend(given.0);
                lacks = given.1;
            }
        }
        // The coordinator only reads too, but in the mode that still lets it call Althar's tools.
        let reader = holding.reads && !matches!(thread, ThreadContext::Coordinator(_));
        let in_folder =
            (agent.skills.as_ref()).is_some_and(|skills| skills.via == SkillsVia::Directory);
        let skills = start.skills.filter(|_| in_folder);
        let session = connection.new_session(NewSessionOptions {
            cwd,
            mode: if reader {
                agent.modes.reader.clone()
            } else {
                agent.modes.ask.clone()
            },
            mode_option_id: Some(agent.options.mode.clone()),
            mcp_servers: servers,
            additional_directories: skills.map(|skills| vec![skills]),
            meta: start.meta.and_then(|meta| meta.as_object().cloned()),
            held: held_for(&agent.modes, &agent.options, reader),
            refusals: Refusals::default(),
        });
        let session = session.await?;
        // Heard from here: what it says of its commands or its context before it takes its thread isn't lost.
        let events = session.events();
        self.put_on(connecting, &session).await?;
        Ok(((session, events), lacks))
    }

    /// Puts a session on the model asked for, or off one the person switched off, then on its effort.
    async fn put_on(&self, connecting: &Connecting, session: &Session) -> Result<(), Unstarted> {
        let agent = &connecting.agent;
        match &connecting.model {
            Some(model) => {
                session.set_option(&agent.options.model, model).await?;
            }
            None => {
                let project = connecting.thread().project_id();
                let offered = session.options();
                let instead = self
                    .agents
                    .instead_of_switched_off(agent, project, &offered);
                if let Some(instead) = instead.await.map_err(Unstarted::SwitchedOff)? {
                    let id = &agent.options.model;
                    session.set_option(id, &instead).await?;
                }
            }
        }
        self.settle_effort(agent, session, connecting.effort.as_deref())
            .await;
        Ok(())
    }

    /// Puts a session on the effort for the model it is on: the one asked for, or else the person's default for the model, or
    /// else the model's own where the agent names it. One the model doesn't offer goes on to the next, and past the last
    /// leaves it at the agent's own; a model without efforts has none. None of it is a reason not to start.
    pub(super) async fn settle_effort(
        &self,
        agent: &Agent,
        session: &Session,
        asked: Option<&str>,
    ) {
        let Some(effort) = agent.options.effort.as_deref() else {
            return;
        };
        let options = session.options();
        let on = option_value(&options, Some(&agent.options.model));
        let default = match on {
            Some(model) => self.agents.default_effort(&agent.id, model).await,
            None => None,
        };
        let own = agent.options.own_effort.clone();
        for level in [asked.map(str::to_owned), default, own]
            .into_iter()
            .flatten()
        {
            if session.set_option(effort, &level).await.is_ok() {
                return;
            }
        }
    }

    /// Records the process as running, as the system knows it, as soon as it is. Where it can't be, its
    /// start fails, as an agent nobody knows of would outlive Althar.
    fn keeps_process(&self, process_id: String, spawned: Arc<ItsProcess>) -> Spawned {
        let ledger = self.ledger.clone();
        Box::new(move |process| {
            *locked(&spawned.process) = Some(process.clone());
            spawned.known.open();
            let keeping = async move {
                let kept = ledger.write(None, move |writing| {
                    Ok::<_, ActError>(process_runs(writing, &process_id, &process)?)
                });
                kept.await.map_err(|error| {
                    let why = error.to_string();
                    *locked(&spawned.unkept) = Some(error);
                    why
                })
            };
            Box::pin(keeping)
        })
    }

    /// What the rules read of a session once it runs: its own temp folder, where its launch made it one, as `$TMPDIR` in its
    /// commands, and where its shell is, where its agent records it, which a relative path is read from.
    fn know_its_places(
        &self,
        connecting: &Connecting,
        connection: &Connection,
        session: &Session,
        request: &mut RequestContext,
    ) {
        let Role::Task(rules) = &mut request.rules else {
            return;
        };
        let temp = connection
            .process()
            .and_then(|process| process.temp.as_ref());
        if let Some(temp) = temp {
            rules.temp = Some(temp.to_string_lossy().into_owned());
        }
        let agent = &connecting.agent;
        let home = self.agents.home(agent, &connecting.account);
        let cwd = connecting.thread().cwd();
        if let Some(shell) = agent.shell_folder(&home, cwd, session.id()) {
            request.shell = Some(Arc::new(move || shell.now()));
        }
    }

    /// Says what of its skills a session was started without: a failure to lay them out, and one this agent can't use, shown
    /// as a difference from the others, not hidden.
    /// `without` is on a worker, where an agent that takes its skills from its environment has none.
    async fn say_of_skills(&self, connecting: &Connecting, given: &SkillsGiven, without: bool) {
        let name = &connecting.agent.name;
        let failed = given.failed.clone();
        if let Some(failed) = failed.or_else(|| without.then(|| NO_SKILLS_THERE.to_owned())) {
            let title = format!("{name} started without its skills.");
            self.notice(connecting, "warning", title, Some(failed))
                .await;
        }
        let omitted = given
            .skills
            .as_ref()
            .map_or(&[][..], |skills| &skills.omitted);
        if omitted.is_empty() {
            return;
        }
        let how_many = match omitted.len() {
            1 => "a skill".to_owned(),
            many => format!("{many} skills"),
        };
        let needs = omitted
            .iter()
            .map(|one| format!("{} needs {}", one.id, one.missing.join(", ")));
        let needs: Vec<String> = needs.collect();
        let title = format!("{name} wasn't given {how_many} it can't use.");
        self.notice(connecting, "info", title, Some(needs.join("; ")))
            .await;
    }
}

/// What decides a session's requests, which knows more of the session once it runs: read again for each.
struct Late(Arc<Mutex<Decides>>);

impl Late {
    fn of(decides: Decides) -> Self {
        Self(Arc::new(Mutex::new(decides)))
    }

    fn are(&self, decides: Decides) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = decides;
    }

    fn now(&self) -> Decides {
        let late = self.0.clone();
        Arc::new(move |request| {
            let decides = late.lock().unwrap_or_else(PoisonError::into_inner).clone();
            decides(request)
        })
    }
}

/// What a session is set up from.
struct SettingUp<'a> {
    connecting: &'a Connecting,
    fitted: &'a Fitted,
    /// Where its skills are, on the computer it runs on.
    skills: Option<String>,
    request: &'a RequestContext,
    decides: &'a Late,
    meta: Option<serde_json::Value>,
}

fn not_for_untrusted() -> Unstarted {
    Unstarted::Agent(AgentError::RequestFailed(AgentRequestFailed {
        method: "session/new".to_owned(),
        failure: Failure::InvalidRequest,
        message: NOT_FOR_UNTRUSTED.to_owned(),
        resets_at: None,
        raw: None,
    }))
}

const NO_SKILLS_THERE: &str = "It can’t load skills on a worker. To give it its skills, run it on the workspace, or choose another lead.";

const NOT_FOR_UNTRUSTED: &str = "This custom agent has not been configured to ignore untrusted repository hooks and settings. Choose another \
    agent for this review.";
