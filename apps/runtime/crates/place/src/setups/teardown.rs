//! A task's folder torn down the way it was set up, just before it goes (packages/runtime/src/workspace/launches/teardowns.ts;
//! ADR-023): the teardown recorded beside its repository's setup undoes what the setup started outside the folder that would
//! outlive it, such as a Compose stack and its volumes, with the stack name the task's folder gives, so it acts on that
//! task's alone. It runs the teardown recorded now, whatever the folder was set up with. Never where nothing set the folder
//! up, in another tool's folder, nor in the person's own checkout.
//!
//! It never holds the folder up: it has two minutes, and one that fails is said in the task's thread, and the folder goes
//! all the same.

use std::path::{Path, PathBuf};

use althar_domain::{AggregateType, ThreadItemKind};
use althar_record::json::Json;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rules::system::Platform;
use rusqlite::Connection;

use super::lines::Line;
use super::words::{How, line_of, torn_words};
use super::{Inner, Setups, on_a_worker};
use crate::projects::on_disk;
use crate::projects::setup::recorded_of;

/// Whether a folder may go now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Torn {
    /// What there was to undo is undone, or its thread says it isn't.
    Down,
    /// Althar stops, and stopped its teardown part way: the folder stays, so it is torn down whole when it goes.
    Cut,
}

/// A worktree with a teardown to run.
pub struct Tearing {
    folder_id: String,
    project_id: String,
    thread_id: Option<String>,
    worktree: PathBuf,
    within: Option<String>,
    name: String,
    commands: Vec<String>,
    /// How it was set up, as its folder keeps it.
    setup: String,
}

impl Tearing {
    /// Where it runs: the repository's folder in the worktree.
    fn folder(&self) -> PathBuf {
        self.worktree.join(self.within.as_deref().unwrap_or(""))
    }
}

impl Setups {
    /// Runs the teardown recorded for a worktree's repository in it, before it goes; nothing where there is none, or it isn't
    /// one to tear down. Never fails.
    pub async fn tear_down(&self, folder_id: &str) -> Torn {
        match self.teardown_of(folder_id).await {
            Some(one) => self.run_teardown(&one).await,
            None => Torn::Down,
        }
    }

    /// The teardown to run in a worktree before it goes, for who looks at what is in it before and after.
    pub async fn teardown_of(&self, folder_id: &str) -> Option<Tearing> {
        let found = self.0.teardown_of(folder_id).await;
        found.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read how to tear down a task’s folder before it went");
            None
        })
    }

    /// Whether what a worktree of a task here was set up with is undone, or was cut short, and the worktree still here.
    pub async fn is_undone(&self, task_id: &str) -> Result<bool, ActError> {
        let task_id = task_id.to_owned();
        let read = move |connection: &Connection| {
            let undone = "SELECT count(*) > 0 FROM folders
                WHERE task_id = ?1 AND state = 'ready' AND kind IS NULL AND json_extract(setup, '$.unfinished') = 1";
            let undone: Option<bool> = first(connection, undone, [task_id], |row| row.get(0))?;
            Ok(undone.unwrap_or_default())
        };
        Ok(self.0.reads.run(Lane::Background, read).await?)
    }

    /// Runs it. Never fails.
    pub async fn run_teardown(&self, one: &Tearing) -> Torn {
        self.0.run_teardown(one).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not tear down a task’s folder before it went");
            Torn::Down
        })
    }
}

impl Inner {
    async fn teardown_of(&self, folder_id: &str) -> Result<Option<Tearing>, ActError> {
        let (id, device_id) = (folder_id.to_owned(), self.instance.device_id.clone());
        let read = move |connection: &Connection| tearing(connection, &id, &device_id);
        let Some(one) = self.reads.run(Lane::Background, read).await? else {
            return Ok(None);
        };
        // Gone already, as one deleted by hand: there is nowhere to run it.
        let looked = one.folder();
        Ok(on_disk(move || looked.exists()).await?.then_some(one))
    }

    /// Says on a folder that it is set up no more, before what its setup did is undone: whether it goes, stays or Althar
    /// quits meanwhile, work in it again sets it up first.
    async fn undoing(&self, one: &Tearing) -> Result<(), ActError> {
        let mut setup = Json::parse(&one.setup)
            .map_err(|error| ReadError::unreadable("a worktree's setup", error))?;
        if setup.get("unfinished").is_some() {
            return Ok(());
        }
        setup.set_before("unfinished", true, &[]);
        let (id, project_id) = (one.folder_id.clone(), one.project_id.clone());
        let system_id = self.instance.system_id.clone();
        let write = move |writing: &Writing<'_>| {
            let revision = writing.change(&id, &set!("folders"; "setup" => setup.text()))?;
            writing.record(&Fact {
                project_id: Some(&project_id),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &id,
                revision,
                kind: "folder.tearing_down",
                payload: fields! {},
                actor_id: &system_id,
                command_id: None,
            })?;
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, write).await
    }

    async fn run_teardown(&self, one: &Tearing) -> Result<Torn, ActError> {
        let folder_id = &one.folder_id;
        let folder = one.folder();
        let asked = Line {
            project_id: &one.project_id,
            folder: &folder,
            line: &line_of(&one.commands, Platform::here()),
            within: self.teardown_within,
            task_folder: one.worktree.parent(),
            env: &[],
        };
        self.undoing(one).await?;
        let Some(ran) = self.run_line(asked, &self.scope).await? else {
            return Ok(Torn::Cut);
        };
        if ran.code == Some(0) {
            tracing::info!(folder_id, "Tore down {}'s folder before it went", one.name);
            return Ok(Torn::Down);
        }
        let how = How {
            code: ran.code,
            timed_out: ran.timed_out,
            started: ran.started,
        };
        let words = torn_words(&one.name, how, None);
        tracing::warn!(
            folder_id,
            code = ran.code,
            timed_out = ran.timed_out,
            "{words}"
        );
        let Some(thread_id) = &one.thread_id else {
            return Ok(Torn::Down);
        };
        let shown = one.commands.join("\n");
        let details = match ran.printed.as_str() {
            "" => shown,
            printed => format!("{shown}\n\n{printed}"),
        };
        let notice = fields! {
            "source" => "runtime",
            "severity" => "warning",
            "title" => words,
            "description" => Json::Null,
            "details" => details,
        };
        let notice = Content::made(ThreadItemKind::Notice, notice);
        let at = At::of(&one.project_id, thread_id);
        let write = move |writing: &Writing<'_>| add_item(writing, &at, &notice).map(|_| ());
        self.ledger.write(None, write).await?;
        Ok(Torn::Down)
    }
}

/// A worktree of Althar's with a teardown to run, set up as it was made (an aside's never is), on this computer. None for a
/// task on a worker, whose setup ran there; nor while the task's other changes in this repository, beside it in the task's
/// folder, share its stack: it is undone only as the last of them goes, which would tear it down itself.
fn tearing(
    connection: &Connection,
    folder_id: &str,
    device_id: &str,
) -> Result<Option<Tearing>, ReadError> {
    let found = first(
        connection,
        "SELECT w.project_id, w.task_id, w.binding_id, w.path, b.folder, b.display_name, b.recorded_setup,
          (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task' ORDER BY t.created_at, t.rowid LIMIT 1), w.setup
        FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
        WHERE w.id = ?1 AND w.device_id = ?2 AND w.kind IS NULL AND w.made_by IS NULL
          AND (w.access = 'write' OR w.trust = 'full') AND w.setup IS NOT NULL",
        [folder_id, device_id],
        |row| {
            let (task_id, binding_id): (String, String) = (row.get(1)?, row.get(2)?);
            let recorded = recorded_of(row.get::<_, Option<String>>(6)?.as_deref());
            let tearing = Tearing {
                folder_id: folder_id.to_owned(),
                project_id: row.get(0)?,
                worktree: PathBuf::from(row.get::<_, String>(3)?),
                within: row.get(4)?,
                name: row.get(5)?,
                commands: recorded.and_then(|one| one.teardown).unwrap_or_default(),
                thread_id: row.get(7)?,
                setup: row.get(8)?,
            };
            Ok((task_id, binding_id, tearing))
        },
    )?;
    let Some((task_id, binding_id, one)) = found else {
        return Ok(None);
    };
    if one.commands.is_empty() || on_a_worker(connection, &task_id)? {
        return Ok(None);
    }
    let beside: Vec<String> = rows(
        connection,
        "SELECT path FROM folders
        WHERE task_id = ?1 AND binding_id = ?2 AND device_id = ?3 AND id != ?4
          AND state = 'ready' AND kind IS NULL AND made_by IS NULL AND (access = 'write' OR trust = 'full') AND setup IS NOT NULL",
        [&task_id, &binding_id, device_id, folder_id],
        |row| row.get(0),
    )?;
    let shares = |path: &String| Path::new(path).parent() == one.worktree.parent();
    Ok((!beside.iter().any(shares)).then_some(one))
}
