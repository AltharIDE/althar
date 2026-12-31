//! How a task's folder opens on its worker (packages/runtime/src/workspace/workers/{workerOpening,workerRun}.ts), as its lead's start and
//! a command the person runs both open it: its folder, its repositories where it has several, the setup each runs there with the tools
//! the worker installs first, and the teardown each recorded beside it. And why the person's command can't start there now.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Instance, Lane, ReadError, Reads};
use althar_rt_workers::enrolled::WorkersHere;
use althar_rt_workers::execution::{
    Assigned, At, Begins, Execution, HowOpens, Opened, Opening, OpensFolder,
};
use althar_rt_workers::placement::{called, refusal};
use althar_rt_workers::runs::checkout::is_repository_folder;
use althar_rt_workers::runs::process::{SetupReport, SetupResult};
use althar_rt_workers::runs::said::Readiness;
use althar_rt_workers::runs::starts::{Setup, Steps, Work};
use futures_util::future::BoxFuture;
use rusqlite::Connection;

use super::needs::{needs_across, needs_in, needs_on, tools_to_install};
use crate::projects::on_disk;
use crate::setups::Setups;
use crate::setups::on_worker::{SaysSetup, WorkerPlan};

/// The worker a task's accepted plan puts it on; none where it works on the workspace.
pub fn worker_of(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    let plan = "SELECT json_extract(parameters, '$.workerId') FROM task_plans WHERE state = 'accepted' AND task_id = ?1
      ORDER BY decided_at DESC, rowid DESC LIMIT 1";
    let worker: Option<Option<String>> = first(connection, plan, [task_id], |row| row.get(0))?;
    Ok(worker.flatten())
}

/// A repository of a task, as its folder here has it.
#[derive(Clone, Debug)]
pub struct TaskRepository {
    pub folder_id: String,
    pub name: String,
    pub worktree: String,
    /// The repository's folder in its clone, where it isn't its root.
    pub within: Option<String>,
}

/// A task's repositories here, as its worker is sent them: those it writes, ready.
pub fn repositories_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<TaskRepository>, ReadError> {
    rows(
        connection,
        "SELECT w.id, b.display_name, w.path, b.folder
      FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
      WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.state = 'ready' AND w.access = 'write'
      ORDER BY b.created_at, b.rowid",
        [task_id, device_id],
        |row| {
            Ok(TaskRepository {
                folder_id: row.get(0)?,
                name: row.get(1)?,
                worktree: row.get(2)?,
                within: row.get(3)?,
            })
        },
    )
}

/// The agent a task's lead last ran on.
fn lead_agent(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT s.agent_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
      WHERE t.task_id = ?1 AND t.kind = 'task' ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )
}

/// What a task's folder opens with on its worker.
pub struct Laid {
    pub folder_id: String,
    pub setup: Option<Setup>,
    pub teardown: Option<Work>,
    /// Its repositories, where it has several, each in a folder of its own.
    pub repositories: Option<Vec<Assigned>>,
    /// The setups it runs there, as its thread says them, by the repository's folder.
    pub says: SaysSetups,
}

/// The setups a task's folder runs on its worker, as its thread says them. Cloning it shares it.
#[derive(Clone, Default)]
pub struct SaysSetups(Arc<Vec<(String, SaysSetup)>>);

impl SaysSetups {
    /// Said as the folder opens there with its setup: each setup's item in the thread, under way, for the card to read.
    pub fn begins(&self) -> Begins {
        let own = self.clone();
        Arc::new(move || {
            let own = own.clone();
            Box::pin(async move {
                for (_, one) in own.0.iter() {
                    one.begins().await;
                }
            })
        })
    }

    /// Keeps each setup's outcome, as opening the folder found it.
    pub async fn records(&self, opened: &Opened) {
        for (folder_id, one) in self.0.iter() {
            let result: Option<&SetupResult> = match &opened.setup {
                None => None,
                Some(SetupReport::One(result)) => Some(result),
                Some(SetupReport::Each(each)) => {
                    let mut each = each.iter();
                    let found = each.find(|(id, _)| id == folder_id);
                    found.map(|(_, result)| result)
                }
            };
            one.records(result).await;
        }
    }

    /// The folder didn't open after all: each setup said under way says it stopped, kept nowhere, to run again.
    pub async fn unfinished(&self) {
        for (_, one) in self.0.iter() {
            one.unfinished().await;
        }
    }
}

/// How tasks' folders open on their workers. Cloning it shares it.
#[derive(Clone)]
pub struct Openings {
    pub execution: Execution,
    pub setups: Setups,
    pub reads: Reads,
    pub instance: Instance,
    /// The port of the workspace's own tools here.
    pub tool_port: u16,
}

fn whole(one: &TaskRepository) -> PathBuf {
    Path::new(&one.worktree).join(one.within.as_deref().unwrap_or_default())
}

/// Each repository's steps, laid out as they run: in the task's one, or in each of a set's by its folder.
fn laid_out(
    plans: &[(String, Option<WorkerPlan>)],
    is_set: bool,
    of: impl Fn(&WorkerPlan) -> Option<Steps>,
) -> Option<Work> {
    let each = plans
        .iter()
        .filter_map(|(id, plan)| Some((id.clone(), of(plan.as_ref()?)?)));
    let each: Vec<(String, Steps)> = each.collect();
    match is_set {
        true => (!each.is_empty()).then_some(Work::Each(each)),
        false => each.into_iter().next().map(|(_, steps)| Work::One(steps)),
    }
}

impl Openings {
    /// How a task's folder opens on its worker, `worker` as the person calls it; or words to show, where it can't open there.
    pub async fn laid(
        &self,
        task_id: &str,
        repositories: &[TaskRepository],
        readiness: Option<&Readiness>,
        worker: &str,
    ) -> Result<Laid, String> {
        let Some(first) = repositories.first() else {
            return Err(format!("Its folder on {worker} isn’t ready yet."));
        };
        let is_set = repositories.len() > 1;
        let root = Path::new(&first.worktree).parent();
        let mut assigned = Vec::new();
        for one in repositories.iter().filter(|_| is_set) {
            let at = Path::new(&one.worktree);
            let directory = at.file_name().unwrap_or_default().to_string_lossy();
            if at.parent() != root || !is_repository_folder(&directory) {
                return Err(format!("Its repositories on {worker} aren’t ready yet."));
            }
            assigned.push(Assigned {
                folder_id: one.folder_id.clone(),
                worktree: one.worktree.clone(),
                directory: directory.into_owned(),
            });
        }
        let mut plans = Vec::new();
        for one in repositories {
            let plan = self.setups.worker_plan(task_id, &one.folder_id).await;
            let plan = plan.map_err(|error| {
                tracing::warn!(%error, "Could not read how a task’s folder is set up on its worker");
                format!("Althar couldn’t work out the setup for its folder on {worker}.")
            })?;
            plans.push((one.folder_id.clone(), plan));
        }
        // What the task's files need that the worker lacks and installs itself, into its own folder, before the setup: read in each
        // repository's folder, as its setup runs there.
        let folders: Vec<(String, PathBuf)> = repositories
            .iter()
            .map(|one| (one.name.clone(), whole(one)))
            .collect();
        let needs = on_disk(move || {
            let read = folders
                .into_iter()
                .map(|(name, folder)| (name, needs_in(&folder)));
            needs_across(&read.collect::<Vec<_>>())
        });
        // Two repositories pinning versions of a tool that can't be one install: it doesn't go to a worker, which has one.
        let needs = needs.await.map_err(|error| error.to_string())??;
        let tools = tools_to_install(&needs_on(&needs, readiness).unwrap_or_default());
        let work = laid_out(&plans, is_set, |plan| plan.setup.clone());
        let setup = (work.is_some() || !tools.is_empty()).then(|| Setup {
            work: work.unwrap_or_else(|| Work::One(Steps::default())),
            tools,
        });
        let teardown = laid_out(&plans, is_set, |plan| plan.teardown.clone());
        let says = plans
            .into_iter()
            .filter_map(|(id, plan)| Some((id, plan?.says?)));
        Ok(Laid {
            folder_id: first.folder_id.clone(),
            setup,
            teardown,
            repositories: is_set.then_some(assigned),
            says: SaysSetups(Arc::new(says.collect())),
        })
    }

    /// The worker as the person named it, connected or not.
    pub fn called(&self, project_id: &str, worker_id: &str) -> String {
        called(&self.execution, project_id, worker_id)
    }

    /// How a task's folder opens on its worker for a command the person runs while nothing of the task is open there: as its lead's
    /// start opens it, its setup and all, beside the agent its lead last ran on, or another ready there. Asked once it is needed.
    pub fn for_command(&self, project_id: &str, task_id: &str, worker_id: &str) -> HowOpens {
        let own = self.clone();
        let (project_id, task_id) = (project_id.to_owned(), task_id.to_owned());
        let worker_id = worker_id.to_owned();
        Box::pin(async move { own.opens(project_id, task_id, worker_id).await })
    }

    async fn opens(
        self,
        project_id: String,
        task_id: String,
        worker_id: String,
    ) -> Result<OpensFolder, String> {
        let mut listed = self.execution.list(&project_id).into_iter();
        let Some(worker) = listed.find(|one| one.live.worker_id == worker_id) else {
            let name = self.called(&project_id, &worker_id);
            return Err(format!(
                "{name} isn’t connected. Start it again, or run this once it’s back."
            ));
        };
        let name = worker.called();
        let (device_id, task) = (self.instance.device_id.clone(), task_id.clone());
        let read = move |connection: &Connection| {
            let repositories = repositories_of(connection, &device_id, &task)?;
            Ok::<_, ReadError>((repositories, lead_agent(connection, &task)?))
        };
        let read = self.reads.run(Lane::Interactive, read).await;
        let (repositories, lead) = read.map_err(|error| error.to_string())?;
        let Some(first) = repositories.first() else {
            return Err("The task has no worktree here to send to its worker.".to_owned());
        };
        // The agent its folder opens beside, never spoken to: its lead's, where that is ready there, else any that is.
        let offers = worker.providers();
        let mut ready = offers
            .iter()
            .filter(|one| worker.agent_unfit(one).is_none());
        let is_side_by_side = worker.live.is_side_by_side;
        let theirs = lead.clone().filter(|lead| {
            // A worker that opens a task's folder with no agent of its own needs none ready to run a command there.
            is_side_by_side || worker.agent_unfit(lead).is_none()
        });
        let provider_id = theirs
            .or_else(|| ready.next().cloned())
            .or_else(|| offers.first().filter(|_| is_side_by_side).cloned());
        let Some(provider_id) = provider_id else {
            // None ready there: what its own check found, as a lead's start would say it.
            let agent = lead.or_else(|| offers.first().cloned()).unwrap_or_default();
            let why = refusal(Some(&worker), &worker_id, &agent, None);
            return Err(why.unwrap_or_else(|| format!("{name} has no agent ready there.")));
        };
        let readiness = worker.live.said.readiness.as_ref();
        let laid = self.laid(&task_id, &repositories, readiness, &name).await?;
        let (records, unfinished) = (laid.says.clone(), laid.says.clone());
        Ok(OpensFolder {
            opening: Opening {
                worker_id,
                project_id,
                folder_id: laid.folder_id,
                worktree: first.worktree.clone(),
                provider_id,
                tool_port: self.tool_port,
                setup: laid.setup,
                teardown: laid.teardown,
                repositories: laid.repositories,
                begins: Some(laid.says.begins()),
            },
            record: Some(Box::new(move |opened| -> BoxFuture<'static, ()> {
                Box::pin(async move { records.records(&opened).await })
            })),
            unfinished: Some(Box::pin(async move { unfinished.unfinished().await })),
        })
    }

    /// Why a command the person runs in a task can't start on its worker now, where something real keeps it: the worker isn't connected,
    /// or, on an older release that works on one task at a time, it works on another. None where it can take it.
    pub async fn command_refusal(
        &self,
        task_id: &str,
        at: At<'_>,
    ) -> Result<Option<String>, ReadError> {
        let name = self.called(at.project_id, at.worker_id);
        // Its folder there open, or kept while its stream comes back: it runs there, once the worker is back if it is between streams.
        if self.execution.holds_open(at) {
            return Ok(None);
        }
        let mut listed = self.execution.list(at.project_id).into_iter();
        let Some(listed) = listed.find(|one| one.live.worker_id == at.worker_id) else {
            let why =
                format!("{name} isn’t connected. Start it again, or run this once it’s back.");
            return Ok(Some(why));
        };
        if listed.live.is_side_by_side {
            let why = format!(
                "{name} is updating. Run this once it’s back on its new release, in a moment."
            );
            return Ok(listed.is_busy.then_some(why));
        }
        let mut enrolled = self.execution.enrolled().unwrap_or_default().into_iter();
        let enrolled = enrolled.find(|one| one.worker_id == at.worker_id);
        if !listed.is_busy && !enrolled.as_ref().is_some_and(|one| one.is_busy()) {
            return Ok(None);
        }
        let held = enrolled.and_then(|one| one.folder_id);
        let holder: Option<(String, String)> = match held {
            None => None,
            Some(folder_id) => {
                let read = move |connection: &Connection| {
                    let of = "SELECT t.id, t.title FROM folders w JOIN tasks t ON t.id = w.task_id WHERE w.id = ?1";
                    first(connection, of, [folder_id], |row| {
                        Ok((row.get(0)?, row.get(1)?))
                    })
                };
                self.reads.run(Lane::Interactive, read).await?
            }
        };
        // Its release runs one task at a time: a newer one runs them side by side.
        let update = "its release runs one task at a time. Update it to run tasks side by side, or run this once that’s done.";
        Ok(Some(match holder {
            Some((holder, _)) if holder == task_id => format!(
                "{name} is still stopping this task’s last run there. Run it again in a moment."
            ),
            Some((_, title)) => format!("{name} is working on “{title}”, and {update}"),
            None => format!("{name} is working on another task, and {update}"),
        }))
    }
}
