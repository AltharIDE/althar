//! A task's setup on its worker (`workerPlan`, packages/runtime/src/workspace/launches/setups.ts): what the worker runs in each of its
//! repositories as the task's folder first opens there, what undoes it just before the folder goes, and what the task's thread says of
//! it, from as it starts there to how it ended.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_record::Writing;
use althar_rt_workers::runs::process::SetupResult;
use althar_rt_workers::runs::starts::Steps;

use super::*;

/// What a repository of a task is set up with on its worker.
pub struct WorkerPlan {
    pub setup: Option<Steps>,
    /// Undoes it, as recorded now: the worker keeps the latest it is sent.
    pub teardown: Option<Steps>,
    /// Its setup, as the thread says it: none where nothing sets it up.
    pub says: Option<SaysSetup>,
}

/// A repository's setup on a worker, as its thread says it. Cloning it shares it.
#[derive(Clone)]
pub struct SaysSetup(Arc<Said>);

struct Said {
    setups: Setups,
    unset: Unset,
    task_id: String,
    command: String,
    /// The line kept for it, in place of one recorded.
    is_kept: bool,
    /// What it copies from the person's checkout, which doesn't reach a worker.
    missing: Vec<String>,
    now: Mutex<Now>,
}

/// Its item in the thread: the task's card reads a setup under way from it, so a lead that waits minutes for its worker's install says
/// so, as one here does, rather than seeming to think.
#[derive(Default)]
struct Now {
    item: Option<String>,
    started_at: String,
    ended: bool,
}

impl Said {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn shown(&self, started_at: &str, ended: Json) -> Content {
        Content::made(
            ThreadItemKind::Setup,
            fields! {
                "repository" => self.unset.name.clone(),
                "command" => self.command.clone(),
                "kept" => self.is_kept,
                "startedAt" => started_at.to_owned(),
                "ended" => ended,
            },
        )
    }

    async fn posts(&self, shown: Content) -> Result<String, ActError> {
        let at = At::of(&self.unset.project_id, &self.unset.thread_id);
        let post = move |writing: &Writing<'_>| add_item(writing, &at, &shown);
        Ok(self.setups.0.ledger.write(None, post).await?.id)
    }

    async fn begins(&self) -> Result<(), ActError> {
        let started_at = self.setups.0.ledger.making().timestamp()?;
        {
            let mut now = self.now();
            if now.item.is_some() || now.ended {
                return Ok(());
            }
            now.started_at.clone_from(&started_at);
        }
        let item = self.posts(self.shown(&started_at, Json::Null)).await?;
        self.now().item = Some(item);
        tracing::info!(
            task = self.task_id,
            folder = self.unset.id,
            repository = self.unset.name,
            "Setting up a task’s folder on its worker"
        );
        Ok(())
    }

    async fn records(&self, result: Option<&SetupResult>) -> Result<(), ActError> {
        let at = self.setups.0.ledger.making().timestamp()?;
        let (item, started_at) = {
            let mut now = self.now();
            now.ended = true;
            (now.item.clone(), now.started_at.clone())
        };
        let last = result.map(|ran| String::from_utf8_lossy(&ran.output).into_owned());
        let last = last.filter(|printed| !printed.is_empty());
        let done = SetUp {
            command: Some(self.command.clone()),
            code: result.map(|ran| i64::from(ran.code)),
            timed_out: result.is_some_and(|ran| ran.timed_out),
            last: last.map(|printed| words::last_lines_of(&printed)),
            missing: self.missing.clone(),
            ..SetUp::nothing(at)
        };
        let inner = &self.setups.0;
        inner.keep(&self.unset, &done).await?;
        let shown = self.shown(&started_at, done.ended());
        match item {
            Some(item) => inner.say(&self.unset, &item, &shown).await?,
            None => drop(self.posts(shown).await?),
        }
        tracing::info!(
            task = self.task_id,
            folder = self.unset.id,
            repository = self.unset.name,
            code = done.code,
            timed_out = done.timed_out,
            "Set up a task’s folder on its worker"
        );
        Ok(())
    }

    async fn unfinished(&self) -> Result<(), ActError> {
        let (item, started_at) = {
            let mut now = self.now();
            let Some(item) = now.item.clone().filter(|_| !now.ended) else {
                return Ok(());
            };
            now.ended = true;
            (item, now.started_at.clone())
        };
        // Nothing kept on its folder: its next opening there sets it up again.
        let inner = &self.setups.0;
        let ended = stopped_at(inner.ledger.making().timestamp()?);
        let shown = self.shown(&started_at, ended);
        inner.say(&self.unset, &item, &shown).await?;
        tracing::info!(
            task = self.task_id,
            folder = self.unset.id,
            repository = self.unset.name,
            "A task’s folder on its worker stopped opening as it was set up"
        );
        Ok(())
    }
}

impl SaysSetup {
    /// It starts there: under way in the thread from now. It never fails: what can't be said is logged.
    pub async fn begins(&self) {
        if let Err(error) = self.0.begins().await {
            tracing::warn!(%error, "Could not say a worker setup began");
        }
    }

    /// Keeps how it went, as opening the folder found it.
    pub async fn records(&self, result: Option<&SetupResult>) {
        if let Err(error) = self.0.records(result).await {
            tracing::warn!(%error, "Could not keep the worker setup result");
        }
    }

    /// The folder didn't open after all: one said under way says it stopped, kept nowhere, to run again.
    pub async fn unfinished(&self) {
        if let Err(error) = self.0.unfinished().await {
            tracing::warn!(%error, "Could not close a worker setup");
        }
    }
}

/// A folder of a task's to set up on its worker, with what its workers' setup is, where a lead recorded one there. A task's worktree
/// alone, or the person's checkout it works in.
fn unset_there(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
    folder_id: &str,
) -> Result<Option<(Unset, Option<String>)>, ReadError> {
    first(
        connection,
        "SELECT w.project_id, t.id, w.path, b.folder, b.display_name, b.run_setup, b.recorded_setup, b.worker_setup
        FROM folders w
        JOIN repository_bindings b ON b.id = w.binding_id
        JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
        WHERE w.id = ?1 AND w.task_id = ?2 AND w.device_id = ?3 AND w.state = 'ready' AND w.access = 'write'
          AND (w.kind IS NULL OR w.kind = 'checkout')",
        [folder_id, task_id, device_id],
        |row| {
            let unset = Unset {
                id: folder_id.to_owned(),
                project_id: row.get(0)?,
                thread_id: row.get(1)?,
                worktree: PathBuf::from(row.get::<_, String>(2)?),
                within: row.get(3)?,
                name: row.get(4)?,
                kept: row.get(5)?,
                recorded: row.get(6)?,
                checkout: None,
            };
            Ok((unset, row.get(7)?))
        },
    )
}

/// A path in a repository, as a worker has it.
pub fn there(within: Option<&str>) -> String {
    let within = within.unwrap_or_default();
    within
        .split(std::path::MAIN_SEPARATOR)
        .collect::<Vec<_>>()
        .join("/")
}

impl Setups {
    /// What a folder of a task's is set up with on its worker: what a lead recorded on one, where one did; else the repository's own.
    /// None where it isn't the task's, or there is nothing to do or undo.
    pub async fn worker_plan(
        &self,
        task_id: &str,
        folder_id: &str,
    ) -> Result<Option<WorkerPlan>, ActError> {
        let device_id = self.0.instance.device_id.clone();
        let (task, folder) = (task_id.to_owned(), folder_id.to_owned());
        let read =
            move |connection: &Connection| unset_there(connection, &device_id, &task, &folder);
        let Some((mut unset, worker)) = self.0.reads.run(Lane::Interactive, read).await? else {
            return Ok(None);
        };
        // One recorded that can't be read is as none.
        if recorded_of(worker.as_deref()).is_some() {
            unset.recorded = worker;
        }
        let (unset, plan) = on_disk(move || {
            let plan = plan_of(&unset);
            (unset, plan)
        })
        .await?;
        let directory = there(unset.within.as_deref());
        let steps = |commands: Vec<String>| {
            let directory = directory.clone();
            (!commands.is_empty()).then_some(Steps {
                directory,
                commands,
            })
        };
        let recorded = plan.recorded;
        let undo = recorded.as_ref().and_then(|one| one.teardown.clone());
        let teardown = steps(undo.unwrap_or_default());
        let Some(command) = plan.command else {
            return Ok(teardown.is_some().then_some(WorkerPlan {
                setup: None,
                teardown,
                says: None,
            }));
        };
        let is_kept = recorded.is_none() && unset.kept.is_some();
        let (commands, missing) = match recorded {
            Some(recorded) => (recorded.commands, recorded.copy),
            None => (vec![command.clone()], Vec::new()),
        };
        let said = Said {
            setups: self.clone(),
            unset,
            task_id: task_id.to_owned(),
            command,
            is_kept,
            missing,
            now: Mutex::new(Now {
                started_at: self.0.ledger.making().timestamp()?,
                ..Now::default()
            }),
        };
        // A setup that only copies runs nothing there, and still says what it couldn't take.
        Ok(Some(WorkerPlan {
            setup: steps(commands),
            teardown,
            says: Some(SaysSetup(Arc::new(said))),
        }))
    }
}
