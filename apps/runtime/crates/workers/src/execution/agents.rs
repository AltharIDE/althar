//! Agents started on a worker (`open`, `openHelper` and `openReviewer`, packages/runtime/src/api/workerWorkspace/execution.ts): in
//! their task's folder, shared with what else of the task runs there, or on an older worker as the run's own agent.

use std::path::Path;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use tokio::io::{
    AsyncRead, AsyncReadExt, AsyncWrite, DuplexStream, ReadHalf, SimplexStream, WriteHalf, simplex,
};

use super::Execution;
use super::at_work::{Held, Says};
use super::folders::Opening;
use super::holds::{Found, Hold, Opened, Repository, Uses, Using};
use super::opening::{How, plainly};
use crate::folder::canvases::mirror_canvases;
use crate::folder::{GitState, Sent, accept_patch, held_commits, prepare_folder};
use crate::runs::commands::{HELPER_GONE, Kind, Managed, ManagedExit, Outcome, Starts};
use crate::runs::process::{Asks, KEPT_RUN_GONE, Process, SkillFile};
use crate::runs::settled::Refused;

/// What a helper may say that the workspace hasn't read yet, before it is stopped for saying too much.
const HELPER_WAITS: usize = 128 * 1024;
/// A lead's, beside its run's idle agent: as much as a busy workspace may leave unread of a long turn's output for a while.
const LEAD_WAITS: usize = 8 * 1024 * 1024;
/// Why Althar stopped one whose words came faster than the workspace took them in.
const SAID_TOO_MUCH: &str =
    "It said more at once than the workspace could take in, so Althar stopped it.";
/// How much of what an agent is told waits to be sent.
const TOLD_WAITS: usize = 64 * 1024;

/// How an agent on a worker ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ended {
    pub code: Option<u8>,
    /// It was stopped.
    pub is_stopped: bool,
    /// What its worker said of it, where it says why.
    pub reason: Option<String>,
}

/// Brings what a tool of the agent's reads first into the workspace's copy: the folder's canvases, or a helper's own copy's changes. Or
/// why it couldn't.
pub type Checkpoint = Arc<dyn Fn() -> BoxFuture<'static, Result<(), String>> + Send + Sync>;

/// An agent at work on a worker.
pub struct Agent {
    /// What it reads, and what it says.
    pub input: Box<dyn AsyncWrite + Send + Unpin>,
    pub output: Box<dyn AsyncRead + Send + Unpin>,
    /// Over once it has gone, with how.
    pub ended: BoxFuture<'static, Ended>,
    /// Stops it.
    pub stop: BoxFuture<'static, ()>,
    /// Where it works there.
    pub path: String,
    /// The port there it reaches the workspace's tools by.
    pub tool_port: u16,
    pub skills_path: Option<String>,
    /// The MCP servers its worker starts itself, each by its name and program.
    pub local_mcp: Vec<(String, String)>,
    pub checkpoint: Checkpoint,
    /// What opening the task's folder found; none where it joined the folder open already: no setup ran for it.
    pub opened: Option<Opened>,
    /// Keeps the folder open for it: let go of, it is stopped.
    pub held: Held,
}

/// An agent started beside a lead, in the lead's checkout or a copy of its own.
#[derive(Clone, Debug, Default)]
pub struct Helper {
    pub provider_id: String,
    /// Its folder within the repository's there.
    pub directory: String,
    /// The copy here, where it works in one of its own.
    pub copy: Option<String>,
    pub skills: Option<Vec<SkillFile>>,
}

/// Where a helper starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beside {
    pub worker_id: String,
    pub project_id: String,
    pub worktree: String,
    /// Its lead's tools' port here.
    pub tool_port: u16,
}

/// Tells what is written to an agent as it is written.
fn told<F>(
    own: &Execution,
    tell: impl Fn(Vec<u8>) -> F + Send + 'static,
) -> WriteHalf<SimplexStream>
where
    F: Future<Output = Result<(), Refused>> + Send,
{
    let (mut reads, writes): (ReadHalf<SimplexStream>, _) = simplex(TOLD_WAITS);
    own.background()
        .run("Workers.agentInput", &own.0.scope, |_| async move {
            let mut bytes = vec![0; 16 * 1024];
            while let Ok(count @ 1..) = reads.read(&mut bytes).await {
                // Refused, it is told nothing more: what is written next says so.
                if tell(bytes[..count].to_vec()).await.is_err() {
                    return;
                }
            }
        });
    writes
}

impl Execution {
    /// A folder's canvases come back: the workspace's made what the worker's are.
    async fn canvases_home(&self, hold: &Hold) -> Result<(), String> {
        use crate::folder::canvases::CANVASES;

        let offers = hold.process.facts.offers;
        if !(offers.folder_files && offers.file_reads) {
            return Ok(());
        }
        for (folder, folder_id) in hold.canvas_places() {
            // None there, or more than it lists: the workspace's stay as they are.
            let Ok(listed) = hold.process.list_files(CANVASES, &folder_id).await else {
                continue;
            };
            let mut files = std::collections::BTreeMap::new();
            // A file it lists but couldn't send keeps the workspace's bytes, and nothing goes that it didn't list whole, nor where the
            // workspace's never all got there.
            let mut is_whole = self.has_all_canvases(hold);
            for one in listed {
                let path = format!("{CANVASES}/{}", one.path);
                match hold.process.read_file(&path, &folder_id).await {
                    Ok(file) => drop(files.insert(path, file.bytes)),
                    Err(_) => is_whole = false,
                }
            }
            let mirror = move || mirror_canvases(&folder, &files, is_whole);
            let mirrored = tokio::task::spawn_blocking(mirror).await;
            let mirrored = mirrored.map_err(|error| error.to_string())?;
            mirrored.map_err(|error| error.to_string())?;
        }
        if let Some(root) = hold.root() {
            self.agrees_now(hold, root).await;
        }
        Ok(())
    }

    /// What a lead's tool reads first of the folder, its canvases, brought into the workspace's: none of its other work comes.
    fn canvases_first(&self, hold: &Arc<Hold>) -> Checkpoint {
        let (own, hold) = (self.clone(), hold.clone());
        Arc::new(move || {
            let (own, hold) = (own.clone(), hold.clone());
            Box::pin(async move {
                if let Err(error) = own.canvases_home(&hold).await {
                    tracing::debug!(error, "A task’s canvases on its worker didn’t come");
                }
                Ok(())
            })
        })
    }

    /// A helper's own copy, apart from the task's checkout, comes back to its copy here, one landing at a time.
    fn copy_first(
        &self,
        hold: &Arc<Hold>,
        managed: &Managed,
        copy: &str,
        base: GitState,
    ) -> Checkpoint {
        let stands = Arc::new(tokio::sync::Mutex::new(base));
        let (own, process) = (self.clone(), hold.process.clone());
        let (managed, copy) = (managed.clone(), copy.to_owned());
        Arc::new(move || {
            let (own, process, stands) = (own.clone(), process.clone(), stands.clone());
            let (managed, copy) = (managed.clone(), copy.clone());
            Box::pin(async move {
                let mut stands = stands.lock().await;
                if !managed.is_at_work() {
                    return Err("The worker no longer owns this helper checkout.".to_owned());
                }
                let (git, copy) = (own.git(), Path::new(&copy));
                let asks = Asks {
                    base_tree: stands.tree.clone(),
                    base_head: stands.head.clone(),
                    folder_id: managed.id.clone(),
                    index: false,
                    // What the workspace holds stays out of what comes, as the main a helper merged in.
                    holds: held_commits(git, copy).await,
                };
                let changed = process
                    .read_patch(asks)
                    .await
                    .map_err(|error| error.message)?;
                let sent = Sent {
                    head: &changed.head,
                    tree: &changed.tree,
                    patch: &changed.patch,
                    commits: &changed.commits,
                    from_head: changed.from_head,
                };
                let owns = || managed.is_at_work();
                let landed = accept_patch(git, copy, &stands, sent, &owns).await;
                let workspace = landed.map_err(|failed| plainly(&failed))?;
                *stands = GitState {
                    head: changed.head,
                    tree: changed.tree,
                    workspace: Some(workspace),
                };
                Ok(())
            })
        })
    }

    /// An agent started in an open folder beside its run's own, in its checkout or a copy of its own: at the root of the run's folder
    /// for a lead, else in its repository's.
    async fn helper_in(
        &self,
        hold: &Arc<Hold>,
        repository: &Repository,
        helper: Helper,
        is_lead: bool,
        using: Option<Using>,
    ) -> Result<Agent, Refused> {
        let starting = self.starting(hold);
        if self.is_moving(hold) {
            return Err(Refused::new(self.name_of(&hold.worker_id).is_moving()));
        }
        let mut checkout = None;
        let mut base = None;
        if let Some(copy) = &helper.copy {
            let limits = self.fetching(&hold.worker_id, copy, &hold.limits).await?;
            let packed = prepare_folder(self.git(), Path::new(copy), &limits, false, None).await;
            let packed = packed.map_err(|failed| Refused::new(plainly(&failed)))?;
            base = Some(GitState {
                head: packed.checkout.head.clone(),
                tree: packed.tree,
                workspace: None,
            });
            checkout = Some(Box::new(packed.checkout));
        }
        let says = Says::new(if is_lead { LEAD_WAITS } else { HELPER_WAITS });
        let hears = says.clone();
        let starts = Starts {
            id: crate::new_id("proc").map_err(|error| Refused::new(error.message))?,
            directory: match is_lead || checkout.is_some() {
                true => helper.directory.clone(),
                false => within(&repository.directory, &helper.directory),
            },
            kind: Kind::Helper {
                provider_id: helper.provider_id,
                skills: helper.skills,
                checkout,
            },
            hears: Arc::new(move |bytes| hears.hears(bytes)),
        };
        // Cut short as it starts, it is let go at once: the pool stops one that comes all the same.
        let managed = hold.process.start(starts).await?;
        let running = self.runs_managed(hold, &managed);
        let held = Held::command(self, managed.clone(), running, using, Some(says.clone()));
        drop(starting);
        self.follows(&managed, &says);
        if says.over().is_cancelled() {
            let why = "The worker did not open the helper’s agent connection.";
            return Err(Refused::new(why));
        }
        let checkpoint = match (&helper.copy, base) {
            (Some(copy), Some(base)) if managed.checkout_path.is_some() => {
                self.copy_first(hold, &managed, copy, base)
            }
            (None, _) => self.canvases_first(hold),
            _ => {
                let why = "The worker did not confirm its separate helper checkout.";
                return Err(Refused::new(why));
            }
        };
        let facts = &hold.process.facts;
        let path = managed
            .checkout_path
            .clone()
            .unwrap_or_else(|| match is_lead {
                true => facts.workspace_path.clone(),
                false => within(&facts.workspace_path, &repository.directory),
            });
        let (writes, stops) = (managed.clone(), managed.clone());
        let input = told(self, move |bytes| {
            let writes = writes.clone();
            async move { writes.write(&bytes).await }
        });
        Ok(Agent {
            input: Box::new(input),
            output: Box::new(says.clone()),
            ended: self.ends_as(hold, &managed, &says),
            stop: Box::pin(async move { drop(stops.stop().await) }),
            path,
            tool_port: hold.tool_port,
            skills_path: managed.skills_path,
            local_mcp: facts.local_mcp.clone(),
            checkpoint,
            opened: None,
            held,
        })
    }

    /// Ends what an agent says as it does, and stops one that says too much.
    fn follows(&self, managed: &Managed, says: &Says) {
        let (managed, says) = (managed.clone(), says.clone());
        self.background()
            .run("Workers.agentOutput", &self.0.scope, |_| async move {
                tokio::select! {
                    ended = managed.exit.known_then() => {
                        says.ends(ended.map(drop).map_err(|error| error.message));
                    }
                    () = says.over().cancelled() => drop(managed.stop().await),
                }
            });
    }

    fn ends_as(
        &self,
        hold: &Arc<Hold>,
        managed: &Managed,
        says: &Says,
    ) -> BoxFuture<'static, Ended> {
        let (own, worker_id, exit) = (self.clone(), hold.worker_id.clone(), managed.exit.clone());
        let over = says.over().clone();
        Box::pin(async move {
            match exit.known_then().await {
                Ok(ManagedExit { outcome, code }) => Ended {
                    code,
                    is_stopped: outcome == Outcome::Stopped,
                    reason: over.is_cancelled().then(|| SAID_TOO_MUCH.to_owned()),
                },
                // Lost with the folder its worker kept through a dropped connection: said so, rather than gone on its own.
                Err(error) if [KEPT_RUN_GONE, HELPER_GONE].contains(&error.message.as_str()) => {
                    let name = own.name_of(&worker_id);
                    let why =
                        "came back without it after the connection dropped, as after a restart.";
                    Ended {
                        reason: Some(format!("{} {why}", name.starts())),
                        ..Ended::default()
                    }
                }
                // With the connection, or its folder: why is said too.
                Err(error) => Ended {
                    reason: Some(error.message),
                    ..Ended::default()
                },
            }
        })
    }

    pub(super) fn runs_managed(
        &self,
        hold: &Arc<Hold>,
        managed: &Managed,
    ) -> super::holds::Running {
        let managed = managed.clone();
        let stops = move || -> BoxFuture<'static, Result<(), Refused>> {
            let managed = managed.clone();
            Box::pin(async move { managed.stop().await })
        };
        self.runs(hold, Arc::new(stops))
    }

    /// Starts a task's lead on its worker, its folder opened there where it isn't. A worker that starts agents beside its run's own: the
    /// lead is one of them, in the task's folder shared with what else of the task runs there, so a command the person ran goes on when
    /// the lead stops, and the lead joins one running. On an older worker it is the run's own agent, and the folder lasts as long as it.
    pub async fn starts_lead(
        &self,
        on: &Opening,
        skills: Option<Vec<SkillFile>>,
    ) -> Result<Agent, Refused> {
        if !self.opens_folders(&on.worker_id, &on.project_id) && !self.shares(on, skills.is_some())
        {
            return self.starts_alone(on, skills).await;
        }
        let helper = Helper {
            provider_id: on.provider_id.clone(),
            skills,
            ..Helper::default()
        };
        let closed = "The task’s folder on the worker closed as its lead started.";
        self.beside(on, helper, true, closed).await
    }

    /// Starts a reviewer of a task's work in a copy of its own, beside the task's folder on its worker: a worker that can't takes its
    /// reviews on the workspace.
    pub async fn starts_reviewer(&self, on: &Opening, helper: Helper) -> Result<Agent, Refused> {
        let is_able = self.opens_folders(&on.worker_id, &on.project_id)
            || self.shares(on, helper.skills.is_some());
        if !is_able {
            return Err(Refused::new(format!(
                "{} can’t start a reviewer beside the task’s folder.",
                self.name_of(&on.worker_id).starts()
            )));
        }
        let closed = "The task’s folder on the worker closed as its review started.";
        self.beside(on, helper, false, closed).await
    }

    async fn beside(
        &self,
        on: &Opening,
        helper: Helper,
        is_lead: bool,
        closed: &str,
    ) -> Result<Agent, Refused> {
        let (using, is_joined) = self.shared(on, Uses::Agent).await?;
        let hold = using.hold.clone();
        let first = hold.repositories.first();
        let first = first.filter(|_| !self.is_closed(&hold));
        let first = first.ok_or_else(|| Refused::new(closed))?.clone();
        let opened = (!is_joined).then(|| hold.opened.clone());
        let agent = self
            .helper_in(&hold, &first, helper, is_lead, Some(using))
            .await?;
        Ok(Agent { opened, ..agent })
    }

    /// Starts a helper beside a lead, in the lead's checkout on its worker or a copy of its own: it keeps the folder open as long as it
    /// runs, as its lead does.
    pub async fn starts_helper(&self, beside: &Beside, helper: Helper) -> Result<Agent, Refused> {
        let Beside {
            worker_id,
            project_id,
            worktree,
            tool_port,
        } = beside;
        let found = self.hold_at(worker_id, project_id, worktree);
        let found = found.filter(|found| found.hold.workspace_tool_port == *tool_port);
        let Some(Found { hold, repository }) = found else {
            let why = "Start the lead in this worker checkout before starting its helper.";
            return Err(Refused::new(why));
        };
        let using = hold.is_shared.then(|| self.uses(&hold, Uses::Agent));
        self.helper_in(&hold, &repository, helper, false, using)
            .await
    }

    /// A lead on an older worker, as its run's own agent.
    async fn starts_alone(
        &self,
        on: &Opening,
        skills: Option<Vec<SkillFile>>,
    ) -> Result<Agent, Refused> {
        let how = How {
            is_shared: false,
            is_folder: false,
            for_lead: true,
            skills,
        };
        let hold = self.opens_run(on, how).await?;
        let held = Held::run(self, hold.clone());
        let process = &hold.process;
        let (writes, stops, exit) = (process.clone(), process.clone(), process.exit.clone());
        let input = told(self, move |bytes| {
            let writes = writes.clone();
            async move { writes.write(&bytes).await }
        });
        Ok(Agent {
            input: Box::new(input),
            output: Box::new(self.prints(process)),
            ended: Box::pin(async move {
                let Ok(exit) = exit.known_then().await else {
                    return Ended::default();
                };
                Ended {
                    code: exit.code,
                    is_stopped: exit.outcome == Outcome::Stopped,
                    // What the worker said of it, as where it couldn't launch the agent once the run was ready.
                    reason: Some(exit.problem).filter(|problem| !problem.is_empty()),
                }
            }),
            stop: Box::pin(async move { drop(stops.stop().await) }),
            path: process.facts.workspace_path.clone(),
            tool_port: hold.tool_port,
            skills_path: process.facts.skills_path.clone(),
            local_mcp: process.facts.local_mcp.clone(),
            checkpoint: self.canvases_first(&hold),
            opened: Some(hold.opened.clone()),
            held,
        })
    }

    /// What a run's own agent prints, its worker waiting while it isn't read.
    fn prints(&self, process: &Process) -> DuplexStream {
        use tokio::io::AsyncWriteExt;

        let (reads, mut writes) = tokio::io::duplex(TOLD_WAITS);
        let output = process.take_output();
        self.background()
            .run("Workers.agentOutput", &self.0.scope, |_| async move {
                let Some(mut output) = output else { return };
                while let Some(bytes) = output.recv().await {
                    if writes.write_all(&bytes).await.is_err() {
                        return;
                    }
                }
            });
        reads
    }
}

/// A folder within another, by their paths there: either may be empty.
pub(super) fn within(folder: &str, inner: &str) -> String {
    match (folder, inner) {
        ("", inner) => inner.to_owned(),
        (folder, "") => folder.to_owned(),
        (folder, inner) => format!("{folder}/{inner}"),
    }
}
