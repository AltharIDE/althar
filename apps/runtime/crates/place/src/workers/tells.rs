//! What the workers' side asks of the workspace's tasks, and is told of ([`TaskFolders`]): where a worker fetches a repository from, which
//! task folders it keeps (packages/runtime/src/workspace/workers/workerFolders.ts; ADR-103), how one opens for its branch to go up from
//! there, and, said in the task's thread, what a folder set aside as it opened and a teardown there that didn't go through.

use std::collections::HashSet;
use std::sync::Arc;

use althar_domain::ThreadItemKind;
use althar_record::{Ledger, fields};
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::redact::redact;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rt_workers::execution::{Aside, FetchesFrom, Opening, OpensFolder, Owned, TaskFolders};
use althar_rt_workers::runs::state::{TaskFolder, Torn};
use althar_web::Secret;
use futures_util::future::BoxFuture;
use rusqlite::Connection;

use super::fetching::Sources;
use super::opening::{Openings, worker_of};
use crate::projects::setup::recorded_of;
use crate::setups::words::{How, torn_words};

/// The runtime's own end of its workers' task folders. Cloning it shares it.
#[derive(Clone)]
pub struct Tells(Arc<Parts>);

/// What it stands on.
pub struct Parts {
    pub ledger: Ledger,
    pub sources: Sources,
    pub openings: Openings,
}

/// The task folders a worker keeps for this workspace: each task whose last accepted plan places it on the worker and that hasn't
/// settled, by its project and each of its folders. The projects named are all of the workspace's: a worker lets go each other task
/// folder of them it keeps, its work being where its task is now, or the task settled.
pub fn owned_of(connection: &Connection, worker_id: &str) -> Result<Owned, ReadError> {
    let project_ids = rows(connection, "SELECT id FROM projects", [], |row| row.get(0))?;
    // Each task at work's accepted plans, its latest first: where that places it is where the task works.
    let plans: Vec<(String, String, Option<String>)> = rows(
        connection,
        "SELECT p.task_id, t.project_id, p.parameters
      FROM task_plans p JOIN tasks t ON t.id = p.task_id
      WHERE p.state = 'accepted' AND t.state IN ('draft', 'open')
      ORDER BY p.task_id, p.decided_at DESC, p.rowid DESC",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let mut seen = HashSet::new();
    let mut folders = Vec::new();
    for (task_id, project_id, parameters) in plans {
        if !seen.insert(task_id.clone()) {
            continue;
        }
        let parameters = parameters.and_then(|text| serde_json::from_str(&text).ok());
        let parameters: serde_json::Value = parameters.unwrap_or_default();
        if parameters["workerId"].as_str() != Some(worker_id) {
            continue;
        }
        let its = "SELECT id FROM folders WHERE access = 'write' AND task_id = ?1";
        let ids: Vec<String> = rows(connection, its, [&task_id], |row| row.get(0))?;
        folders.extend(ids.into_iter().map(|folder_id| TaskFolder {
            project_id: project_id.clone(),
            folder_id,
        }));
    }
    Ok(Owned {
        project_ids,
        folders,
    })
}

/// A repository whose teardown a worker ran.
struct Ran {
    project_id: String,
    name: String,
    recorded: Option<String>,
    worker: Option<String>,
    thread_id: Option<String>,
}

impl Tells {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(parts))
    }

    async fn says(
        &self,
        project_id: String,
        thread_id: &str,
        notice: Content,
    ) -> Result<(), ActError> {
        let at = At::of(&project_id, thread_id);
        let post =
            move |writing: &althar_record::Writing<'_>| add_item(writing, &at, &notice).map(drop);
        self.0.ledger.write(None, post).await
    }

    /// How a worktree's task's folder opens on its worker for its branch to go up from there, as a command's would.
    async fn opens(&self, worktree: String) -> Result<Option<Opening>, ReadError> {
        let openings = &self.0.openings;
        let device_id = openings.instance.device_id.clone();
        let read = move |connection: &Connection| {
            let task =
                "SELECT w.task_id, t.project_id FROM folders w JOIN tasks t ON t.id = w.task_id
              WHERE w.path = ?1 AND w.device_id = ?2 AND w.access = 'write'";
            let of = |row: &rusqlite::Row<'_>| Ok((row.get::<_, String>(0)?, row.get(1)?));
            let Some((task_id, project_id)) = first(connection, task, [&worktree, &device_id], of)?
            else {
                return Ok(None);
            };
            let worker_id = worker_of(connection, &task_id)?;
            Ok::<_, ReadError>(worker_id.map(|worker_id| (project_id, task_id, worker_id)))
        };
        let found: Option<(String, String, String)> =
            openings.reads.run(Lane::Interactive, read).await?;
        let Some((project_id, task_id, worker_id)) = found else {
            return Ok(None);
        };
        let how = openings
            .for_command(&project_id, &task_id, &worker_id)
            .await;
        // Opened for a push, nothing waits on its setup to say it begins, as the TypeScript's says none.
        Ok(how.ok().map(|OpensFolder { opening, .. }| Opening {
            begins: None,
            ..opening
        }))
    }

    async fn says_aside(&self, aside: Aside) -> Result<(), ActError> {
        let openings = &self.0.openings;
        let (path, device_id) = (aside.worktree.clone(), openings.instance.device_id.clone());
        let read = move |connection: &Connection| {
            let lead = "SELECT h.id, t.project_id FROM folders w JOIN tasks t ON t.id = w.task_id
              JOIN threads h ON h.task_id = t.id AND h.kind = 'task'
              WHERE w.path = ?1 AND w.device_id = ?2 AND w.access = 'write'";
            let of = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
            first(connection, lead, [path, device_id], of)
        };
        let lead: Option<(String, String)> = openings.reads.run(Lane::Interactive, read).await?;
        let Some((thread_id, project_id)) = lead else {
            return Ok(());
        };
        let name = openings.called(&project_id, &aside.worker_id);
        let notice = aside_notice(&aside, &name);
        self.says(project_id, &thread_id, notice).await
    }

    async fn says_torn(&self, worker_id: &str, torn: Vec<Torn>) -> Result<(), ActError> {
        let openings = &self.0.openings;
        for ran in torn.into_iter().flat_map(|one| one.repositories) {
            if ran.code == 0 && !ran.timed_out {
                continue;
            }
            let folder_id = ran.folder_id.clone();
            let read = move |connection: &Connection| {
                let one = "SELECT w.project_id, b.display_name, b.recorded_setup, b.worker_setup,
                    (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task' ORDER BY t.created_at, t.rowid LIMIT 1)
                  FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
                  WHERE w.id = ?1";
                first(connection, one, [folder_id], |row| {
                    Ok(Ran {
                        project_id: row.get(0)?,
                        name: row.get(1)?,
                        recorded: row.get(2)?,
                        worker: row.get(3)?,
                        thread_id: row.get(4)?,
                    })
                })
            };
            let Some(one) = openings.reads.run(Lane::Interactive, read).await? else {
                continue;
            };
            // What a worker runs: what a lead recorded on one, where one did; else the repository's own.
            let of =
                |kept: &Option<String>| recorded_of(kept.as_deref()).and_then(|one| one.teardown);
            let shown = of(&one.worker).or_else(|| of(&one.recorded));
            let shown = shown.unwrap_or_default().join("\n");
            let printed = redact(&ran.printed);
            let how = How {
                code: Some(ran.code.into()),
                timed_out: ran.timed_out,
                started: true,
            };
            let name = openings.called(&one.project_id, worker_id);
            let words = torn_words(&one.name, how, Some(&name));
            tracing::warn!(
                folder = ran.folder_id,
                worker = worker_id,
                code = ran.code,
                timed_out = ran.timed_out,
                "{words}"
            );
            let Some(thread_id) = one.thread_id else {
                continue;
            };
            let details = match (shown.as_str(), printed.is_empty()) {
                (_, true) => shown,
                ("", _) => printed.to_string(),
                _ => format!("{shown}\n\n{printed}"),
            };
            let notice = Content::made(
                ThreadItemKind::Notice,
                fields! {
                    "source" => "runtime",
                    "severity" => "warning",
                    "title" => words,
                    "description" => althar_record::json::Json::Null,
                    "details" => details,
                },
            );
            self.says(one.project_id, &thread_id, notice).await?;
        }
        Ok(())
    }
}

impl TaskFolders for Tells {
    fn fetches_from(&self, worktree: &str) -> BoxFuture<'static, Option<FetchesFrom>> {
        let (own, worktree) = (self.clone(), worktree.to_owned());
        Box::pin(async move {
            let source = own.0.sources.of(worktree.as_ref()).await?;
            let sign_in = source.sign_in.into_iter().flatten();
            Some(FetchesFrom {
                url: source.url,
                remote: source.remote,
                repository: source.repository,
                host: source.host.map(str::to_owned),
                sign_in: sign_in.map(|one| (*one).to_owned()).collect(),
                header: source
                    .header
                    .as_ref()
                    .map(|header| Secret::told(header).to_owned()),
            })
        })
    }

    fn owned_on(&self, worker_id: &str) -> BoxFuture<'static, Result<Owned, String>> {
        let (reads, worker_id) = (self.0.openings.reads.clone(), worker_id.to_owned());
        Box::pin(async move {
            let read = move |connection: &Connection| owned_of(connection, &worker_id);
            let owned = reads.run(Lane::Background, read).await;
            owned.map_err(|error| error.to_string())
        })
    }

    fn opening_on(&self, worktree: &str) -> BoxFuture<'static, Option<Opening>> {
        let (own, worktree) = (self.clone(), worktree.to_owned());
        Box::pin(async move {
            own.opens(worktree).await.unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not read how a task’s folder opens on its worker");
                None
            })
        })
    }

    fn set_aside(&self, aside: Aside) -> BoxFuture<'static, ()> {
        let own = self.clone();
        Box::pin(async move {
            if let Err(error) = own.says_aside(aside).await {
                tracing::warn!(%error, "Could not say what a task’s folder set aside on its worker");
            }
        })
    }

    fn torn(&self, worker_id: &str, torn: Vec<Torn>) -> BoxFuture<'static, ()> {
        let (own, worker_id) = (self.clone(), worker_id.to_owned());
        Box::pin(async move {
            if let Err(error) = own.says_torn(&worker_id, torn).await {
                tracing::warn!(%error, "Could not say how a worker’s teardown went");
            }
        })
    }
}

/// What the thread says of what a task's folder set aside on its worker, `name` as the person calls it.
fn aside_notice(aside: &Aside, name: &str) -> Content {
    let folder = match aside.directory.as_str() {
        "" => "task’s folder".to_owned(),
        directory => format!("task’s {directory} folder"),
    };
    let had = format!(
        "The {folder} there had changes that never came here, as after a crash or a forced stop."
    );
    let at = &aside.at;
    let description = match &aside.came {
        Ok(()) => format!(
            "{had} All of them are kept, here and there, at {at}: run git stash apply {at} in the {folder} to bring them back."
        ),
        Err(why) => format!(
            "{had} All of them are kept there, at {at}: run git stash apply {at} in the {folder} on {name} to bring them back. They couldn’t come here: {why}"
        ),
    };
    Content::made(
        ThreadItemKind::Notice,
        fields! {
            "source" => "runtime",
            "severity" => "warning",
            "title" => format!("Work only {name} had was set aside"),
            "description" => description,
        },
    )
}
