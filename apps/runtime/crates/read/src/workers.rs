//! The workspace's workers as Settings › Computers and the load popover list them, and a project's as Runs on does
//! (packages/runtime/src/read/queries/workers.ts and workspace/workers/workspaceWorkers.ts; ADR-103): each worker the workspace
//! enrolled, whether it is connected now and what it reported, the projects it may work on by name, and what it runs. One that runs
//! tasks side by side runs the tasks whose agents are at work there, against its own number: a folder it keeps open for a task done
//! or at rest is no task it runs. An older release runs the task whose folder its run holds; while it is still being readied, before
//! it holds one, the running task whose accepted plan placed it there.
//!
//! What a project's files need, and whether a worker can fetch its code, are read behind the lists, never on their way.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::iso_of_millis;
use althar_rt_place::workers::KeptBehind;
use althar_rt_place::workers::fetching::WorkerFetches;
use althar_rt_place::workers::needs::{Need, checkouts, needs_in_all, needs_on};
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError};
use althar_rt_workers::enrolled::{Enrolled, Listed, WaitsFor, WorkersHere};
use althar_rt_workers::runs::said::{self, Platform};
use althar_rt_workers::runs::state::Behind;
use althar_rt_workers::runs::updates::UpdateState;
use althar_wire::generated::{
    AgentsAtOnce, AgentsAtOnceMachine, ProjectWorker, ProjectWorkerLoad, WorkerCapacity,
    WorkerCapacityArchitecture, WorkerCapacityPlatform, WorkerReadiness, WorkerReadinessAgent,
    WorkerReadinessModel, WorkerReadinessModelModel, WorkerReadinessSandbox,
    WorkerReadinessSandboxPlain, WorkerReadinessSandboxProblem, WorkerReadinessTool, WorkerUpdate,
    WorkerUpdateAsked, WorkerUpdateCurrent, WorkerUpdateDone, WorkerUpdateFailed,
    WorkerUpdateStarted, WorkerUpdateWait, WorkerUpdateWaitWhy, WorkerUpdateWaiting,
    WorkspaceWorker, WorkspaceWorkerActivity, WorkspaceWorkerBehind, WorkspaceWorkerProject,
    WorkspaceWorkerSeen, WorkspaceWorkerTask, WorkspaceWorkers,
};
use rusqlite::Connection;
use serde_json::Value;

use crate::standing::line::on_workers::{Load, WorkerAtOnce, loads};
use crate::standing::line::places;
use crate::{Queries, Reading};

/// How long what a project's checkouts need stands before a list of its workers reads it again, behind it.
const NEEDS_STAND: i64 = 30_000;

/// What a read of some rows gives, the rest of each by its first column.
fn listed(
    connection: &Connection,
    sql: &str,
    asked: Vec<&str>,
) -> Result<HashMap<String, Vec<String>>, ReadError> {
    if asked.is_empty() {
        return Ok(HashMap::new());
    }
    let read = rows(connection, sql, [Value::from(asked).to_string()], |row| {
        let more = (1..row.as_ref().column_count()).map(|at| row.get::<_, String>(at));
        Ok((row.get(0)?, more.collect::<Result<_, _>>()?))
    })?;
    Ok(read.into_iter().collect())
}

pub(crate) fn capacity_of(said: &said::Capacity) -> WorkerCapacity {
    WorkerCapacity {
        architecture: match said.architecture {
            "arm64" => WorkerCapacityArchitecture::Arm64,
            _ => WorkerCapacityArchitecture::X64,
        },
        cpu_cores: said.cpu_cores.into(),
        cpu_percent: said.cpu_percent.map(Into::into),
        free_disk_mib: said.free_disk_mib.into(),
        free_memory_mib: said.free_memory_mib.into(),
        platform: match said.platform {
            Platform::Linux => WorkerCapacityPlatform::Linux,
            Platform::Macos => WorkerCapacityPlatform::Macos,
            Platform::Windows => WorkerCapacityPlatform::Windows,
        },
        total_memory_mib: said.total_memory_mib.map(Into::into),
        extra: Default::default(),
    }
}

pub(crate) fn readiness_of(said: &said::Readiness) -> WorkerReadiness {
    let sandbox = match &said.sandbox {
        None => WorkerReadinessSandbox::Plain(WorkerReadinessSandboxPlain::default()),
        Some(problem) => WorkerReadinessSandbox::Problem(WorkerReadinessSandboxProblem {
            fix: problem.fix.clone(),
            problem: problem.problem.to_owned(),
            ..Default::default()
        }),
    };
    let agents = said.agents.iter().map(|agent| WorkerReadinessAgent {
        problem: agent.problem.clone(),
        provider_id: agent.provider_id.clone(),
        starts: agent.starts,
        extra: Default::default(),
    });
    let models = said.models.iter().map(|entry| {
        let models = entry
            .models
            .iter()
            .map(|(id, name)| WorkerReadinessModelModel {
                id: id.clone(),
                name: name.clone(),
                extra: Default::default(),
            });
        WorkerReadinessModel {
            models: models.collect(),
            provider_id: entry.provider_id.clone(),
            extra: Default::default(),
        }
    });
    let tools = said.tools.iter().map(|tool| WorkerReadinessTool {
        name: tool.name.clone(),
        version: tool.version.clone(),
        extra: Default::default(),
    });
    WorkerReadiness {
        agents: Some(agents.collect()),
        models: models.collect(),
        sandbox,
        tools: tools.collect(),
        extra: Default::default(),
    }
}

fn at_once_of(at_once: WorkerAtOnce) -> AgentsAtOnce {
    AgentsAtOnce {
        count: at_once.count,
        own: at_once.own,
        machine: AgentsAtOnceMachine {
            cores: at_once.machine.cores,
            count: at_once.machine.count,
            memory: at_once.machine.memory,
            extra: Default::default(),
        },
        extra: Default::default(),
    }
}

/// Where an update stands, with what of the workspace's it waits for, where it waits for that.
fn update_of(
    worker: &Enrolled,
    by_worktree: &HashMap<String, Vec<String>>,
) -> Option<WorkerUpdate> {
    let update = match worker.update.as_ref()? {
        UpdateState::Asked => WorkerUpdate::Asked(WorkerUpdateAsked::default()),
        UpdateState::Started => WorkerUpdate::Started(WorkerUpdateStarted::default()),
        UpdateState::Waiting => {
            let waits = worker
                .update_waits_for
                .iter()
                .filter_map(|(worktree, why)| {
                    let [task_id, title] = by_worktree.get(worktree)?.as_slice() else {
                        return None;
                    };
                    Some(WorkerUpdateWait {
                        task_id: task_id.clone(),
                        title: title.clone(),
                        why: match why {
                            WaitsFor::Work => WorkerUpdateWaitWhy::Work,
                            WaitsFor::Commands => WorkerUpdateWaitWhy::Commands,
                        },
                        extra: Default::default(),
                    })
                });
            let waits: Vec<WorkerUpdateWait> = waits.collect();
            WorkerUpdate::Waiting(WorkerUpdateWaiting {
                r#for: Some(waits).filter(|waits| !waits.is_empty()),
                ..Default::default()
            })
        }
        UpdateState::Done(version) => WorkerUpdate::Done(WorkerUpdateDone {
            version: version.clone(),
            ..Default::default()
        }),
        UpdateState::Current(version) => WorkerUpdate::Current(WorkerUpdateCurrent {
            version: version.clone(),
            ..Default::default()
        }),
        UpdateState::Failed(message) => WorkerUpdate::Failed(WorkerUpdateFailed {
            message: message.clone(),
            ..Default::default()
        }),
    };
    Some(update)
}

/// Every worker the workspace enrolled, as Settings › Computers lists them, before what is read behind the list.
pub fn workspace_workers(
    connection: &Connection,
    reading: &Reading,
) -> Result<WorkspaceWorkers, ReadError> {
    let workers = reading.minding.workers();
    // A workspace that is its own authority adds workers itself, listening or not yet.
    let adds = workers.adds().then_some(true);
    let Some(enrolled) = workers.enrolled() else {
        return Ok(WorkspaceWorkers {
            adds,
            ..Default::default()
        });
    };
    if enrolled.is_empty() {
        return Ok(WorkspaceWorkers {
            adds,
            enabled: true,
            ..Default::default()
        });
    }
    let places = places(connection, reading.config.machine, &reading.minding)?;
    let loads = loads(connection, &reading.minding, &places.holders)?;
    let known = Known::read(connection, &enrolled, &loads)?;
    let of = enrolled.iter().map(|worker| {
        let load = loads.get(&worker.worker_id);
        known.listed(worker, load)
    });
    Ok(WorkspaceWorkers {
        addresses: workers.addresses(),
        adds,
        enabled: true,
        release: workers.release(),
        workers: of.collect(),
        extra: Default::default(),
    })
}

/// What of the record the list names.
struct Known {
    /// The projects' names, by id.
    projects: HashMap<String, Vec<String>>,
    /// The task each worker's run holds a folder of, by that folder.
    by_folder: HashMap<String, Vec<String>>,
    /// The tasks at work on those that run side by side, by id.
    by_task: HashMap<String, Vec<String>>,
    /// Which of the workspace's running tasks were placed on which worker, by the worker.
    placed: HashMap<String, Vec<String>>,
    /// The tasks an update that waits waits for, by the worktree of each one's folder there.
    by_worktree: HashMap<String, Vec<String>>,
}

impl Known {
    fn read(
        connection: &Connection,
        enrolled: &[Enrolled],
        loads: &HashMap<String, Load>,
    ) -> Result<Self, ReadError> {
        let asked = |sql: &str, of: Vec<&str>| listed(connection, sql, of);
        let ids = enrolled.iter().flat_map(|one| one.project_ids.iter());
        let folders = enrolled.iter().filter_map(|one| one.folder_id.as_deref());
        let side_by_side = enrolled.iter().filter(|one| one.is_side_by_side());
        let at_work = side_by_side.filter_map(|one| loads.get(&one.worker_id));
        let worktrees = enrolled.iter().flat_map(|one| one.update_waits_for.iter());
        // A worker still being readied holds no folder yet.
        let is_readied = enrolled
            .iter()
            .any(|one| one.is_busy() && one.folder_id.is_none());
        let running = match is_readied {
            true => rows(
                connection,
                "SELECT (
            SELECT json_extract(tp.parameters, '$.workerId') FROM task_plans tp
            WHERE tp.task_id = t.id AND tp.state = 'accepted' ORDER BY tp.decided_at DESC, tp.rowid DESC LIMIT 1
          ), t.id, th.id, t.title, p.name
          FROM tasks t JOIN projects p ON p.id = t.project_id JOIN threads th ON th.task_id = t.id AND th.kind = 'task'
          WHERE EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.id AND r.state = 'running')",
                [],
                |row| {
                    let task = [row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?];
                    Ok((row.get::<_, Option<String>>(0)?, task.to_vec()))
                },
            )?,
            false => Vec::new(),
        };
        let placed = running.into_iter();
        Ok(Self {
            projects: asked(
                "SELECT id, name FROM projects WHERE id IN (SELECT value FROM json_each(?1))",
                ids.map(String::as_str).collect(),
            )?,
            by_folder: asked(
                "SELECT w.id, t.id, th.id, t.title, p.name
          FROM folders w JOIN tasks t ON t.id = w.task_id JOIN projects p ON p.id = t.project_id
          JOIN threads th ON th.task_id = t.id AND th.kind = 'task'
          WHERE w.id IN (SELECT value FROM json_each(?1))",
                folders.collect(),
            )?,
            by_task: asked(
                "SELECT t.id, t.id, th.id, t.title, p.name
          FROM tasks t JOIN projects p ON p.id = t.project_id JOIN threads th ON th.task_id = t.id AND th.kind = 'task'
          WHERE t.id IN (SELECT value FROM json_each(?1))",
                at_work.flat_map(|load| load.running.iter().map(String::as_str)).collect(),
            )?,
            placed: placed.filter_map(|(worker, task)| Some((worker?, task))).collect(),
            by_worktree: asked(
                "SELECT w.path, t.id, t.title FROM folders w JOIN tasks t ON t.id = w.task_id
              WHERE w.path IN (SELECT value FROM json_each(?1))",
                worktrees.map(|(worktree, _)| worktree.as_str()).collect(),
            )?,
        })
    }

    fn task(named: &[String]) -> Option<WorkspaceWorkerTask> {
        let [task_id, thread_id, title, project] = named else {
            return None;
        };
        Some(WorkspaceWorkerTask {
            project: project.clone(),
            task_id: task_id.clone(),
            thread_id: thread_id.clone(),
            title: title.clone(),
            extra: Default::default(),
        })
    }

    /// The one task a worker of an older release holds, or is being readied for.
    fn held(&self, worker: &Enrolled) -> Option<WorkspaceWorkerTask> {
        let held = worker
            .folder_id
            .as_ref()
            .and_then(|folder| self.by_folder.get(folder));
        Self::task(held.or_else(|| self.placed.get(&worker.worker_id))?)
    }

    fn listed(&self, worker: &Enrolled, load: Option<&Load>) -> WorkspaceWorker {
        let live = worker.live.as_ref();
        let said = live.map(|live| &live.said);
        let is_side_by_side = worker.is_side_by_side();
        // Side by side, the tasks at work there, and whether it takes no more; else the one task it holds.
        let (busy, tasks) = match is_side_by_side {
            true => {
                let running = load.into_iter().flat_map(|load| load.running.iter());
                let tasks = running.filter_map(|task| Self::task(self.by_task.get(task)?));
                let busy = load.map_or(worker.is_updating(), |load| load.is_full);
                (busy, tasks.collect())
            }
            false => {
                let held = worker.is_busy().then(|| self.held(worker));
                (
                    worker.is_busy(),
                    held.flatten().into_iter().collect::<Vec<_>>(),
                )
            }
        };
        // An update asked for or waiting on its tasks isn't one under way: it works on.
        let activity = || {
            if worker.is_updating() && !worker.is_update_pending() {
                return Some(WorkspaceWorkerActivity::Updating);
            }
            Some(match load?.running.is_empty() {
                true => WorkspaceWorkerActivity::Idle,
                false => WorkspaceWorkerActivity::Working,
            })
        };
        let behind = match (live, worker.refused) {
            (Some(live), _) => live.said.behind.then_some(WorkspaceWorkerBehind::Worker),
            (None, Some(Behind::Worker)) => Some(WorkspaceWorkerBehind::Worker),
            (None, Some(Behind::Workspace)) => Some(WorkspaceWorkerBehind::Workspace),
            (None, None) => None,
        };
        let projects = worker.project_ids.iter().filter_map(|id| {
            Some(WorkspaceWorkerProject {
                id: id.clone(),
                name: self.projects.get(id)?.first()?.clone(),
                extra: Default::default(),
            })
        });
        let iso = iso_of_millis;
        WorkspaceWorker {
            access: None,
            activity: live.and_then(|_| activity()),
            any_project: said.and_then(|said| said.any_project.then_some(true)),
            at_once: load
                .filter(|_| is_side_by_side)
                .map(|load| at_once_of(load.at_once)),
            behind,
            busy,
            capacity: live
                .and_then(|live| live.capacity.as_ref())
                .map(capacity_of),
            connected: worker.is_connected(),
            // What its transport holds open, a run or a kept folder: what keeps it from being taken out.
            in_use: (is_side_by_side && worker.is_busy()).then(Default::default),
            joined_with: Some(worker.joined_with.clone()).filter(|codes| !codes.is_empty()),
            name: worker.name.clone(),
            projects: projects.collect(),
            providers: worker.providers(),
            readiness: said
                .and_then(|said| said.readiness.as_ref())
                .map(readiness_of),
            release: said.and_then(|said| said.release.clone()),
            seen: worker.seen.map(|seen| {
                seen.map(|seen| WorkspaceWorkerSeen {
                    connected_at: iso(seen.connected_at),
                    left_at: seen.left_at.map(iso),
                    extra: Default::default(),
                })
            }),
            signed_in: said.and_then(|said| said.signed_in.clone()),
            ssh: worker.ssh.clone(),
            takes_named_release: said.and_then(|said| said.takes_named_release.then_some(true)),
            task: tasks.first().cloned(),
            tasks: Some(tasks),
            update: update_of(worker, &self.by_worktree),
            updates_on_request: said.and_then(|said| said.updates_on_request.then_some(true)),
            worker_id: worker.worker_id.clone(),
            extra: Default::default(),
        }
    }
}

/// A project's connected workers as placement and Runs on judge them (`withLoads`): each that runs tasks side by side says how busy
/// it is against its own number, and is busy, so a pick of any free worker passes over it, once it is full. One place to read them
/// keeps Runs on, a plan's acceptance and a draft's launch on one answer.
pub fn available(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
) -> Result<Vec<ProjectWorker>, ReadError> {
    let listed = reading.minding.workers().list(project_id);
    if listed.is_empty() {
        return Ok(Vec::new());
    }
    let places = places(connection, reading.config.machine, &reading.minding)?;
    let loads = loads(connection, &reading.minding, &places.holders)?;
    let of = listed.into_iter().map(|one| {
        let load = loads.get(&one.live.worker_id);
        let load = load.filter(|_| one.live.is_side_by_side);
        ProjectWorker {
            busy: one.is_busy || load.is_some_and(|load| load.is_full),
            load: load.map(|load| ProjectWorkerLoad {
                at_once: load.at_once.count,
                running: load.running.len() as i64,
                extra: Default::default(),
            }),
            ..project_worker(&one)
        }
    });
    Ok(of.collect())
}

/// A project's connected workers as they are, without how many tasks each runs (`WorkerExecutionPlatform.list`): a move of a task under
/// way, and an agent naming one, are judged by these. It reads the disk.
pub fn connected(workers: &dyn WorkersHere, project_id: &str) -> Vec<ProjectWorker> {
    let listed = workers.list(project_id);
    listed.iter().map(project_worker).collect()
}

fn project_worker(one: &Listed) -> ProjectWorker {
    let (live, said) = (&one.live, &one.live.said);
    let sets = live.capabilities.iter().filter(|one| one.workspace_sets);
    let sets: Vec<String> = sets.map(|one| one.provider_id.clone()).collect();
    ProjectWorker {
        access: None,
        busy: one.is_busy,
        capacity: live.capacity.as_ref().map(capacity_of),
        load: None,
        multi_repo_providers: Some(sets).filter(|sets| !sets.is_empty()),
        name: one.name.clone(),
        needs: None,
        offline: None,
        providers: live
            .capabilities
            .iter()
            .map(|one| one.provider_id.clone())
            .collect(),
        readiness: said.readiness.as_ref().map(readiness_of),
        side_by_side: live.is_side_by_side.then_some(true),
        signed_in: said.signed_in.clone(),
        worker_id: live.worker_id.clone(),
        extra: Default::default(),
    }
}

/// The workers allowed on a project that aren't connected now, as its list gives them beside those that are: each named, marked
/// offline, with no agents, so Runs on lists it as Not connected and nothing is placed on it.
fn offline(
    workers: &dyn WorkersHere,
    project_id: &str,
    connected: &[ProjectWorker],
) -> Vec<ProjectWorker> {
    let enrolled = workers.enrolled().unwrap_or_default().into_iter();
    let away = enrolled.filter(|worker| {
        let is_allowed = worker.project_ids.iter().any(|id| id == project_id);
        let is_listed = connected
            .iter()
            .any(|one| one.worker_id == worker.worker_id);
        !worker.is_connected() && is_allowed && !is_listed
    });
    let of = away.map(|worker| ProjectWorker {
        busy: worker.is_busy(),
        name: worker.name,
        offline: Some(Default::default()),
        worker_id: worker.worker_id,
        ..Default::default()
    });
    of.collect()
}

/// The lists of workers, with what is read behind them.
#[derive(Clone)]
pub struct WorkerLists {
    queries: Queries,
    fetches: Arc<WorkerFetches>,
    needs: Arc<KeptBehind<String, Vec<Need>>>,
}

impl WorkerLists {
    pub fn new(
        queries: Queries,
        fetches: Arc<WorkerFetches>,
        background: &Background,
        scope: &Scope,
    ) -> Self {
        let stands = |_: &Vec<Need>| NEEDS_STAND;
        let (background, scope) = (background.clone(), scope.child());
        Self {
            queries,
            fetches,
            needs: Arc::new(KeptBehind::new(
                "Queries.workerNeeds",
                stands,
                background,
                scope,
            )),
        }
    }

    /// Every worker enrolled; of one that fetches its tasks' code itself (it has checked itself), whether it can fetch each project's.
    pub async fn workers(&self, lane: Lane) -> Result<WorkspaceWorkers, ReadError> {
        let mut listed = self.queries.read(lane, workspace_workers).await?;
        for worker in &mut listed.workers {
            let is_behind = worker.behind == Some(WorkspaceWorkerBehind::Worker);
            if !worker.connected || worker.readiness.is_none() || is_behind {
                continue;
            }
            let projects = worker.projects.iter();
            let found =
                projects.filter_map(|one| self.fetches.access_of(&worker.worker_id, &one.id));
            let access: Vec<_> = found.flatten().collect();
            worker.access = Some(access).filter(|access| !access.is_empty());
        }
        Ok(listed)
    }

    /// The workers of a project, with what each lacks of what its files need, for one that has checked itself; and those allowed on it
    /// that aren't connected now, never placed on.
    pub async fn of_project(
        &self,
        lane: Lane,
        project_id: &str,
    ) -> Result<Vec<ProjectWorker>, ReadError> {
        let project = project_id.to_owned();
        let read = self.queries.read(lane, move |connection, reading| {
            let workers = available(connection, reading, &project)?;
            let away = offline(reading.minding.workers(), &project, &workers);
            // What each worker's own check found, as it is said to the needs' reader.
            let checked = reading.minding.workers().list(&project).into_iter();
            let checked: HashMap<String, said::Readiness> = checked
                .filter_map(|one| Some((one.live.worker_id, one.live.said.readiness?)))
                .collect();
            Ok((workers, away, checked))
        });
        let (mut workers, away, checked) = read.await?;
        for worker in &mut workers {
            if worker.readiness.is_some() {
                let access = self.fetches.access_of(&worker.worker_id, project_id);
                worker.access = access.filter(|access| !access.is_empty());
            }
        }
        if !checked.is_empty() {
            let needs = self.needs.of(project_id.to_owned(), || {
                let (own, project) = (self.clone(), project_id.to_owned());
                async move { own.read_needs(project).await }
            });
            for worker in &mut workers {
                let lacking = needs
                    .as_ref()
                    .and_then(|needs| needs_on(needs, checked.get(&worker.worker_id)));
                worker.needs = lacking.filter(|lacking| !lacking.is_empty());
            }
        }
        workers.extend(away);
        Ok(workers)
    }

    async fn read_needs(&self, project_id: String) -> Vec<Need> {
        let read = self
            .queries
            .read(Lane::Background, move |connection, reading| {
                checkouts(connection, &reading.instance.device_id, &project_id)
            });
        let folders: Vec<PathBuf> = read.await.unwrap_or_default();
        let needs = on_disk(move || needs_in_all(&folders)).await;
        needs.unwrap_or_default()
    }
}
