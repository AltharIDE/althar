//! A task's worktrees set up as they are made (packages/runtime/src/workspace/launches/setups.ts; ADR-023): a recorded
//! setup replayed, else the line kept for the repository, else the install its lockfile names. Here is what is set up with
//! nothing to run, which is kept as set up at once. One that has something to run is left unset, as the TypeScript's is where
//! it stops before a setup began: what runs programs for a task sets it up, before its lead's first turn at the latest.

use std::path::Path;
use std::sync::Arc;

use althar_domain::AggregateType;
use althar_kit::background::{Background, KeyedLock, Scope};
use althar_record::json::Json;
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use althar_rules::reach::install_in;
use althar_rules::system::Machine;
use rusqlite::Connection;

use crate::projects::on_disk;
use crate::projects::setup::recorded_of;

/// The setups of a workspace's tasks' folders. Cloning it shares it.
#[derive(Clone)]
pub struct Setups(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    background: Background,
    scope: Scope,
    /// One worktree is set up at a time: a second asking waits for the first, then finds it set up.
    setting_up: KeyedLock,
}

/// A worktree not set up yet, and what its repository has to set it up with.
struct Unset {
    id: String,
    project_id: String,
    worktree: String,
    /// The repository's folder in its clone, where it isn't its root.
    within: Option<String>,
    /// The line kept for it, run as it is.
    kept: Option<String>,
    recorded: Option<String>,
}

impl Setups {
    /// Those begun go on through `background` until `scope` closes.
    pub fn new(ledger: Ledger, instance: Instance, background: Background, scope: Scope) -> Self {
        Self(Arc::new(Inner {
            reads: Reads::new(ledger.store().clone()),
            ledger,
            instance,
            background,
            scope,
            setting_up: KeyedLock::new(),
        }))
    }

    /// Sets a task's worktrees up, side by side, without anyone waiting: each as it is once it is ready. An aside's copy, on
    /// Scratch, is never set up.
    pub fn begin(&self, task_id: &str) {
        let (inner, task_id) = (self.0.clone(), task_id.to_owned());
        let work = async move {
            if let Err(error) = inner.ready(&task_id).await {
                tracing::warn!(error = %error, "Could not set up a task's worktrees");
            }
        };
        self.0.background.fork("Setups.begin", &self.0.scope, work);
    }

    /// Sets a task's worktrees up as [`Self::begin`] does, and is over once they are: what a lead's first turn waits for.
    pub async fn set_up(&self, task_id: &str) {
        if let Err(error) = self.0.ready(task_id).await {
            tracing::warn!(error = %error, "Could not set up a task's worktrees");
        }
    }

    /// Sets a task's worktrees up before anything runs from them. Refused where one has something to run for it, which
    /// isn't run here yet.
    pub async fn ready(&self, task_id: &str) -> Result<(), ActError> {
        self.0.ready(task_id).await?;
        self.owing(task_id, false).await
    }

    /// Refused as [`Self::ready`] is, for an aside's worktrees too, whose setup is owed only once it is a task.
    pub async fn owes(&self, task_id: &str) -> Result<(), ActError> {
        self.owing(task_id, true).await
    }

    async fn owing(&self, task_id: &str, aside: bool) -> Result<(), ActError> {
        let (inner, task_id) = (&self.0, task_id.to_owned());
        let device_id = inner.instance.device_id.clone();
        let read = move |connection: &Connection| {
            let ids = unset_of(connection, &device_id, &task_id, aside)?;
            let unset = ids.iter().map(|id| unset(connection, id));
            unset.collect::<Result<Vec<_>, _>>()
        };
        let left = inner.reads.run(Lane::Interactive, read).await?;
        let needs_a_run = on_disk(move || left.iter().flatten().any(needs)).await?;
        if needs_a_run {
            return Err(ActError::owed("setting a task's worktree up"));
        }
        Ok(())
    }
}

impl Inner {
    async fn ready(&self, task_id: &str) -> Result<(), ActError> {
        let device_id = self.instance.device_id.clone();
        let task_id = task_id.to_owned();
        let read = move |connection: &Connection| unset_of(connection, &device_id, &task_id, false);
        let unset = self.reads.run(Lane::Interactive, read).await?;
        futures_util::future::try_join_all(unset.iter().map(|folder_id| self.settle(folder_id)))
            .await?;
        Ok(())
    }

    async fn settle(&self, folder_id: &str) -> Result<(), ActError> {
        let settling = async {
            let id = folder_id.to_owned();
            let read = move |connection: &Connection| unset(connection, &id);
            let Some(unset) = self.reads.run(Lane::Interactive, read).await? else {
                return Ok(());
            };
            let (unset, needs) = on_disk(move || {
                let needs = needs(&unset);
                (unset, needs)
            })
            .await?;
            if needs {
                return Ok(());
            }
            let system_id = self.instance.system_id.clone();
            let keep = move |writing: &Writing<'_>| nothing_ran(writing, &unset, &system_id);
            self.ledger.write(None, keep).await
        };
        self.setting_up.with_lock(folder_id, settling).await
    }
}

/// The worktrees of a task on this computer that aren't set up yet: none for one on a worker, or for an aside but where its
/// are asked for too.
fn unset_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
    aside: bool,
) -> Result<Vec<String>, ReadError> {
    let worker: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(parameters, '$.workerId') FROM task_plans WHERE state = 'accepted' AND task_id = ?1
          ORDER BY decided_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    if worker.flatten().is_some() {
        return Ok(Vec::new());
    }
    rows(
        connection,
        "SELECT w.id FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
        WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.state = 'ready' AND (w.access = 'write' OR w.trust = 'full') AND w.kind IS NULL AND w.setup IS NULL
          AND (?3 OR coalesce((SELECT k.shelf FROM tasks k WHERE k.id = w.task_id), '') <> 'scratch')
        ORDER BY b.created_at, b.rowid",
        (task_id, device_id, aside),
        |row| row.get(0),
    )
}

/// A worktree still to be set up: not an abandoned task's, unless its folder came back once it was removed (ADR-056), nor
/// one whose project was removed.
fn unset(connection: &Connection, folder_id: &str) -> Result<Option<Unset>, ReadError> {
    first(
        connection,
        "SELECT w.id, w.project_id, w.path, b.folder, b.run_setup, b.recorded_setup
        FROM folders w
        JOIN repository_bindings b ON b.id = w.binding_id
        JOIN tasks k ON k.id = w.task_id AND (k.state <> 'abandoned' OR w.cleaned_at IS NOT NULL)
        JOIN projects p ON p.id = w.project_id AND p.archived_at IS NULL
        JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
        WHERE w.id = ?1 AND w.state = 'ready' AND (w.access = 'write' OR w.trust = 'full') AND w.kind IS NULL AND w.setup IS NULL",
        [folder_id],
        |row| {
            Ok(Unset {
                id: row.get(0)?,
                project_id: row.get(1)?,
                worktree: row.get(2)?,
                within: row.get(3)?,
                kept: row.get(4)?,
                recorded: row.get(5)?,
            })
        },
    )
}

/// Whether setting it up runs or copies anything. It waits on the disk.
fn needs(unset: &Unset) -> bool {
    // A recorded setup with nothing in it says the repository needs nothing.
    if let Some(recorded) = recorded_of(unset.recorded.as_deref()) {
        return !recorded.commands.is_empty() || !recorded.copy.is_empty();
    }
    let within = unset.within.as_deref();
    let folder = within.map_or_else(
        || unset.worktree.clone(),
        |within| {
            let folder = Path::new(&unset.worktree).join(within);
            folder.to_string_lossy().into_owned()
        },
    );
    unset.kept.is_some() || install_in(&folder, &unset.worktree, &Machine::local()).is_some()
}

/// Keeps a worktree as set up with nothing run.
fn nothing_ran(writing: &Writing<'_>, unset: &Unset, system_id: &str) -> Result<(), ActError> {
    let said = fields! {
        "at" => writing.timestamp()?,
        "command" => Json::Null,
        "code" => Json::Null,
        "timedOut" => false,
        "last" => Json::Null,
    };
    let revision = writing.change(&unset.id, &set!("folders"; "setup" => said.text()))?;
    writing.record(&Fact {
        project_id: Some(&unset.project_id),
        aggregate_type: AggregateType::Folder,
        aggregate_id: &unset.id,
        revision,
        kind: "folder.set_up",
        payload: fields! { "command" => Json::Null, "code" => Json::Null, "timedOut" => false },
        actor_id: system_id,
        command_id: None,
    })?;
    Ok(())
}
