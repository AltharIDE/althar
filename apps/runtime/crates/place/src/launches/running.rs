//! A run's process from its start to its end: recorded, spawned in a group Althar holds, and held by one piece of work that
//! has it stopped, whole, however it goes: as it ends by itself, as it is stopped, and as Althar stops.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::processes::{Owned, SpawnOptions, StderrTail, clean_up, remove_fully};
use althar_kit::background::{Latch, Loop, Scope};
use althar_kit::errors::LaunchRefusedWhy;
use althar_kit::files::FolderMark;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rt_workers::execution::Started;
use althar_rules::reach::RunCommand;
use althar_rules::system::Platform;
use tokio::process::{ChildStdin, ChildStdout};

use super::launch::{Copied, Ended, Launch, Now, ShownLaunch, locked};
use super::places::{Binding, Kept, refused};
use super::preview::{Preview, preview_address, preview_port};
use super::printed::{Printed, read_output, serving_at};
use super::recording::Over;
use super::run_process::{COMPOSE, RUN, WORK, compose_of, line_of, run_spec, work_of};
use super::{Launches, on_disk};

/// How long a run is given to end, once asked, before it is killed.
const GRACE: Duration = Duration::from_secs(2);
/// How long what a run printed last is waited for, once its group has gone: something of it that left its group can hold
/// the pipes open.
const DRAINED: Duration = Duration::from_secs(1);
/// How often what a run printed is read for where it answers, and how many times: about ten minutes.
const SERVING_EVERY: Duration = Duration::from_millis(500);
const SERVING_TRIES: usize = 1200;
/// How often a run's folder is looked at: one deleted or replaced outside Althar stops what runs from it.
const FOLDER_EVERY: Duration = Duration::from_secs(2);

/// What to run, and where.
pub(super) struct ToRun {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    /// The thread it was asked for in, where its card goes.
    pub thread_id: Option<String>,
    pub kept: Kept,
    pub binding: Binding,
    pub run: RunCommand,
    pub folder: PathBuf,
    /// Where it runs, in words.
    pub at: String,
    /// What it runs a copy of, and the copy, its own, removed as it ends or is stopped.
    pub copy: Option<(Copied, PathBuf)>,
    /// The worker it runs on, and its task's worktree here whose folder it runs in there.
    pub worker: Option<(String, PathBuf)>,
}

/// What a run that was started runs as.
pub(super) struct AsWhat {
    pub pid: Option<u32>,
    pub started_at: String,
    pub stderr: StderrTail,
    pub preview: Option<Preview>,
    pub printed: Arc<Mutex<Printed>>,
    pub process: Process,
}

/// A run being started: let go of before it is on its way, it is stopped and never was.
struct Starting {
    launches: Launches,
    launch: Arc<Launch>,
    going: bool,
}

impl Starting {
    /// It is on its way.
    fn goes(mut self) {
        self.going = true;
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        // Its end isn't held back by a card that won't be.
        self.launch.posted.open();
        if !self.going {
            self.launches.0.runs.remove(&self.launch.id);
            self.launch.stop.open();
        }
    }
}

/// What a run runs as.
pub(super) enum Process {
    /// Althar's own, here.
    Here {
        owned: Owned,
        /// Held open as long as it runs: a server that reads its input ends as that does.
        stdin: ChildStdin,
        stdout: ChildStdout,
    },
    /// A command in its task's folder on a worker.
    There(Started),
}

/// A run's process, and what goes with it.
struct Holding {
    launch: Arc<Launch>,
    process: Process,
    /// Its own copy, and which folder that was as it started.
    copy: Option<(PathBuf, FolderMark)>,
}

fn unlooked(path: &Path, error: &std::io::Error) -> ActError {
    ReadError::unreadable(path.to_string_lossy(), error).into()
}

/// Removes a branch's copy, Althar's own, once nothing runs from it; one a run still writes in a moment is tried again, and
/// one that stays is logged and left.
pub(super) async fn remove_copy(copy: PathBuf) {
    for _ in 0..2 {
        let at = copy.clone();
        let gone = on_disk(move || remove_fully(&at).is_ok() && !at.exists()).await;
        if gone.unwrap_or(false) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let _ = on_disk(move || clean_up(&copy, "a copy of a branch a run ran from")).await;
}

impl Launches {
    /// What starts in a folder of a task's own worktree is told the Compose stack the task's folder names, as its setup,
    /// its agents and its teardown are; nothing in the person's checkout, Local, or another tool's folder.
    pub(super) async fn stack_in(
        &self,
        task_id: &str,
        folder: &Path,
    ) -> Result<Option<String>, ReadError> {
        let (task_id, device_id) = (task_id.to_owned(), self.0.parts.instance.device_id.clone());
        let read = move |connection: &rusqlite::Connection| {
            rows(
                connection,
                "SELECT path FROM folders WHERE task_id = ?1 AND device_id = ?2 AND kind IS NULL
                  AND made_by IS NULL AND state = 'ready'",
                [task_id, device_id],
                |row| row.get::<_, String>(0),
            )
        };
        let own = self.0.parts.reads.run(Lane::Interactive, read).await?;
        let found = own.into_iter().find(|path| folder.starts_with(path));
        Ok(found.and_then(|path| compose_of(&Path::new(&path).parent()?.to_string_lossy())))
    }

    pub(super) async fn has_project(&self, project_id: &str) -> Result<bool, ReadError> {
        let project_id = project_id.to_owned();
        let read = move |connection: &rusqlite::Connection| {
            let there = "SELECT 1 FROM projects WHERE id = ?1 AND archived_at IS NULL";
            first(connection, there, [project_id], |row| row.get::<_, i64>(0))
        };
        let found = self.0.parts.reads.run(Lane::Interactive, read).await?;
        Ok(found.is_some())
    }

    /// Starts a run in a folder, Althar's own process: recorded before it is spawned, its card in the thread it was asked
    /// for in, what it prints read for where it answers; a copy of its own goes as it does.
    pub(super) async fn launch_in(&self, asked: ToRun) -> Result<ShownLaunch, ActError> {
        if let Some((worker_id, worktree)) = asked.worker.clone() {
            return self.launch_there(asked, &worker_id, &worktree).await;
        }
        let folder = asked.folder.clone();
        let copy = asked.copy.as_ref().map(|(_, copy)| copy.clone());
        let (mark, copy) = on_disk(move || {
            let mark = FolderMark::of(&folder).map_err(|error| unlooked(&folder, &error))?;
            let copy = copy.map(|copy| match FolderMark::of(&copy) {
                Ok(mark) => Ok((copy, mark)),
                Err(error) => Err(unlooked(&copy, &error)),
            });
            Ok::<_, ActError>((mark, copy.transpose()?))
        })
        .await??;
        // Whose work it is, in its environment, so all it starts is counted as that work's however it runs; in a task's own
        // worktree, the stack its folder names; not in a copy of a branch.
        let work = work_of(&asked.project_id, asked.task_id.as_deref());
        let mut env = vec![(RUN, asked.id.clone()), (WORK, work)];
        if let Some(task_id) = &asked.task_id
            && let Some(stack) = self.stack_in(task_id, &asked.folder).await?
        {
            env.push((COMPOSE, stack));
        }
        let spec = run_spec(&line_of(&asked.run), env, Platform::here());

        self.recorded(&asked.id, &asked.project_id, &spec).await?;
        let started = self.spawned(asked, spec, mark, copy).await;
        match started {
            Ok(shown) => Ok(shown),
            Err((id, error)) => {
                let recorded = match self.0.parts.ledger.making().timestamp() {
                    Ok(at) => self.recorded_over(&id, at, Over::Unknown).await,
                    Err(untold) => Err(untold),
                };
                if let Err(error) = recorded {
                    tracing::warn!(%error, "Could not record that a run didn’t start");
                }
                Err(error)
            }
        }
    }

    /// The run, spawned and on its way; its id with why not, with nothing of it left running.
    async fn spawned(
        &self,
        asked: ToRun,
        spec: althar_agents::registry::LaunchSpec,
        mark: FolderMark,
        copy: Option<(PathBuf, FolderMark)>,
    ) -> Result<ShownLaunch, (String, ActError)> {
        let id = asked.id.clone();
        let with_id = |error: ActError| (id.clone(), error);
        let printed = Arc::new(Mutex::new(Printed::default()));
        // What it writes to stderr is what it printed too, as a terminal shows both: a run that fails mostly says why there.
        let stderr = printed.clone();
        let options = SpawnOptions {
            stderr: Some(Arc::new(move |text, _, _| locked(&stderr).add(text))),
            stop_with_owner: true,
            ..SpawnOptions::default()
        };
        let processes = &self.0.parts.processes;
        let owned = processes.spawn(&spec, &asked.folder, options).await;
        let mut owned = owned.map_err(|failed| {
            let words = format!("{} wouldn't start: {}.", failed.command, failed.reason);
            let by = "AgentStartFailed";
            with_id(ReadError::Refused { by, words }.into())
        })?;
        let started_at = self.recorded_running(&asked.id, &owned).await;
        let started_at = started_at.map_err(|error| with_id(error.into()))?;
        let Some((stdin, stdout)) = owned.take_stdio() else {
            return Err(with_id(
                ReadError::unreadable("a run", "it was started with no output").into(),
            ));
        };
        let pid = Some(owned.pid);
        let stderr = owned.stderr_tail();
        let process = Process::Here {
            owned,
            stdin,
            stdout,
        };
        let as_what = AsWhat {
            pid,
            started_at,
            stderr,
            preview: None,
            printed,
            process,
        };
        let shown = self.goes(asked, as_what, mark, copy).await;
        shown.map_err(with_id)
    }

    /// Has a run that was started on its way: held until it is over, on the list, and its card posted. Stopped, where its project is
    /// gone meanwhile.
    pub(super) async fn goes(
        &self,
        asked: ToRun,
        as_what: AsWhat,
        mark: FolderMark,
        copy: Option<(PathBuf, FolderMark)>,
    ) -> Result<ShownLaunch, ActError> {
        let launch = Arc::new(Launch {
            id: asked.id,
            pid: as_what.pid,
            worker_id: asked.worker.map(|(worker_id, _)| worker_id),
            project_id: asked.project_id,
            task_id: asked.task_id,
            runnable_id: asked.kept.id,
            name: asked.kept.name,
            at: asked.at,
            copied: asked.copy.map(|(copied, _)| copied),
            binding_id: asked.binding.id,
            command: asked.run.command,
            folder: asked.folder,
            mark,
            started_at: as_what.started_at,
            stderr: as_what.stderr,
            preview: as_what.preview,
            printed: as_what.printed,
            now: Mutex::new(Now::default()),
            stop: Latch::default(),
            posted: Latch::default(),
            closed: Latch::default(),
        });
        // From here what holds it has it stopped, whatever becomes of its start.
        self.hold(Holding {
            launch: launch.clone(),
            process: as_what.process,
            copy,
        });
        let starting = Starting {
            launches: self.clone(),
            launch: launch.clone(),
            going: false,
        };
        self.0.runs.add(launch.clone());
        // Removing a project also stops its runs. If that happened while this one was starting and wasn't on the list yet,
        // it is stopped here.
        let there = self.has_project(&launch.project_id).await;
        if !matches!(there, Ok(true)) {
            drop(starting);
            launch.closed.wait().await;
            let removed = || refused(LaunchRefusedWhy::ProjectRemoved);
            return Err(there.map_or_else(ActError::from, |_| removed()));
        }
        if let Some(thread_id) = &asked.thread_id {
            self.post(&launch, thread_id).await;
        }
        starting.goes();
        self.0.runs.tell(&launch.project_id);
        Ok(launch.shown())
    }

    fn hold(&self, holding: Holding) {
        let this = self.clone();
        let parts = &self.0.parts;
        let held = parts
            .background
            .hold("Launches.run", &parts.scope, move |looping| async move {
                this.held(holding, looping).await;
            });
        drop(held);
    }

    /// Holds a run until it is over, and has it over: its whole group stopped, the copy of its own removed once nothing runs
    /// from it, and all it printed read, before anyone is told how it ended.
    async fn held(&self, holding: Holding, looping: Loop) {
        let Holding {
            launch,
            process,
            copy,
        } = holding;
        let (mut owned, stdin, stdout) = match process {
            Process::Here {
                owned,
                stdin,
                stdout,
            } => (owned, stdin, stdout),
            Process::There(started) => return self.held_there(&launch, started, looping).await,
        };
        let parts = &self.0.parts;
        // What is done beside it goes with it.
        let beside = Scope::new();
        let reading = parts.background.run("a run's output", &beside, |_| {
            read_output(stdout, launch.printed.clone())
        });
        let watch = (self.clone(), launch.clone());
        let serving = parts
            .background
            .run("Launches.serving", &beside, |looping| async move {
                watch.0.watch_serving(&watch.1, looping).await;
            });
        let watch = (self.clone(), launch.clone());
        let folder = parts
            .background
            .run("Launches.folder", &beside, |looping| async move {
                watch.0.watch_folder(&watch.1, looping).await;
            });

        let exited = owned.exited();
        let exit = tokio::select! {
            biased;
            exit = exited.wait() => Some(exit),
            () = launch.stop.wait() => None,
            () = parts.scope.closing() => None,
        };
        serving.interrupt();
        folder.interrupt();
        let ending = async {
            // Anything it left behind is stopped with its group.
            let errors = owned.take_stderr();
            drop(stdin);
            owned.stop(GRACE).await;
            // Its copy goes once its process group has, unless another folder was put in its place.
            if let Some((copy, mark)) = copy {
                let at = copy.clone();
                if on_disk(move || mark.is_at(&at)).await.ok().flatten() == Some(true) {
                    remove_copy(copy).await;
                }
            }
            // Its exit can come before the last of what it printed is read.
            let errors = async {
                if let Some(errors) = errors {
                    errors.over(DRAINED).await;
                }
            };
            let (_, ()) = tokio::join!(tokio::time::timeout(DRAINED, reading.join()), errors);
            launch.closed.open();
            if let Some(exit) = exit {
                launch.posted.wait().await;
                self.ended(&launch, exit).await;
            }
        };
        looping.round(ending).await;
    }

    /// One ended by itself: it stays on the list, to say how. Nothing where it is being stopped, or never came to run.
    pub(super) async fn ended(
        &self,
        launch: &Arc<Launch>,
        exit: althar_agents::processes::ProcessExit,
    ) {
        if self.0.runs.get(&launch.id).is_none() {
            return;
        }
        let code = exit.code;
        let at = match self.0.parts.ledger.making().timestamp() {
            Ok(at) => at,
            Err(error) => return tracing::warn!(%error, "Could not tell when a run ended"),
        };
        {
            let mut now = launch.now();
            if now.stopped {
                return;
            }
            // Ended as of now, so nobody stops it meanwhile.
            now.ended = Some(Ended {
                at: at.clone(),
                code,
                signal: exit.signal.clone(),
            });
            if launch.worker_id.is_some() {
                now.url = None;
            }
        }
        let ended = Over::Exited(exit);
        if launch.pid.is_some()
            && let Err(error) = self.recorded_over(&launch.id, at, ended).await
        {
            tracing::warn!(%error, "Could not record how a run ended");
        }
        self.keep_card(launch).await;
        self.0.runs.tell(&launch.project_id);
    }

    /// Reads what a run prints, now and then, until it says where it answers, or a while goes by.
    pub(super) async fn watch_serving(&self, launch: &Arc<Launch>, looping: Loop) {
        for _ in 0..SERVING_TRIES {
            if let Some(url) = serving_at(&launch.printed()) {
                // On a worker, what its window opens is its preview, on that port there.
                let (url, reads) = match &launch.preview {
                    None => (url, None),
                    Some(preview) => {
                        let Some(port) = preview_port(&url) else {
                            return;
                        };
                        let port = *preview.port.get_or_init(|| port);
                        tracing::debug!(port, "A run on a worker says where it answers");
                        let openings = &self.0.parts.openings;
                        let reads = launch.worker_id.as_deref().map(|worker_id| {
                            format!("{}:{port}", openings.called(&launch.project_id, worker_id))
                        });
                        (preview_address(&launch.project_id, &launch.id), reads)
                    }
                };
                let answers = async {
                    // Not one stopping, or that never came to run: it answers nowhere.
                    launch.posted.wait().await;
                    if self.0.runs.get(&launch.id).is_none() {
                        return;
                    }
                    {
                        let mut now = launch.now();
                        (now.url, now.reads) = (Some(url), reads);
                    }
                    self.keep_card(launch).await;
                    self.0.runs.tell(&launch.project_id);
                };
                return looping.round(answers).await;
            }
            looping.sleep(SERVING_EVERY).await;
        }
    }

    /// Althar stops runs before removing their folders. This catches folders deleted or replaced outside it.
    pub(super) async fn watch_folder(&self, launch: &Arc<Launch>, looping: Loop) {
        loop {
            looping.sleep(FOLDER_EVERY).await;
            let (mark, folder) = (launch.mark, launch.folder.clone());
            let looked = on_disk(move || mark.is_at(&folder)).await;
            if looked.ok().flatten() == Some(false) {
                return looping.round(self.stop(&launch.id)).await;
            }
        }
    }
}
