//! The pieces of Althar's work a process may be of, as the store knows them: what each is part of, and who leads it.

use std::collections::{BTreeMap, HashSet};

use althar_kit::machine::work::Work as Marked;
use althar_rt_place::agents::Agents;
use althar_rt_place::launches::RunningLaunch;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{LoadShare, LoadShareAgent, LoadShareKind};
use rusqlite::{Connection, OptionalExtension, params};

/// A piece of work: what it is part of, and who leads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub kind: LoadShareKind,
    pub project_id: String,
    pub project: String,
    pub task_id: Option<String>,
    /// The task's own thread, which opens it.
    pub thread_id: Option<String>,
    pub title: Option<String>,
    /// The agent it runs; none for a run.
    pub agent: Option<LoadShareAgent>,
    /// Whether that agent leads the task: its thread is the task's, not a step's.
    pub leads: bool,
}

/// A piece of work as this launch started it: the process it was started as, and whose what it starts is.
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    pub pid: u32,
    pub key: String,
    pub work: Work,
}

impl Work {
    /// Its row, with what it used.
    pub fn share(self, cpu: f64, memory: f64, processes: i64) -> LoadShare {
        LoadShare {
            kind: match self.task_id {
                Some(_) => LoadShareKind::Task,
                None => self.kind,
            },
            project_id: self.project_id,
            project: self.project,
            task_id: self.task_id,
            thread_id: self.thread_id,
            title: self.title,
            agent: self.agent,
            cpu: cpu.into(),
            memory: memory.into(),
            processes,
            extra: Default::default(),
        }
    }

    /// Whose work what it starts is, as its environment says it: a task's run is the task's.
    fn key(&self) -> String {
        match (&self.task_id, self.kind) {
            (Some(task_id), _) => Marked::Task(task_id),
            (None, LoadShareKind::Coordinator) => Marked::Coordinator(&self.project_id),
            (None, LoadShareKind::Run) => Marked::Run(&self.project_id),
            // An agent on no task that is no coordinator's: its project's, under a name nothing carries.
            (None, LoadShareKind::Task) => Marked::Task(&self.project_id),
        }
        .said()
    }

    fn root(self, pid: u32) -> Root {
        Root {
            pid,
            key: self.key(),
            work: self,
        }
    }
}

fn agent_of(agents: &Agents, id: String) -> LoadShareAgent {
    let agent = agents.find(&id);
    LoadShareAgent {
        name: agent.map_or_else(|| id.clone(), |agent| agent.entry().name.clone()),
        id,
        extra: Default::default(),
    }
}

/// Every agent this launch started that still runs, and every run of a project still running.
pub(super) fn roots(
    connection: &Connection,
    launch_id: &str,
    runs: Vec<RunningLaunch>,
    agents: &Agents,
) -> Result<Vec<Root>, ReadError> {
    let mut roots = rows(
        connection,
        "SELECT p.pid, p.project_id, j.name AS project, t.kind, t.task_id, h.id AS thread_id, k.title, s.agent_id
             FROM processes p
             JOIN provider_sessions s ON s.id = p.provider_session_id
             JOIN threads t ON t.id = s.thread_id
             JOIN projects j ON j.id = p.project_id
             LEFT JOIN tasks k ON k.id = t.task_id
             LEFT JOIN threads h ON h.task_id = t.task_id AND h.kind = 'task'
             WHERE p.runtime_instance_id = ?1 AND p.purpose = 'agent' AND p.state = 'running' AND p.pid IS NOT NULL
             ORDER BY p.launched_at, p.rowid",
        [launch_id],
        |row| {
            let kind: String = row.get("kind")?;
            let work = Work {
                kind: match kind.as_str() {
                    "coordinator" => LoadShareKind::Coordinator,
                    _ => LoadShareKind::Task,
                },
                project_id: row.get("project_id")?,
                project: row.get("project")?,
                task_id: row.get("task_id")?,
                thread_id: row.get("thread_id")?,
                title: row.get("title")?,
                agent: Some(agent_of(agents, row.get("agent_id")?)),
                leads: kind == "task",
            };
            Ok(work.root(row.get("pid")?))
        },
    )?;
    for run in runs {
        let project = "SELECT name FROM projects WHERE id = ?1";
        let project = first(connection, project, [&run.project_id], |row| row.get(0))?;
        let task = match &run.task_id {
            None => None,
            Some(task_id) => first(
                connection,
                "SELECT k.title, h.id FROM tasks k LEFT JOIN threads h ON h.task_id = k.id AND h.kind = 'task'
                 WHERE k.id = ?1",
                [task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?,
        };
        let (title, thread_id) = task.unzip();
        let work = Work {
            kind: LoadShareKind::Run,
            project_id: run.project_id,
            project: project.unwrap_or_default(),
            task_id: run.task_id,
            thread_id: thread_id.flatten(),
            title,
            agent: None,
            leads: false,
        };
        roots.push(work.root(run.pid));
    }
    Ok(roots)
}

/// The pieces of work processes' environments name, by what they say, as the store knows them now: those it doesn't, such as
/// another Althar's, are left out.
pub(super) fn named(
    connection: &Connection,
    keys: HashSet<String>,
    agents: &Agents,
) -> Result<BTreeMap<String, Work>, ReadError> {
    let mut works = BTreeMap::new();
    for key in keys {
        if let Some(work) = work_named(connection, &key, agents)? {
            works.insert(key, work);
        }
    }
    Ok(works)
}

fn work_named(
    connection: &Connection,
    key: &str,
    agents: &Agents,
) -> Result<Option<Work>, ReadError> {
    let Some(marked) = Marked::of(key) else {
        return Ok(None);
    };
    let (kind, project_id) = match marked {
        Marked::Task(task_id) => {
            let mut work = connection
                .prepare_cached(
                    "SELECT k.project_id, j.name AS project, h.id AS thread_id, k.title
                     FROM tasks k JOIN projects j ON j.id = k.project_id
                     LEFT JOIN threads h ON h.task_id = k.id AND h.kind = 'task'
                     WHERE k.id = ?1",
                )?
                .query_row([task_id], |row| {
                    Ok(Work {
                        kind: LoadShareKind::Task,
                        project_id: row.get("project_id")?,
                        project: row.get("project")?,
                        task_id: Some(task_id.to_owned()),
                        thread_id: row.get("thread_id")?,
                        title: row.get("title")?,
                        agent: None,
                        leads: true,
                    })
                })
                .optional()?;
            if let Some(work) = &mut work {
                work.agent = latest_agent(connection, work.thread_id.as_deref(), agents)?;
            }
            return Ok(work);
        }
        Marked::Coordinator(project_id) => (LoadShareKind::Coordinator, project_id),
        Marked::Run(project_id) => (LoadShareKind::Run, project_id),
    };
    let project: Option<(String, Option<String>)> = first(
        connection,
        "SELECT name, (SELECT id FROM threads WHERE project_id = j.id AND kind = 'coordinator' ORDER BY rowid LIMIT 1)
         FROM projects j WHERE id = ?1",
        [project_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((project, coordinator)) = project else {
        return Ok(None);
    };
    let agent = match kind {
        LoadShareKind::Coordinator => latest_agent(connection, coordinator.as_deref(), agents)?,
        LoadShareKind::Task | LoadShareKind::Run => None,
    };
    Ok(Some(Work {
        kind,
        project_id: project_id.to_owned(),
        project,
        task_id: None,
        thread_id: None,
        title: None,
        agent,
        leads: false,
    }))
}

/// The agent a thread's newest session is.
fn latest_agent(
    connection: &Connection,
    thread_id: Option<&str>,
    agents: &Agents,
) -> Result<Option<LoadShareAgent>, ReadError> {
    let newest =
        "SELECT agent_id FROM provider_sessions WHERE thread_id = ?1 ORDER BY rowid DESC LIMIT 1";
    let agent = first(connection, newest, params![thread_id], |row| row.get(0))?;
    Ok(agent.map(|id| agent_of(agents, id)))
}
