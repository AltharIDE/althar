//! What the person runs of a project with no agent (packages/runtime/src/workspace/launches; ADR-021): Althar starts it, in
//! a copy of the default branch, a task's own worktree, or a copy of a branch or a pull request, reads what it prints for
//! where it answers, and stops it whole, with all it started.
//!
//! No run outlives Althar. As Althar stops, each is asked to and then killed; where Althar itself is killed, or crashes, the
//! system lets go of what ties the run to it, a pipe its group's shell waits on, or its job on Windows, and the group goes
//! with it (`agents::processes`). None is ever looked for by its pid: only what holds it as Althar's stops it.

pub mod files_named;
mod going;
mod kept_runs;
mod launch;
pub mod listed;
mod places;
pub mod preview;
pub mod printed;
mod recording;
mod refs;
pub mod run_process;
mod running;
mod runs;
mod starting;
pub mod terminals;
mod there;
mod told;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use althar_agents::processes::{Processes, clean_up};
use althar_git::Git;
use althar_kit::background::{AfterOpen, Background, KeyedLock, Scope};
use althar_kit::files::TaskRoot;
use althar_record::{Cause, Ledger, WriteError};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Instance, Lane, Reads};

use crate::connections::fetches::Fetches;
use crate::projects::on_disk;
use crate::setups::Setups;
use crate::workers::opening::Openings;
use crate::worktrees::bring_back::Folders;
use crate::worktrees::copies::Copies;

pub use going::LaunchesGo;
pub use launch::{Ref, RefKind, RunningLaunch, ShownLaunch, wire_of};
pub use runs::Changes;

use launch::Launch;
use recording::Over;
use runs::Runs;

/// Where the copies of branches and pull requests that runs run from are, in a project's folder under Althar's worktrees:
/// one a run, gone with it.
const BRANCH_COPIES: &str = ".runs";
/// Where the copy of each repository's default branch that runs run from is.
const RUN_COPIES: &str = ".run";

/// What the runs stand on.
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    /// This launch's id.
    pub launch: Arc<str>,
    pub git: Git,
    /// Where Althar's worktrees are.
    pub worktree_root: TaskRoot,
    pub processes: Processes,
    pub copies: Arc<Copies>,
    pub folders: Arc<Folders>,
    pub setups: Setups,
    pub fetches: Fetches,
    /// How tasks' folders open on their workers.
    pub openings: Openings,
    pub after_open: AfterOpen,
    pub background: Background,
    /// Every run lives in it: closed, as Althar stops, each run's process group is stopped.
    pub scope: Scope,
}

/// What the person asked to run.
#[derive(Clone, Debug)]
pub struct Asked {
    pub project_id: String,
    /// The task to run it in the worktree of; none for a copy of the default branch, or of what `ref` names.
    pub task_id: Option<String>,
    /// Which of the project's runnables; none for the first that says how it runs.
    pub runnable_id: Option<String>,
    /// Its repository, by its name or its slug.
    pub repository: Option<String>,
    /// The thread it was asked for in, where its card goes.
    pub thread_id: Option<String>,
    pub r#ref: Option<Ref>,
}

/// What the person runs, and has run, while this runtime goes on. Cloning it shares it.
#[derive(Clone)]
pub struct Launches(Arc<Inner>);

struct Inner {
    parts: Parts,
    runs: Arc<Runs>,
    /// One run starts at a time in a place: a second asking waits until the first is among the runs, so it neither freshens
    /// the copy under it nor starts the same one twice.
    starting: KeyedLock,
    /// The branch each repository's run copy was made of, by binding: what a run there runs, which stays as it was while one
    /// runs there, even where the project's Work toward has moved since (ADR-093).
    copied_of: Mutex<HashMap<String, String>>,
}

/// The key one run starts under at a time: a project's default branch's, or a task's worktrees'.
fn place_key(project_id: &str, task_id: Option<&str>) -> String {
    format!("{project_id}:{}", task_id.unwrap_or_default())
}

/// The copies of branches earlier runs ran from, in the folders of the projects under Althar's worktrees: those where runs'
/// are, and any set aside to be removed as Althar went. Each a real folder of the name only Althar makes there, a task's
/// never starting with a dot; what a link leads to is never taken for one.
fn left_copies(worktree_root: &Path) -> Vec<PathBuf> {
    let folders = |at: &Path| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(at).into_iter().flatten().flatten();
        let real = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
        real.map(|entry| entry.path()).collect()
    };
    let is_theirs = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name == BRANCH_COPIES
            || name
                .strip_prefix(BRANCH_COPIES)
                .is_some_and(|rest| rest.starts_with('-'))
    };
    let projects = folders(worktree_root).into_iter();
    projects
        .flat_map(|project| folders(&project))
        .filter(is_theirs)
        .collect()
}

impl Launches {
    /// The runs of a runtime that starts: none yet. What an earlier one left is closed: its runs' cards, before anyone is
    /// answered, and the copies of branches they ran from, once the window has shown.
    pub async fn begin(parts: Parts) -> Self {
        let runs = Arc::new(Runs::default());
        let this = Self(Arc::new(Inner {
            parts,
            runs,
            starting: KeyedLock::new(),
            copied_of: Mutex::default(),
        }));
        if let Err(error) = this.close_cards().await {
            tracing::warn!(%error, "Could not close the cards of earlier runs");
        }
        this.clear_copies().await;
        // What tasks' leads kept for tasks whose worktrees went while Althar was away goes now, away from the start, as it
        // reads each repository's default branch.
        let (parts, dropping) = (&this.0.parts, this.clone());
        let work = async move { dropping.folders_gone(None).await };
        let (gate, name) = (parts.after_open.clone(), "Launches.drop_cleaned_up");
        parts.background.after_open(name, &parts.scope, gate, work);
        this
    }

    /// Removes the copies of branches earlier runs ran from: set aside at once, so none this launch makes is among them, and
    /// removed once the first screen is shown.
    async fn clear_copies(&self) {
        let parts = &self.0.parts;
        let (root, launch) = (parts.worktree_root.now(), parts.launch.clone());
        let aside = on_disk(move || {
            let moved = |copies: PathBuf| {
                if !copies.ends_with(BRANCH_COPIES) {
                    return Some(copies);
                }
                let aside = copies.with_file_name(format!("{BRANCH_COPIES}-{launch}"));
                // Where it can't be moved, as while something still has a file of it open, it is removed where it is, now.
                match std::fs::rename(&copies, &aside) {
                    Ok(()) => Some(aside),
                    Err(_) => {
                        clean_up(&copies, "copies of branches earlier runs ran from");
                        None
                    }
                }
            };
            let left = left_copies(&root).into_iter();
            left.filter_map(moved).collect::<Vec<_>>()
        });
        let aside = aside.await.unwrap_or_default();
        if aside.is_empty() {
            return;
        }
        let removing = async move {
            let work = move || {
                for copies in aside {
                    clean_up(&copies, "copies of branches earlier runs ran from");
                }
            };
            let _ = on_disk(work).await;
        };
        let (gate, name) = (parts.after_open.clone(), "Launches.clear_copies");
        parts
            .background
            .after_open(name, &parts.scope, gate, removing);
    }

    /// Starts one, or gives the one of it already going in its place, which two would want the port of.
    pub async fn start(&self, asked: Asked) -> Result<ShownLaunch, ActError> {
        match (&asked.r#ref, &asked.task_id) {
            (Some(_), Some(_)) => Err(places::refused(
                althar_kit::errors::LaunchRefusedWhy::BranchInWorktree,
            )),
            (Some(wanted), None) => self.start_ref(&asked, wanted.clone()).await,
            (None, _) => self.start_here(&asked).await,
        }
    }

    /// Stops one, with all it started, and takes it off the list; one that ended already is only taken off. It goes on to
    /// its end once begun, whoever asked. It never fails: what can't be recorded is logged.
    pub async fn stop(&self, id: &str) {
        let Some(launch) = self.0.runs.get(id) else {
            return;
        };
        let this = self.clone();
        let cause = Cause::answered();
        let stopping = async move {
            let stopping = this.stopping(launch);
            match cause {
                Some(cause) => cause.over(stopping).await,
                None => stopping.await,
            }
        };
        let parts = &self.0.parts;
        let work = parts
            .background
            .finish("Launches.stop", &parts.scope, stopping);
        work.join().await;
    }

    async fn stopping(&self, launch: Arc<Launch>) {
        let runs = &self.0.runs;
        // Its end is one thing or the other, decided at once: it had ended by itself, or it is stopped.
        let ended = {
            let mut now = launch.now();
            now.stopped |= now.ended.is_none();
            now.ended.is_some()
        };
        if ended {
            runs.forget(&launch);
            return runs.tell(&launch.project_id);
        }
        launch.stop.open();
        launch.closed.wait().await;
        launch.posted.wait().await;
        if runs.get(&launch.id).is_none() {
            return;
        }
        runs.forget(&launch);
        let recorded = async {
            let at = self.0.parts.ledger.making().timestamp()?;
            if launch.pid.is_some() {
                self.recorded_over(&launch.id, at.clone(), Over::Killed)
                    .await?;
            }
            Ok::<_, WriteError>(at)
        };
        match recorded.await {
            Ok(at) => launch.ends(launch::Ended {
                at,
                code: None,
                signal: None,
            }),
            Err(error) => {
                tracing::warn!(%error, "Could not record that a run was stopped");
            }
        }
        self.keep_card(&launch).await;
        runs.tell(&launch.project_id);
    }

    /// Takes one that ended by itself off the list.
    pub fn clear(&self, id: &str) {
        let ended = self.0.runs.get(id).filter(|launch| !launch.is_going());
        if let Some(launch) = ended {
            self.0.runs.forget(&launch);
            self.0.runs.tell(&launch.project_id);
        }
    }

    /// What one printed, as much of its end as is kept, to read; also of one lately off the list.
    pub fn output(&self, id: &str) -> Result<String, ActError> {
        let launch = self.0.runs.known(id);
        let launch = launch.ok_or_else(|| ActError::not_found("run", id))?;
        Ok(printed::readable(&launch.printed()))
    }

    /// A project's, in the order they started.
    pub fn of_project(&self, project_id: &str) -> Vec<ShownLaunch> {
        self.0.runs.of_project(project_id)
    }

    /// Those that go on, of every project, in the order they started.
    pub fn running(&self) -> Vec<RunningLaunch> {
        let going = self.0.runs.those(Launch::is_going).into_iter();
        let running = going.filter_map(|launch| {
            Some(RunningLaunch {
                pid: launch.pid?,
                project_id: launch.project_id.clone(),
                task_id: launch.task_id.clone(),
            })
        });
        running.collect()
    }

    /// The projects' runs as they change, from now on.
    pub fn watch(&self) -> Changes {
        self.0.runs.watch()
    }

    /// Whether something runs from a task's folder that started since `since`, or is starting to.
    pub fn using(&self, task_id: &str, since: &str) -> bool {
        self.0.runs.using(task_id, since)
    }

    /// A project is removed, or one of its tasks settled: its folders' setups stop, which a run that starts waits for, then
    /// its runs.
    pub(crate) async fn over(&self, project_id: &str, task_id: Option<&str>) {
        self.0.parts.setups.stop_all(project_id, task_id).await;
        self.stop_all(project_id, task_id).await;
    }

    /// Stops all of a project's, or of one of its tasks', and takes those that ended off the list. A task's starting
    /// meanwhile is on the list once it has, and goes with the rest.
    pub async fn stop_all(&self, project_id: &str, task_id: Option<&str>) {
        let stopping = self.stop_those(project_id, task_id);
        match task_id {
            None => stopping.await,
            Some(task) => {
                let key = place_key(project_id, task_id);
                self.0.starting.with_lock(&key, stopping).await;
                self.settle_there(task).await;
            }
        }
    }

    /// A task's folders on its worker that nothing runs in now close too, as one taken up after a restart would linger.
    async fn settle_there(&self, task_id: &str) {
        let parts = &self.0.parts;
        let (task_id, device_id) = (task_id.to_owned(), parts.instance.device_id.clone());
        let read = move |connection: &rusqlite::Connection| {
            let its = "SELECT path FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'write'";
            rows(connection, its, [task_id, device_id], |row| {
                row.get::<_, String>(0)
            })
        };
        match parts.reads.run(Lane::Interactive, read).await {
            Ok(worktrees) => parts.openings.execution.settles_folders(&worktrees),
            Err(error) => tracing::warn!(%error, "Could not read which folders a settled task has"),
        }
    }

    /// As [`Self::stop_all`], of those on the list now.
    pub(crate) async fn stop_those(&self, project_id: &str, task_id: Option<&str>) {
        let ours = self.0.runs.those(|one| {
            one.project_id == project_id
                && task_id.is_none_or(|task_id| one.task_id.as_deref() == Some(task_id))
        });
        futures_util::future::join_all(ours.iter().map(|one| self.stop(&one.id))).await;
    }
}
