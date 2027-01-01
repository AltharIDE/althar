//! A task's work on its worker, brought back and pushed from there (packages/runtime/src/workspace/workers/workerPush.ts).
//!
//! A task whose lead works on a worker has its work there: the worker's checkout is the task's own copy of it. Before the workspace
//! ships, merges or pushes the task, settles a conflict round on it, moves it, or pushes its lead's commits as a turn ends, the worker
//! sends its commits the workspace doesn't have, as a git bundle over its own connection, and the workspace fetches them into its
//! worktree: nothing of the work is copied any other way, and nothing goes to the code host on the way (ADR-103). The branch the pull
//! request follows goes up after what holds it from the computer that owns the work: the folder its worker keeps for the task, with the
//! sign-in the workspace lends ([`WorkBack::push_to`]), or the workspace's copy where the worker keeps none.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_git::environment::Variables;
use althar_git::remotes::{PUSHED, Push};
use althar_git::sign_in::Target;
use althar_git::{Git, GitFailed, GitFailure};
use althar_kit::background::KeyedLock;
use althar_kit::clock::{SharedClock, iso_of_millis};
use althar_kit::errors::{ErrorCode, NotInWorkspaceWhy, PlacementRefusedWhy, PushRefusal};
use althar_kit::js::{self, patterns};
use althar_record::Ledger;
use althar_rt_store::cards::touch_card;
use althar_rt_store::device::this_device;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use althar_rt_workers::execution::{
    At, Away, Behind, BranchPush, Execution, FROM_WORKER, NotPushed, PushFailed, SentBack,
};
use althar_rt_workers::placement::{called, listed_as, name_of};
use althar_rt_workers::runs::checkout::is_remote_url;
use althar_rt_workers::runs::files::Ref;
use althar_rt_workers::runs::settled::Refused;
use futures_util::future::BoxFuture;
use rusqlite::Connection;

use super::opening::worker_of;
use crate::code_hosts::push_failure::push_failure_of;

/// Where the workspace keeps what its own copy had that the worker's work moved past, so nothing of it is lost.
const LEFT_HERE: &str = "refs/althar/left/";

patterns! {
    HOST_KEY = any_case(r"host key verification failed");
    NOT_FOUND = any_case(r"repository not found|returned error: 404");
}

/// What sends a task's work back from its worker and pushes its branch from there: the workers, or a test's.
pub trait SendsWork: Send + Sync {
    /// The worker as the person named it, connected or not.
    fn called(&self, project_id: &str, worker_id: &str) -> String;

    /// None where the workspace has all of it, as nothing of the task is on a worker.
    fn sends<'a>(
        &'a self,
        _at: At<'a>,
        _known: &'a [String],
    ) -> BoxFuture<'a, Result<Option<SentBack>, PushFailed>> {
        Box::pin(async { Ok(None) })
    }

    /// False where the workspace pushes its own copy.
    fn pushes<'a>(
        &'a self,
        _at: At<'a>,
        _push: BranchPush,
    ) -> BoxFuture<'a, Result<bool, PushFailed>> {
        Box::pin(async { Ok(false) })
    }

    /// The workers connected now.
    fn connected(&self) -> Vec<String> {
        Vec::new()
    }

    /// The worker's name, while it is connected to the project.
    fn listed_as(&self, _project_id: &str, _worker_id: &str) -> Option<String> {
        None
    }

    /// Whose work of a worktree's task the workspace's copy may not have, and why, as things stand: the worker isn't asked.
    fn away(&self, _worktree: &str) -> Option<Away> {
        None
    }

    /// Puts files in the task's folder there where it is open, each beneath the folder's `.althar`: `above`, above the repositories of a
    /// task that has several.
    fn puts<'a>(
        &'a self,
        _at: At<'a>,
        _files: Vec<(String, Vec<u8>)>,
        _above: bool,
    ) -> BoxFuture<'a, Result<(), Refused>> {
        Box::pin(async { Ok(()) })
    }

    /// Brings refs to the task's folder there, now where it is open, else as it next opens.
    fn brings<'a>(&'a self, _at: At<'a>, _refs: &'a [Ref]) -> BoxFuture<'a, Result<(), Refused>> {
        Box::pin(async { Ok(()) })
    }
}

impl SendsWork for Execution {
    fn called(&self, project_id: &str, worker_id: &str) -> String {
        called(self, project_id, worker_id)
    }

    fn sends<'a>(
        &'a self,
        at: At<'a>,
        known: &'a [String],
    ) -> BoxFuture<'a, Result<Option<SentBack>, PushFailed>> {
        Box::pin(self.pushes_from(at, known))
    }

    fn pushes<'a>(
        &'a self,
        at: At<'a>,
        push: BranchPush,
    ) -> BoxFuture<'a, Result<bool, PushFailed>> {
        Box::pin(self.pushes_branch(at, push))
    }

    fn connected(&self) -> Vec<String> {
        use althar_rt_workers::enrolled::WorkersHere as _;
        let enrolled = self.enrolled().unwrap_or_default().into_iter();
        let connected = enrolled.filter(|one| one.is_connected());
        connected.map(|one| one.worker_id).collect()
    }

    fn listed_as(&self, project_id: &str, worker_id: &str) -> Option<String> {
        listed_as(self, project_id, worker_id)
    }

    fn away(&self, worktree: &str) -> Option<Away> {
        Self::away(self, worktree)
    }

    fn puts<'a>(
        &'a self,
        at: At<'a>,
        files: Vec<(String, Vec<u8>)>,
        above: bool,
    ) -> BoxFuture<'a, Result<(), Refused>> {
        let files = files.into_iter().map(|(path, bytes)| (path, bytes.into()));
        Box::pin(self.puts_files(at, files.collect(), above))
    }

    fn brings<'a>(&'a self, at: At<'a>, refs: &'a [Ref]) -> BoxFuture<'a, Result<(), Refused>> {
        Box::pin(async move { self.brings_refs(at, refs).await.map(drop) })
    }
}

/// A task's work on its worker that didn't come: why, the worker by its name, and what git said there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotInWorkspace {
    pub name: String,
    pub why: NotInWorkspaceWhy,
    pub said: Option<String>,
    /// All of it in words, as a call refused for it says it.
    pub words: String,
}

impl NotInWorkspace {
    pub fn code(&self) -> ErrorCode {
        code_of(self.why, &self.name, self.said.as_deref())
    }

    /// Whether its worker isn't connected: it comes back by itself once it is, with nothing for the person to try.
    pub fn is_away(&self) -> bool {
        self.why == NotInWorkspaceWhy::Kept
    }

    /// What a task's card says of it.
    pub fn on_card(&self) -> String {
        if self.is_away() {
            return format!(
                "{} isn’t connected. The lead’s work there comes in once it’s back.",
                self.name
            );
        }
        self.words.clone()
    }
}

fn code_of(why: NotInWorkspaceWhy, name: &str, said: Option<&str>) -> ErrorCode {
    ErrorCode::NotInWorkspace {
        why,
        name: name.to_owned(),
        said: said.map(str::to_owned),
    }
}

/// Says a refusal's code in words, as a call refused for it does.
pub type Says = fn(&ErrorCode) -> String;

#[derive(Default)]
struct Kept {
    failed: HashMap<String, NotInWorkspace>,
    away: HashMap<String, String>,
}

/// Why each task's latest send from its worker failed, until one goes, and since when its worker has been away, kept while Althar runs:
/// the cards say it.
#[derive(Default)]
pub struct NotBack(Mutex<Kept>);

impl NotBack {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Why the task's last send from its worker failed, where it did.
    pub fn of(&self, task_id: &str) -> Option<NotInWorkspace> {
        self.kept().failed.get(task_id).cloned()
    }

    /// Since when the task's worker has been away, as its sends have found it since one last didn't: an outage of its own, so what the
    /// person put aside of one says nothing of the next.
    pub fn away_since(&self, task_id: &str) -> Option<String> {
        self.kept().away.get(task_id).cloned()
    }

    /// The tasks whose last send failed as their worker wasn't connected: each is tried again once it is.
    pub fn away_tasks(&self) -> Vec<String> {
        let kept = self.kept();
        let away = kept.failed.iter().filter(|(_, why)| why.is_away());
        away.map(|(task, _)| task.clone()).collect()
    }

    /// Keeps why one failed; whether its card says something else from it.
    fn fails(&self, task_id: &str, why: &NotInWorkspace, now: i64) -> bool {
        let mut kept = self.kept();
        let was = kept.failed.insert(task_id.to_owned(), why.clone());
        if !why.is_away() {
            kept.away.remove(task_id);
        } else if !kept.away.contains_key(task_id) {
            kept.away.insert(task_id.to_owned(), iso_of_millis(now));
        }
        was.is_none_or(|was| was.why != why.why || was.said != why.said)
    }

    /// Come back: what its card said of the last send that didn't is past; whether it said anything.
    fn comes(&self, task_id: &str) -> bool {
        let mut kept = self.kept();
        kept.away.remove(task_id);
        kept.failed.remove(task_id).is_some()
    }
}

/// Where a send from its worker moved the workspace's copy of a folder: from the head it had to the one it has now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brought {
    pub from: Option<String>,
    pub to: String,
}

struct Folder {
    id: String,
    worktree: PathBuf,
    branch: String,
    project_id: String,
    base: String,
    base_commit: Option<String>,
}

fn folders_of(
    connection: &Connection,
    task_id: &str,
    device_id: &str,
) -> Result<Vec<Folder>, ReadError> {
    rows(
        connection,
        "SELECT w.id, w.path, w.branch, w.project_id, coalesce(w.toward, b.default_base_ref, w.base_ref), w.base_commit
      FROM folders w
      JOIN repository_bindings b ON b.id = w.binding_id
      WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.state <> 'cleaned'
      ORDER BY b.created_at, b.rowid",
        [task_id, device_id],
        |row| {
            Ok(Folder {
                id: row.get(0)?,
                worktree: PathBuf::from(row.get::<_, String>(1)?),
                branch: row.get(2)?,
                project_id: row.get(3)?,
                base: row.get(4)?,
                base_commit: row.get(5)?,
            })
        },
    )
}

/// What bringing work back and pushing it stand on.
pub struct Parts {
    pub sends: Arc<dyn SendsWork>,
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub git: Git,
    pub clock: SharedClock,
    pub not_back: Arc<NotBack>,
    pub says: Says,
}

/// Tasks' work on their workers, brought back and pushed from there. Cloning it shares it.
#[derive(Clone)]
pub struct WorkBack(Arc<Shared>);

struct Shared {
    parts: Parts,
    /// One send of a task's work back at a time: two would fetch and move the same worktree at once.
    sending: KeyedLock,
}

/// How the worker's commits since what the workspace last took go onto the home's branch.
enum Again {
    /// There are none.
    Unchanged,
    /// One doesn't go on cleanly.
    Refused,
    Made(String),
}

fn telling(args: &[&str], cwd: &Path, stderr: &str, reason: String) -> GitFailed {
    GitFailed::from(GitFailure {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: cwd.to_owned(),
        stderr: stderr.to_owned(),
        reason: Some(reason),
        ..GitFailure::default()
    })
}

impl WorkBack {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Shared {
            parts,
            sending: KeyedLock::default(),
        }))
    }

    fn git(&self) -> &Git {
        &self.0.parts.git
    }

    /// Why tasks' latest sends failed.
    pub fn not_back(&self) -> &NotBack {
        &self.0.parts.not_back
    }

    /// The worker a task's accepted plan puts it on.
    pub async fn worker_of(&self, task_id: &str) -> Result<Option<String>, ReadError> {
        let task = task_id.to_owned();
        let read = move |connection: &Connection| worker_of(connection, &task);
        self.0.parts.reads.run(Lane::Interactive, read).await
    }

    /// A task's worker, and its project.
    async fn placed(&self, task_id: &str) -> Result<Option<(String, String)>, ReadError> {
        let task = task_id.to_owned();
        let read = move |connection: &Connection| {
            let Some(worker) = worker_of(connection, &task)? else {
                return Ok(None);
            };
            let its = "SELECT project_id FROM tasks WHERE id = ?1";
            let project: Option<String> = first(connection, its, [&task], |row| row.get(0))?;
            Ok(project.map(|project| (worker, project)))
        };
        self.0.parts.reads.run(Lane::Interactive, read).await
    }

    /// Why a task can't move to Local where it is now: it runs on a worker, whose folder there is its work, and the person's checkout is
    /// on the workspace. It goes to the workspace first, then to Local; none where it runs on the workspace.
    pub async fn local_refusal(&self, task_id: &str) -> Result<Option<ErrorCode>, ReadError> {
        let placed = self.placed(task_id).await?;
        Ok(placed.map(|(worker_id, project_id)| {
            let listed = self.0.parts.sends.listed_as(&project_id, &worker_id);
            ErrorCode::PlacementRefused {
                why: PlacementRefusedWhy::OnWorker,
                name: Some(listed.unwrap_or_else(|| name_of(&worker_id, None))),
                count: None,
                most: None,
                free_mib: None,
                model: None,
                problem: None,
                workspace: Some(this_device().to_owned()),
                host: None,
                repository: None,
                sign_in: None,
            }
        }))
    }

    /// A refusal's code in words, as a call refused for it says it.
    pub fn says(&self, code: &ErrorCode) -> String {
        (self.0.parts.says)(code)
    }

    /// A task's work in one of these worktrees that its worker still has and hasn't sent, as things stand, without asking the worker:
    /// its folder there open, or kept there while the worker is away.
    pub fn still_there<'a>(
        &self,
        project_id: &str,
        worktrees: impl IntoIterator<Item = &'a Path>,
    ) -> Option<NotInWorkspace> {
        let sends = &self.0.parts.sends;
        worktrees.into_iter().find_map(|worktree| {
            let away = sends.away(&worktree.to_string_lossy())?;
            let why = match away.why {
                None => NotInWorkspaceWhy::Push,
                Some(Behind::Kept) => NotInWorkspaceWhy::Kept,
                Some(_) => return None,
            };
            let name = sends.called(project_id, &away.worker_id);
            let words = self.says(&code_of(why, &name, None));
            Some(NotInWorkspace {
                name,
                why,
                said: None,
                words,
            })
        })
    }

    /// Brings refs the workspace fetched for a task into its checkout on its worker, where it works on one (true): at once where its folder
    /// is open there, else as it next opens. False where it works here, as its worktree shares the repository's refs already. Fails with
    /// words to show, as for a worker too old to take them.
    pub async fn bring(
        &self,
        task_id: &str,
        worktree: &Path,
        refs: &[Ref],
    ) -> Result<bool, String> {
        let placed = self.placed(task_id).await.map_err(|error| {
            tracing::warn!(%error, "Could not tell where a task works");
            "Althar couldn’t read where the task works.".to_owned()
        })?;
        let Some((worker_id, project_id)) = placed.filter(|_| !refs.is_empty()) else {
            return Ok(false);
        };
        let worktree = worktree.to_string_lossy();
        let at = At {
            worker_id: &worker_id,
            project_id: &project_id,
            worktree: &worktree,
        };
        let brought = self.0.parts.sends.brings(at, refs).await;
        brought.map(|()| true).map_err(|error| error.message)
    }

    /// Puts files of a canvas in a task's folder on its worker, where it works on one and the folder is open there. Above its repositories
    /// where it has several, which no checkout carries; else in `folder`, its worktree here. Fails with words to show.
    pub async fn puts_canvas(
        &self,
        task_id: &str,
        folder: &str,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<(), ActError> {
        let Some((worker_id, project_id)) = self.placed(task_id).await? else {
            return Ok(());
        };
        let task = task_id.to_owned();
        let worktrees = move |connection: &Connection| {
            let worktrees = "SELECT path FROM folders WHERE task_id = ?1 AND access = 'write' AND state = 'ready' ORDER BY rowid";
            rows(connection, worktrees, [&task], |row| {
                row.get::<_, String>(0)
            })
        };
        let worktrees = self.0.parts.reads.run(Lane::Interactive, worktrees).await?;
        let above = worktrees.len() > 1;
        let worktree = worktrees.first().filter(|_| above);
        let at = At {
            worker_id: &worker_id,
            project_id: &project_id,
            worktree: worktree.map_or(folder, String::as_str),
        };
        let put = self.0.parts.sends.puts(at, files, above).await;
        put.map_err(|error| {
            ActError::from(ReadError::Refused {
                by: "AgentRequestFailed",
                words: error.message,
            })
        })
    }

    /// The tasks whose work waits for a worker that is connected again.
    pub async fn comes_back(&self) -> Result<Vec<String>, ReadError> {
        let away = self.not_back().away_tasks();
        if away.is_empty() {
            return Ok(away);
        }
        let connected = self.0.parts.sends.connected();
        let mut back = Vec::new();
        for task_id in away {
            let worker = self.worker_of(&task_id).await?;
            if worker.is_some_and(|worker| connected.contains(&worker)) {
                back.push(task_id);
            }
        }
        Ok(back)
    }

    /// Refused where a task's worker couldn't send its work ([`WorkBack::from_worker`]): nothing goes out of the workspace's copy behind
    /// it.
    pub async fn back_first(&self, task_id: &str) -> Result<(), ActError> {
        match self.from_worker(task_id, None).await? {
            None => Ok(()),
            Some(refused) => Err(ActError::from(refused.code())),
        }
    }

    /// A task's work on its worker sent from there and taken into the workspace's worktree: none where it came, or the task works here;
    /// else why not, said on its card until one comes. One at a time for a task, whoever asks. `brought` is told, by folder, where each
    /// copy it moved is now.
    pub async fn from_worker(
        &self,
        task_id: &str,
        brought: Option<&mut HashMap<String, Brought>>,
    ) -> Result<Option<NotInWorkspace>, ReadError> {
        let sending = self.sent_and_taken(task_id, brought);
        self.0.sending.with_lock(task_id, sending).await
    }

    async fn sent_and_taken(
        &self,
        task_id: &str,
        mut brought: Option<&mut HashMap<String, Brought>>,
    ) -> Result<Option<NotInWorkspace>, ReadError> {
        let Parts {
            sends,
            reads,
            instance,
            not_back,
            clock,
            ..
        } = &self.0.parts;
        let (task, device) = (task_id.to_owned(), instance.device_id.clone());
        let read = move |connection: &Connection| {
            let Some(worker) = worker_of(connection, &task)? else {
                return Ok(None);
            };
            Ok(Some((worker, folders_of(connection, &task, &device)?)))
        };
        let found: Option<(String, Vec<Folder>)> = reads.run(Lane::Interactive, read).await?;
        let Some((worker_id, folders)) = found else {
            return Ok(None);
        };
        for folder in &folders {
            let worktree = folder.worktree.to_string_lossy();
            let at = At {
                worker_id: &worker_id,
                project_id: &folder.project_id,
                worktree: &worktree,
            };
            let known = self.known_in(folder).await;
            let failed = match sends.sends(at, &known).await {
                Ok(None) => continue,
                Err(failed) => {
                    let why = match failed.why {
                        NotPushed::Away => NotInWorkspaceWhy::Kept,
                        NotPushed::Refused => NotInWorkspaceWhy::Push,
                        NotPushed::Old => NotInWorkspaceWhy::Old,
                    };
                    (why, failed.said)
                }
                Ok(Some(sent)) => match self.taken_in(folder, sent).await {
                    Ok(moved) => {
                        if let (Some(moved), Some(brought)) = (moved, brought.as_deref_mut()) {
                            brought.insert(folder.id.clone(), moved);
                        }
                        continue;
                    }
                    Err(failed) => {
                        let why = failed.reason.as_ref().unwrap_or(&failed.stderr);
                        let said = format!(
                            "It came from there, but this computer couldn’t take it in: {why}"
                        );
                        (NotInWorkspaceWhy::Push, said)
                    }
                },
            };
            let (why, said) = failed;
            let name = sends.called(&folder.project_id, &worker_id);
            let said = Some(said).filter(|said| !said.is_empty());
            let words = (self.0.parts.says)(&code_of(why, &name, said.as_deref()));
            let refused = NotInWorkspace {
                name,
                why,
                said,
                words,
            };
            // Its card says why, beside Try again, from now: worked out again where it says something new.
            if not_back.fails(task_id, &refused, clock.now_millis()) {
                self.card_moved(task_id).await;
            }
            return Ok(Some(refused));
        }
        if not_back.comes(task_id) {
            self.card_moved(task_id).await;
        }
        Ok(None)
    }

    async fn card_moved(&self, task_id: &str) {
        let task = task_id.to_owned();
        let touches = move |writing: &althar_record::Writing<'_>| touch_card(writing, &task);
        let touched: Result<(), ActError> = self.0.parts.ledger.write(None, touches).await;
        if let Err(error) = touched {
            tracing::debug!(%error, "A task's card wasn't looked at again as its worker sent");
        }
    }

    /// The commits the workspace has of a task's repository that the worker may share, so only what it hasn't comes.
    async fn known_in(&self, folder: &Folder) -> Vec<String> {
        let base = &folder.base;
        let names = [
            "HEAD".to_owned(),
            format!("{FROM_WORKER}{}", folder.branch),
            format!("refs/heads/{base}"),
            format!("refs/remotes/origin/{base}"),
            folder.base_commit.clone().unwrap_or_default(),
        ];
        let names = names.each_ref().map(String::as_str);
        let commits = self.git().commits_of(&folder.worktree, &names).await;
        let mut known: Vec<String> = Vec::new();
        for commit in commits.into_iter().flatten() {
            if !known.contains(&commit) {
                known.push(commit);
            }
        }
        known
    }

    /// The workspace's worktree moved to what its worker sent: its commits fetched from the bundle it sent (or there already), then its
    /// branch and files set there. What the workspace's copy had of its own that the worker's didn't (commits only here, what is staged
    /// here, and what its files have, tracked or not) is kept under `refs/althar/left/` first, never lost; where it can't be kept,
    /// nothing moves. Where the workspace's branch holds the worker's work already on a history of its own, as the branch for a pull
    /// request after a squash-merge holds it, the branch stays on it and takes only the worker's commits since, made again there
    /// ([`WorkBack::made_again_here`]): never back onto the history it left. Where those don't go on cleanly, nothing moves, and it says
    /// so. Nothing is published by it: the branch goes up from the workspace's copy, as a task's that works here does. Where the copy
    /// moved, from where to where; none where it stayed.
    async fn taken_in(
        &self,
        folder: &Folder,
        sent: SentBack,
    ) -> Result<Option<Brought>, GitFailed> {
        let (git, worktree) = (self.git(), folder.worktree.as_path());
        let into = format!("{FROM_WORKER}{}", folder.branch);
        // What the workspace last took of the worker for this branch, before this send moves it.
        let took = git.commits_of(worktree, &[&into]).await;
        let took = took.into_iter().next().flatten();
        match &sent.bundle {
            None => {
                git.git(worktree, ["update-ref", &into, &sent.commit])
                    .await?;
            }
            Some(bundle) => {
                let from = bundle.path.to_string_lossy();
                let spec = format!("+HEAD:{into}");
                let quietly = [
                    "fetch",
                    "--quiet",
                    "--no-tags",
                    "--no-write-fetch-head",
                    &from,
                    &spec,
                ];
                git.git(worktree, quietly).await?;
            }
        }
        // What the workspace took counts as taken once its branch has moved to it: where anything after the fetch fails, the send is
        // taken in again next time from where the workspace was, and what it sent is kept by its own ref meanwhile.
        let moved = self
            .moved_to(folder, &into, took.as_deref(), &sent.commit)
            .await;
        if moved.is_err() {
            let kept = format!("{LEFT_HERE}{}/sent", folder.branch);
            let kept = git.outcome(worktree, ["update-ref", &kept, &sent.commit]);
            if kept.await.is_ok() {
                let back = match &took {
                    None => ["update-ref", "-d", &into],
                    Some(took) => ["update-ref", &into, took],
                };
                git.outcome(worktree, back).await;
            }
        }
        moved
    }

    async fn moved_to(
        &self,
        folder: &Folder,
        into: &str,
        took: Option<&str>,
        commit: &str,
    ) -> Result<Option<Brought>, GitFailed> {
        let (git, worktree) = (self.git(), folder.worktree.as_path());
        let bases = [
            format!("refs/heads/{}", folder.base),
            format!("refs/remotes/origin/{}", folder.base),
        ];
        let names = [into, "HEAD", &bases[0], &bases[1]];
        let mut found = git.commits_of(worktree, &names).await.into_iter();
        let (at, here) = (found.next().flatten(), found.next().flatten());
        let tips: Vec<String> = found.flatten().collect();
        let Some(at) = at.filter(|at| at == commit) else {
            let said = "what it sent wasn’t its head";
            return Err(GitFailed::telling(&["fetch"], worktree, said));
        };
        if here.as_ref() == Some(&at) {
            return Ok(None);
        }
        let mut to = at.clone();
        let mut behind = true;
        if let Some(here) = &here {
            behind = self.is_on(worktree, here, &at).await;
            if !behind {
                let tips: Vec<&str> = tips.iter().map(String::as_str).collect();
                let made = self
                    .made_again_here(worktree, took, [&at, here], &tips)
                    .await?;
                match made {
                    None => {}
                    Some(Again::Unchanged) => return Ok(None),
                    Some(Again::Refused) => {
                        let reason = "its newer commits don’t go cleanly onto the branch here, so the branch stayed where it was.";
                        return Err(telling(
                            &["merge-tree"],
                            worktree,
                            "conflict",
                            reason.to_owned(),
                        ));
                    }
                    Some(Again::Made(made)) => (to, behind) = (made, true),
                }
            }
        }
        let kept = self.kept_files(worktree).await.map_err(|failed| {
            let said = Some(js::trim(&failed.stderr)).filter(|said| !said.is_empty());
            let said = said.unwrap_or("git failed");
            let reason = format!(
                "what this computer’s copy has that isn’t committed couldn’t be kept, so it wasn’t moved ({said})."
            );
            let args: Vec<&str> = failed.args.iter().map(String::as_str).collect();
            telling(&args, &failed.cwd, &failed.stderr, reason)
        })?;
        let [staged, files] = kept;
        let own = here.clone().filter(|_| !behind);
        for (name, commit) in [("staged", staged), ("files", files), ("commits", own)] {
            if let Some(commit) = commit {
                let kept = format!("{LEFT_HERE}{}/{name}", folder.branch);
                git.git(worktree, ["update-ref", &kept, &commit]).await?;
            }
        }
        git.git(worktree, ["reset", "--hard", "--quiet", &to])
            .await?;
        Ok(Some(Brought { from: here, to }))
    }

    /// Whether `commit` is in what `tip` is on.
    async fn is_on(&self, worktree: &Path, commit: &str, tip: &str) -> bool {
        let args = ["merge-base", "--is-ancestor", commit, tip];
        self.git().outcome(worktree, args).await.is_ok()
    }

    /// The worker's commits since what the workspace last took of it (`took`), made again on the home's branch, where that branch holds
    /// what it took on a history of its own, as a branch made again after a squash-merge or credited does. Where nothing
    /// says what it took, only where the branch's files were the worker's at some commit, and its commits since make the worker's files
    /// exactly. None where neither holds: the workspace's own work isn't the worker's.
    async fn made_again_here(
        &self,
        worktree: &Path,
        took: Option<&str>,
        [at, here]: [&str; 2],
        tips: &[&str],
    ) -> Result<Option<Again>, GitFailed> {
        let git = self.git();
        if let Some(took) = took
            && self.is_on(worktree, took, at).await
            && !self.is_on(worktree, took, here).await
        {
            // Along its first parents: a merge it made there, of the default branch say, goes as what it brought.
            let since = format!("{took}..{at}");
            let list = ["rev-list", "--reverse", "--first-parent", &since];
            let listed = git.git(worktree, list).await?;
            let since: Vec<&str> = listed
                .split('\n')
                .filter(|commit| !commit.is_empty())
                .collect();
            let made = git.made_again_on(worktree, here, &since).await;
            return Ok(Some(match made {
                None => Again::Refused,
                Some(made) if made == here => Again::Unchanged,
                Some(made) => Again::Made(made),
            }));
        }
        let Some(same) = git.same_work_on(worktree, here, at, tips).await else {
            return Ok(None);
        };
        let after: Vec<&str> = same.after.iter().map(String::as_str).collect();
        let Some(made) = git.made_again_on(worktree, here, &after).await else {
            return Ok(None);
        };
        if !git.same_tree(worktree, &made, at).await {
            return Ok(None);
        }
        Ok(Some(match made == here {
            true => Again::Unchanged,
            false => Again::Made(made),
        }))
    }

    /// What the workspace's copy has that isn't committed, kept as two commits on its head: what is staged, as its own index has it, and
    /// what is in its files, tracked or not (what git ignores aside). Fails where git can't make either, so the copy isn't moved over what
    /// couldn't be kept.
    async fn kept_files(&self, worktree: &Path) -> Result<[Option<String>; 2], GitFailed> {
        let git = self.git();
        let at = ["rev-parse", "--path-format=absolute", "--git-path", "index"];
        let index = PathBuf::from(git.git(worktree, at).await?);
        let staged = async |env: Variables, own: &Path| {
            // A copy of its own index: what is staged, read as it is, not as the files have it since.
            let (from, to) = (index.clone(), own.to_owned());
            let copied = tokio::task::spawn_blocking(move || std::fs::copy(from, to)).await;
            let copied = copied.unwrap_or_else(|gone| Err(std::io::Error::other(gone)));
            copied
                .map_err(|error| GitFailed::telling(&["index"], worktree, error.to_string()))
                .map(|_| env)
        };
        let staged = self.kept_as(worktree, ("staged", "staged"), staged).await?;
        let files = async |env: Variables, _: &Path| {
            git.git_with(env.clone(), worktree, ["read-tree", "HEAD"])
                .await?;
            git.git_with(env.clone(), worktree, ["add", "-A", "--", "."])
                .await?;
            Ok(env)
        };
        let files = self
            .kept_as(worktree, ("files", "in its files"), files)
            .await?;
        Ok([staged, files])
    }

    /// A commit, on the home copy's head, of the tree `fill` makes in an index of its own (the real one left as it is), or none where it
    /// is the head's own tree: what the copy has in it, kept before the copy moves.
    async fn kept_as(
        &self,
        worktree: &Path,
        (name, what): (&str, &str),
        fill: impl AsyncFnOnce(Variables, &Path) -> Result<Variables, GitFailed>,
    ) -> Result<Option<String>, GitFailed> {
        let git = self.git();
        let named = format!("althar-left-{name}");
        let at = ["rev-parse", "--path-format=absolute", "--git-path", &named];
        let index = git.git(worktree, at).await?;
        let own = PathBuf::from(&index);
        let kept = async {
            let env = Variables::from([("GIT_INDEX_FILE".to_owned(), index)]);
            let env = fill(env, &own).await?;
            let tree = git.git_with(env, worktree, ["write-tree"]).await?;
            if tree == git.git(worktree, ["rev-parse", "HEAD^{tree}"]).await? {
                return Ok(None);
            }
            let who = git.committer_identity(worktree, git.environment()).await;
            let words = format!("What this copy had {what}, that its worker didn’t");
            let commits = ["commit-tree", &tree, "-p", "HEAD", "-m", &words];
            git.git_with(who.env, worktree, commits).await.map(Some)
        };
        let kept = kept.await;
        if let Err(error) = tokio::fs::remove_file(&own).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "Could not remove the index a worker task’s copy was kept with");
        }
        kept
    }

    /// Pushes a task's branch to its code host from the computer that owns its work (ADR-103): from its folder on its worker, where the
    /// worker keeps one, with the sign-in the workspace lends (the connection's, or the workspace git's own), the commit brought there
    /// first where the workspace made it; with nothing to lend, as the worker's own git signs in there. Else, from the workspace's copy:
    /// where the worker keeps no folder, can't be reached, or can't reach the host. The workspace's copy has all of the work by now
    /// ([`WorkBack::back_first`]), so what goes up from here is the same commits. Refused there for what it pushed, it fails as git's push
    /// here would, with git's words.
    pub async fn push_to(
        &self,
        task_id: &str,
        cwd: &Path,
        target: &Target,
        branch: &str,
        push: Push<'_>,
    ) -> Result<(), GitFailed> {
        let git = self.git();
        let here = async || git.push_to(cwd, target, branch, push).await.map(drop);
        let placed = self.placed(task_id).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not tell where a task works, so its branch goes up from here");
            None
        });
        let Some((worker_id, project_id)) = placed else {
            return here().await;
        };
        if !is_remote_url(&target.url) {
            return here().await;
        }
        // Lent for this push alone, never kept there.
        let lent = match &target.header {
            Some(header) => Some(header.clone()),
            None => git.git_sign_in_for(cwd, &target.url).await,
        };
        let commit = format!("{}^{{commit}}", push.commit.unwrap_or("HEAD"));
        let resolved = git.git(cwd, ["rev-parse", "--verify", &commit]).await?;
        let onto = push.onto.unwrap_or(branch);
        let worktree = cwd.to_string_lossy();
        let at = At {
            worker_id: &worker_id,
            project_id: &project_id,
            worktree: &worktree,
        };
        let is_lent = lent.is_some();
        let goes = BranchPush {
            url: target.url.clone(),
            header: lent,
            commit: resolved.clone(),
            branch: onto.to_owned(),
            lease: push.lease.map(str::to_owned),
        };
        let failed = match self.0.parts.sends.pushes(at, goes).await {
            Ok(false) => return here().await,
            Ok(true) => {
                // Pushed by URL from there: Althar keeps its own ref of what it pushed, here, as a push from here does.
                let kept = format!("{PUSHED}{branch}");
                git.outcome(cwd, ["update-ref", &kept, &resolved]).await;
                return Ok(());
            }
            Err(failed) => failed,
        };
        if failed.why == NotPushed::Refused {
            let spec = format!("{resolved}:refs/heads/{onto}");
            let args = ["push", target.url.as_str(), &spec];
            let refused = GitFailed::telling(&args, cwd, failed.said.as_str());
            if !is_unreached_from(&refused, is_lent) {
                return Err(refused);
            }
        }
        tracing::warn!(
            said = failed.said,
            "A task’s branch goes up from the workspace: its worker couldn’t push it"
        );
        here().await
    }
}

/// A worker's push refused for how it reached the host, not for what it pushed: its network, or, with nothing lent, its own sign-in
/// there. The workspace's git, which reaches it as the person's own, pushes the same commits instead.
fn is_unreached_from(failed: &GitFailed, lent: bool) -> bool {
    let why = push_failure_of(failed).map(|(why, _)| why);
    if why == Some(PushRefusal::Unreachable) || HOST_KEY.test(&failed.stderr) {
        return true;
    }
    let is_sign_in = matches!(why, Some(PushRefusal::Denied | PushRefusal::Forbidden));
    !lent && (is_sign_in || NOT_FOUND.test(&failed.stderr))
}
