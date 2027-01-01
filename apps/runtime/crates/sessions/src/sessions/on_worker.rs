//! A session whose agent runs on its task's worker (`connectOnce`, packages/runtime/src/sessions/sessionConnections.ts): the
//! worker as the project lists it, the task's folder opened there with its setup and its skills, the person's MCP servers as
//! it can run or reach them, and its work brought back before a tool of Althar's reads it. Its sign-in, its sandbox and what
//! it may run are the worker's own: nothing of this computer's is given to it.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use althar_agents::connection::{Decides, McpServer, Transport};
use althar_agents::failures::{AgentError, AgentStartFailed};
use althar_agents::processes::ProcessExit;
use althar_agents::registry::SkillsVia;
use althar_record::json::Json;
use althar_rt_place::agents::tools::worker::{
    self, Programs, ServerProgram, worker_server, worker_skill_files,
};
use althar_rt_place::workers::opening::{
    Laid, Openings, SaysSetups, TaskRepository as Ours, repositories_of, worker_of,
};
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::items::add_item;
use althar_rt_store::missing_mcp::{LeftOut, LeftWhy, say_missing_mcp};
use althar_rt_store::{ActError, Lane, ReadError, content};
use althar_rt_workers::enrolled::{Listed, WorkersHere as _};
use althar_rt_workers::execution::{Agent, Beside, Checkpoint, Held, Helper, Opening, WentThere};
use althar_rt_workers::placement::{name_of, refusal};
use althar_rt_workers::runs::checkout::size_words;
use althar_rt_workers::runs::process::SkillFile;
use althar_rt_workers::runs::settled::Refused;
use althar_tools::failure::Failure;
use althar_tools::server::{Granted, Prepare};
use althar_web::Web;

use super::connecting::{Connecting, Unstarted};
use super::outfitting::SkillsGiven;
use super::starting_over::at_of;
use super::{Core, locked};
use crate::state::limits::{REMOTE_FETCH, REMOTE_START};
use crate::state::thread::{TaskRepository, ThreadContext};

/// The workers tasks run on, as their sessions start there.
#[derive(Clone)]
pub struct OnWorkers {
    pub openings: Openings,
    /// What the person's servers at an address are asked over, for an agent there.
    pub web: Web,
}

/// Where a session's agent runs, where that is a worker.
pub(super) struct AtWorker {
    worker_id: String,
    /// The worker as it is now, with what its own check found; none where the project doesn't list it.
    listed: Option<Listed>,
    /// As the person knows it.
    pub name: String,
}

/// An agent at work on a worker, for as long as it is held.
pub(super) struct There {
    /// Where it starts there, the folder of the task's it works in there, and that folder here.
    pub cwd: String,
    path: String,
    here: String,
    tool_port: u16,
    pub skills_path: Option<String>,
    local_mcp: Vec<(String, String)>,
    checkpoint: Checkpoint,
    sent: Option<WentThere>,
    /// The person's servers it reaches through here.
    mounted: Vec<Granted>,
    /// Let go of, it is stopped, and the folder with it where nothing else uses it.
    _held: Held,
}

/// How an agent's folder opens there, as its start is cut short or fails.
pub(super) type Unfinished = Mutex<Option<SaysSetups>>;

/// What Althar's tools bring back first, once its agent is there.
pub(super) type BringsBack = Arc<OnceLock<Checkpoint>>;

/// How long an agent may take to start on a worker: a quarter of an hour, and the hour the worker gives a fetch from the
/// repository's host for each it has, a reviewer's own copy of each besides. Never shorter than the worker's own deadlines.
pub(super) fn start_within(thread: &ThreadContext) -> Duration {
    let (repositories, copies) = match thread {
        ThreadContext::Task(task) => (task.repositories.len(), 1),
        ThreadContext::Reviewer(reviewer) => (reviewer.repositories.len(), 2),
        ThreadContext::Coordinator(_) => (1, 1),
    };
    let fetches = u32::try_from(repositories.max(1) * copies).unwrap_or(u32::MAX);
    REMOTE_START.saturating_add(REMOTE_FETCH.saturating_mul(fetches))
}

/// What the workspace sent a worker as a task started there, for the thread: its size, and what it carried.
pub fn sent_words(sent: WentThere, worker: &str) -> String {
    let size = size_words(sent.bytes);
    let what = match (sent.is_thin, sent.keeps) {
        (true, _) => "only what’s new to the history it keeps.",
        (false, true) => {
            "the project’s history with the task’s changes. It keeps the history, so later sends carry only what’s new."
        }
        (false, false) => {
            "the task’s whole history with its changes. Update the worker so later sends carry only what’s new."
        }
    };
    format!("Sent {size} to {worker}: {what}")
}

/// A folder within another of this computer's, by its path there: empty for the same.
fn within(root: &str, folder: &str) -> String {
    let inner = Path::new(folder)
        .strip_prefix(root)
        .unwrap_or(Path::new(""));
    let parts = inner.components();
    let parts: Vec<_> = parts
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

fn joined(folder: &str, inner: &str) -> String {
    match inner {
        "" => folder.to_owned(),
        inner => format!("{folder}/{inner}"),
    }
}

/// Whether an agent takes its skills some way that reaches a worker: never by what its environment here adds.
fn loads_skills(connecting: &Connecting) -> bool {
    let skills = connecting.agent.skills.as_ref();
    !skills.is_some_and(|skills| matches!(skills.via, SkillsVia::Env { .. }))
}

fn left(name: String, why: LeftWhy) -> LeftOut {
    LeftOut { name, why }
}

impl There {
    /// What decides its requests, which name what it touches by its own paths there: each is read as the task's folder here
    /// has it.
    pub fn decides(&self, decides: Decides) -> Decides {
        let (path, here) = (self.path.clone(), self.here.clone());
        Arc::new(move |mut request| {
            for one in &mut request.paths {
                let inner = one.strip_prefix(&path);
                let inner = inner.filter(|rest| rest.is_empty() || rest.starts_with('/'));
                if let Some(inner) = inner {
                    let parts = inner.split('/').filter(|part| !part.is_empty());
                    let at = parts.fold(Path::new(&here).to_owned(), |at, part| at.join(part));
                    *one = at.to_string_lossy().into_owned();
                }
            }
            decides(request)
        })
    }

    /// What Althar's tools bring back first is this one's.
    pub fn brings_by(&self, brings: &BringsBack) {
        let _ = brings.set(self.checkpoint.clone());
    }

    /// Its work brought back before its turn ends.
    pub fn checkpoint(&self) -> althar_agents::connection::Checkpoint {
        let brings = self.checkpoint.clone();
        Arc::new(move || {
            let brought = brings();
            Box::pin(async move {
                brought
                    .await
                    .map_err(|message| althar_agents::failures::AgentRequestFailed {
                        method: "session/prompt".to_owned(),
                        failure: althar_agents::failures::Failure::Unknown,
                        message,
                        resets_at: None,
                        raw: None,
                    })
            })
        })
    }

    /// Where it reaches Althar's tools there.
    pub fn tools_url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.tool_port)
    }
}

/// Reaches an agent on a worker, as its connection does.
fn reached(agent: Agent) -> (Transport, impl FnOnce(String, String, String) -> There) {
    let transport = Transport::Remote {
        input: agent.input,
        output: agent.output,
        exited: Box::pin(async move {
            let ended = agent.ended.await;
            ProcessExit {
                code: ended.code.map(i64::from),
                signal: ended.is_stopped.then(|| "SIGTERM".to_owned()),
                reason: ended.reason,
            }
        }),
        stop: agent.stop,
        expected_version: None,
    };
    let there = move |cwd, path, here| There {
        cwd,
        path,
        here,
        tool_port: agent.tool_port,
        skills_path: agent.skills_path,
        local_mcp: agent.local_mcp,
        checkpoint: agent.checkpoint,
        sent: agent.opened.and_then(|opened| opened.sent),
        mounted: Vec::new(),
        _held: agent.held,
    };
    (transport, there)
}

impl Core {
    /// The worker a session's agent runs on, as the project lists it now; none where it runs here. A task's reviewer reads its
    /// work where the work is; where it can't there, here, the thread saying why.
    pub(super) async fn placed(
        &self,
        connecting: &Connecting,
    ) -> Result<Option<AtWorker>, ActError> {
        let thread = connecting.thread();
        let Some(task_id) = thread.task_id().map(str::to_owned) else {
            return Ok(None);
        };
        let read =
            move |connection: &althar_record::rusqlite::Connection| worker_of(connection, &task_id);
        let Some(worker_id) = self.reads.run(Lane::Interactive, read).await? else {
            return Ok(None);
        };
        let listed = match &self.workers {
            None => None,
            Some(on) => {
                let (execution, project) = (
                    on.openings.execution.clone(),
                    thread.project_id().to_owned(),
                );
                let id = worker_id.clone();
                let listed = on_disk(move || {
                    let mut listed = execution.list(&project).into_iter();
                    listed.find(|one| one.live.worker_id == id)
                });
                listed.await.unwrap_or_default()
            }
        };
        let name = listed.as_ref().map(Listed::called);
        let at = AtWorker {
            name: name.unwrap_or_else(|| name_of(&worker_id, None)),
            worker_id,
            listed,
        };
        let ThreadContext::Reviewer(reviewer) = thread else {
            return Ok(Some(at));
        };
        if reviewer.merged.is_some() {
            return Ok(None);
        }
        let leads = reviewer.leads.as_ref().map_or(0, Vec::len);
        let why = if self.workers.is_none() {
            Some("This workspace can’t start a reviewer on a worker.".to_owned())
        } else if leads != 1 {
            Some("A task of several repositories is reviewed on the workspace.".to_owned())
        } else {
            at.refusal(connecting)
        };
        let Some(why) = why else {
            return Ok(Some(at));
        };
        let title = format!("Reviewing on the workspace, not on {}.", at.name);
        self.notice(connecting, "info", title, Some(why)).await;
        Ok(None)
    }

    /// Brings a session's work back before each of its tools, so the tool acts on it. Where it can't be, the tool still runs,
    /// on the workspace's copy as its last checkpoint left it, and the thread says why, once: a sync that fails never leaves
    /// the lead's tools refused. A reviewer's copy is its own: nothing of the task's work comes back before its tools.
    pub(super) fn brings_back(
        &self,
        connecting: &Connecting,
        at: &AtWorker,
        remote: &BringsBack,
    ) -> Option<Prepare> {
        if matches!(connecting.thread(), ThreadContext::Reviewer(_)) {
            return None;
        }
        let (ledger, place, remote) = (self.ledger.clone(), at_of(connecting), remote.clone());
        let title = format!(
            "The workspace’s copy of this task may be behind {}.",
            at.name
        );
        let unsynced: Arc<Mutex<Option<String>>> = Arc::default();
        Some(Arc::new(move || {
            let (ledger, place, title) = (ledger.clone(), place.clone(), title.clone());
            let (remote, unsynced) = (remote.clone(), unsynced.clone());
            Box::pin(async move {
                let Some(brings) = remote.get() else {
                    let why = "The worker is disconnected.";
                    return Err(Failure::Refused(why.to_owned()));
                };
                let Err(why) = brings().await else {
                    *locked(&unsynced) = None;
                    return Ok(());
                };
                if locked(&unsynced).replace(why.clone()).as_ref() == Some(&why) {
                    return Ok(());
                }
                let content = content! { Notice;
                    "source" => "runtime",
                    "severity" => "warning",
                    "title" => title,
                    "description" => format!("{why} Althar’s tools act on the workspace’s copy as its last checkpoint left it."),
                };
                let said = ledger.write(None, move |writing| {
                    add_item(writing, &place, &content).map(drop)
                });
                if let Err(error) = said.await {
                    tracing::warn!(%error, "A lead’s work not coming back couldn’t be said");
                }
                Ok(())
            })
        }))
    }

    /// The skills laid out for the session, as its worker is sent them.
    async fn skills_there(
        &self,
        connecting: &Connecting,
        given: &SkillsGiven,
    ) -> Result<Option<Vec<SkillFile>>, String> {
        let skills = given.skills.as_ref();
        let skills = skills.filter(|skills| loads_skills(connecting) && !skills.given.is_empty());
        let Some(folder) = skills.map(|skills| skills.folder.clone()) else {
            return Ok(None);
        };
        let files = on_disk(move || worker_skill_files(&folder)).await;
        let files = files.and_then(Result::ok);
        let files = files.ok_or("Althar couldn’t read the skills chosen for it.")?;
        let files: Vec<SkillFile> = files
            .into_iter()
            .map(|file| SkillFile {
                path: file.path,
                data: file.data,
                executable: file.executable,
            })
            .collect();
        Ok((!files.is_empty()).then_some(files))
    }

    /// The task's own repositories here, as its folder opens there; of one worktree alone, for its reviewer.
    async fn ours(&self, task_id: &str, only: Option<&str>) -> Result<Vec<Ours>, ReadError> {
        let (device, task) = (self.instance.device_id.clone(), task_id.to_owned());
        let read = self.reads.run(Lane::Interactive, move |connection| {
            repositories_of(connection, &device, &task)
        });
        let mut ours = read.await?;
        ours.retain(|one| only.is_none_or(|only| one.worktree == only));
        Ok(ours)
    }

    /// Starts a session's agent on its worker: its task's folder opened there first where it isn't, sent and set up, its
    /// thread and card saying so as it goes, as an install there can take minutes.
    pub(super) async fn starts_there(
        &self,
        connecting: &Connecting,
        at: &AtWorker,
        given: &SkillsGiven,
        unfinished: &Unfinished,
    ) -> Result<(Transport, There), Unstarted> {
        let refuse = |why: String| at.refused(&connecting.agent.name, why);
        let thread = connecting.thread();
        let reads = matches!(thread, ThreadContext::Task(task) if task.review.is_some());
        let (Some(on), Some(task_id), false) = (&self.workers, thread.task_id(), reads) else {
            return Err(refuse(
                "This agent or task can’t run on a worker.".to_owned(),
            ));
        };
        let leads: &[TaskRepository] = match thread {
            ThreadContext::Task(task) => &task.repositories,
            ThreadContext::Reviewer(reviewer) => reviewer.leads.as_deref().unwrap_or_default(),
            ThreadContext::Coordinator(_) => &[],
        };
        let Some(lead) = leads.first().filter(|_| leads.iter().all(|one| !one.local)) else {
            let why = "A worker needs the task in a worktree of its own, not Local.";
            return Err(refuse(why.to_owned()));
        };
        // It takes work only where its own check found its agents' sandbox starts, and this agent started there once; the
        // worker that receives the run is checked again as it does, in case it was replaced meanwhile.
        if let Some(why) = at.refusal(connecting) {
            return Err(refuse(why));
        }
        let skills = self.skills_there(connecting, given).await;
        let skills = skills.map_err(refuse)?;
        let execution = &on.openings.execution;
        let failed = |error: Refused| at.failed(&connecting.agent.id, error);
        if let ThreadContext::Task(task) = thread
            && let Some(own) = &task.helper
        {
            // Beside its lead, whose folder is open there: it keeps it open as long as it runs.
            let beside = Beside {
                worker_id: at.worker_id.clone(),
                project_id: thread.project_id().to_owned(),
                worktree: own.copy_of.as_ref().unwrap_or(&task.worktree).clone(),
                tool_port: on.openings.tool_port,
            };
            let directory = within(&task.worktree, thread.cwd());
            let helper = Helper {
                provider_id: connecting.agent.id.clone(),
                directory: directory.clone(),
                copy: own.copy_of.as_ref().map(|_| task.worktree.clone()),
                skills,
            };
            let agent = execution.starts_helper(&beside, helper).await;
            let agent = agent.map_err(failed)?;
            let path = agent.path.clone();
            let (transport, there) = reached(agent);
            let there = there(joined(&path, &directory), path, task.worktree.clone());
            return Ok((transport, there));
        }
        let reviews = matches!(thread, ThreadContext::Reviewer(_));
        let only = reviews.then_some(lead.worktree.as_str());
        let ours = self.ours(task_id, only).await;
        let ours = ours.map_err(|error| refuse(error.to_string()))?;
        let readiness = at.listed.as_ref();
        let readiness = readiness.and_then(|one| one.live.said.readiness.as_ref());
        let laid = on.openings.laid(task_id, &ours, readiness, &at.name).await;
        let laid = laid.map_err(refuse)?;
        let (says, opening) = at.opening(connecting, &on.openings, lead, laid);
        *locked(unfinished) = Some(says.clone());
        let (agent, here, directory) = match thread {
            ThreadContext::Reviewer(reviewer) => {
                let copy = reviewer.repositories.first();
                let Some(copy) = copy.map(|copy| copy.worktree.clone()) else {
                    let why = "This workspace can’t start a reviewer on a worker.";
                    return Err(refuse(why.to_owned()));
                };
                let directory = within(&copy, thread.cwd());
                let helper = Helper {
                    provider_id: connecting.agent.id.clone(),
                    directory: directory.clone(),
                    copy: Some(copy.clone()),
                    skills,
                };
                let agent = execution.starts_reviewer(&opening, helper).await;
                (agent, copy, directory)
            }
            _ => {
                let root = match opening.repositories {
                    None => lead.worktree.clone(),
                    Some(_) => {
                        let root = Path::new(&lead.worktree).parent();
                        root.unwrap_or(Path::new("")).to_string_lossy().into_owned()
                    }
                };
                let directory = within(&root, thread.cwd());
                let agent = execution.starts_lead(&opening, skills).await;
                (agent, root, directory)
            }
        };
        let agent = agent.map_err(failed)?;
        locked(unfinished).take();
        // One that joined a folder open there already, as beside a command the person ran, had its setup run as that opened.
        if let Some(opened) = &agent.opened {
            says.records(opened).await;
        }
        let path = agent.path.clone();
        let (transport, there) = reached(agent);
        Ok((transport, there(joined(&path, &directory), path, here)))
    }

    /// The person's servers as the agent is given them there: one that starts as a command where the worker has its program, one
    /// at an address through here; and those it can't be given.
    pub(super) async fn servers_there(
        &self,
        at: &AtWorker,
        there: &mut There,
        servers: Vec<McpServer>,
    ) -> Result<(Vec<McpServer>, Vec<LeftOut>), String> {
        let Some(on) = &self.workers else {
            return Ok((Vec::new(), Vec::new()));
        };
        // Where the worker has the programs they start, as its check last said; read once, as the session starts.
        let found = on.openings.execution.server_programs(&at.worker_id);
        let found = found.map(|found| {
            let found = found?.into_iter().map(|one| ServerProgram {
                name: one.name,
                path: one.path,
            });
            Some(found.collect::<Vec<_>>())
        });
        let programs = match &found {
            None => Programs::NotLooked,
            Some(None) => Programs::Older,
            Some(Some(found)) => Programs::Found(found),
        };
        let (mut given, mut lacks) = (Vec::new(), Vec::new());
        for server in servers {
            let (McpServer::Stdio { name, .. } | McpServer::Http { name, .. }) = &server;
            let name = name.clone();
            if let McpServer::Http { url, headers, .. } = &server {
                let headers = headers.iter();
                let headers = headers.map(|(name, value)| (name.to_owned(), value.to_owned()));
                let mounted = self.tools.mount(&on.web, url, headers, there.tool_port);
                match mounted.map_err(|error| error.to_string())? {
                    None => lacks.push(left(name, LeftWhy::Unreachable)),
                    Some(granted) => {
                        given.push(McpServer::Http {
                            name,
                            url: granted.url().to_owned(),
                            headers: [("Authorization", granted.authorization())]
                                .into_iter()
                                .collect(),
                        });
                        there.mounted.push(granted);
                    }
                }
                continue;
            }
            match worker_server(server, &there.local_mcp, programs) {
                Ok(server) => given.push(server),
                Err(why) => lacks.push(left(
                    name,
                    match why {
                        worker::LeftOut::Update => LeftWhy::Update,
                        worker::LeftOut::Missing(program) => LeftWhy::Missing(program),
                        worker::LeftOut::Checking(program) => LeftWhy::Checking(program),
                    },
                )),
            }
        }
        Ok((given, lacks))
    }

    /// Says what went to the worker as its folder opened, and which of the person's servers it started without: a quiet line,
    /// each with why, once, and again only where the worker, the set or a why changes.
    pub(super) async fn say_of_worker(
        &self,
        connecting: &Connecting,
        at: Option<(&AtWorker, &There)>,
        lacks: Vec<LeftOut>,
    ) {
        if let Some((at, there)) = at
            && let Some(sent) = there.sent
        {
            self.notice(connecting, "info", sent_words(sent, &at.name), None)
                .await;
        }
        let place = at_of(connecting);
        let worker = at.map(|(at, _)| (at.worker_id.clone(), at.name.clone()));
        let said = self.ledger.write(None, move |writing| {
            let (id, name) = match &worker {
                Some((id, name)) => (Some(id.as_str()), name.as_str()),
                None => (None, ""),
            };
            say_missing_mcp(writing, &place, id, name, &lacks)
        });
        if let Err(error) = said.await {
            tracing::warn!(%error, "The servers a session started without couldn’t be said");
        }
    }
}

impl AtWorker {
    /// Why the worker can't take the session, as it is now; none where it can.
    fn refusal(&self, connecting: &Connecting) -> Option<String> {
        refusal(
            self.listed.as_ref(),
            &self.worker_id,
            &connecting.agent.id,
            connecting.model.as_deref(),
        )
    }

    /// A start Althar itself refuses.
    fn refused(&self, agent: &str, reason: String) -> Unstarted {
        Unstarted::Agent(AgentError::StartFailed(AgentStartFailed {
            command: agent.to_owned(),
            reason,
        }))
    }

    /// A start the worker refused, or that failed there. Taken by another run between looking and asking, it is no failure:
    /// the start waits for the worker again.
    fn failed(&self, agent_id: &str, error: Refused) -> Unstarted {
        if error.worker_busy {
            return Unstarted::Taken(error.message);
        }
        self.refused(agent_id, error.message)
    }

    /// Whether its agents' own sandbox starts there, as its own check found.
    pub fn sandbox_starts(&self) -> bool {
        let readiness = self.listed.as_ref();
        let readiness = readiness.and_then(|one| one.live.said.readiness.as_ref());
        readiness.is_some_and(|one| one.sandbox.is_none())
    }

    /// Whether the session's skills, where it has any, can't be loaded there.
    pub fn is_without_skills(&self, connecting: &Connecting, given: &SkillsGiven) -> bool {
        let has = given
            .skills
            .as_ref()
            .is_some_and(|skills| !skills.given.is_empty());
        has && !loads_skills(connecting)
    }

    fn opening(
        &self,
        connecting: &Connecting,
        openings: &Openings,
        lead: &TaskRepository,
        laid: Laid,
    ) -> (SaysSetups, Opening) {
        let opening = Opening {
            worker_id: self.worker_id.clone(),
            project_id: connecting.thread().project_id().to_owned(),
            folder_id: laid.folder_id,
            worktree: lead.worktree.clone(),
            provider_id: connecting.agent.id.clone(),
            tool_port: openings.tool_port,
            setup: laid.setup,
            teardown: laid.teardown,
            repositories: laid.repositories,
            begins: Some(laid.says.begins()),
        };
        (laid.says, opening)
    }
}

/// What the record keeps of a start whose worker another run took.
pub(super) fn taken(reason: &str) -> Json {
    althar_record::fields! { "reason" => reason, "workerTaken" => true }
}
