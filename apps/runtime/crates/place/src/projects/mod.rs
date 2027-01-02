//! Projects (packages/runtime/src/workspace/projects; docs/architecture/01). Opening a folder makes it a project
//! ([`opening`]): of the repository it is, of a folder inside one (one package of a monorepo, say), or of the repositories
//! directly inside it, as many as the person keeps ([`reading`]); a folder is got ready for it ([`folder_setup`]), or a new
//! repository made ([`new_repository`]), or cloned ([`cloning`]); one only here is put on a host ([`publishing`]). Its repositories are read, added and set ([`repositories`], [`setting`]), and it is
//! removed from Althar and brought back ([`removing`], [`opening`]).
//!
//! And here what the person changes of a project that is only its own rows: its name, its ink, the tracker it is bound to,
//! and a repository left out of it. Each is one of the project's own facts, so every read of the project reads again.
//!
//! Git runs outside the store's transactions: the facts are read first.

pub mod cloning;
pub mod contents;
pub mod folder_setup;
pub mod found;
pub mod grants;
pub mod names;
pub mod new_branch;
pub mod new_change;
pub mod new_repository;
pub mod opening;
pub mod publishing;
pub mod reading;
pub mod removing;
pub mod repositories;
pub mod setting;
pub mod setup;
pub mod tasks;
pub mod towards;
pub mod vocabulary;
pub mod waits;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use althar_domain::AggregateType;
use althar_git::Git;
use althar_kit::background::KeyedLock;
use althar_kit::errors::{ErrorCode, FolderRefusal, ProjectRefusal};
use althar_kit::files::real_path;
use althar_kit::js;
use althar_record::json::Json;
use althar_record::ledger::Table;
use althar_record::{Cause, Fact, Ledger, Writing, fields, set, sql};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use althar_wire::generated::{ProjectInk, ProjectTracker};
use rusqlite::Connection;

/// The projects of a workspace, as what they are made of is read with git and changed. Cloning it shares it.
#[derive(Clone)]
pub struct Projects {
    ledger: Ledger,
    reads: Reads,
    git: Git,
    instance: Instance,
    /// One add of a parent remote at a time in a clone, so two asked at once add it once: the second finds it there.
    parent_adds: Arc<KeyedLock>,
    /// Each repository's folders at the head of its default branch, as last read.
    trees: Arc<Mutex<HashMap<String, contents::Tree>>>,
}

impl Projects {
    pub fn new(ledger: Ledger, git: Git, instance: Instance) -> Self {
        Self {
            reads: Reads::new(ledger.store().clone()),
            ledger,
            git,
            instance,
            parent_adds: Arc::default(),
            trees: Arc::default(),
        }
    }

    async fn read<T: Send + 'static>(
        &self,
        query: impl FnOnce(&Connection, &Instance) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        let instance = self.instance.clone();
        let query = move |connection: &Connection| query(connection, &instance);
        self.reads.run(Lane::Interactive, query).await
    }

    async fn write<T: Send + 'static>(
        &self,
        cause: &Cause,
        write: impl FnOnce(&Writing<'_>, &Instance) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        let instance = self.instance.clone();
        let write = move |writing: &Writing<'_>| write(writing, &instance);
        self.ledger.write(Some(cause.clone()), write).await
    }
}

/// Looks at the disk off the threads that answer.
pub(crate) async fn on_disk<T: Send + 'static>(
    look: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ReadError> {
    let looked = tokio::task::spawn_blocking(look).await;
    looked.map_err(|stopped| ReadError::unreadable("the disk", stopped))
}

/// The path as the disk has it, its links followed, as git names a repository's root; itself where it isn't there. It waits
/// on the disk.
pub(crate) fn real(path: &str) -> String {
    let real = real_path(Path::new(path));
    real.map_or_else(
        |_| path.to_owned(),
        |real| real.to_string_lossy().into_owned(),
    )
}

/// A path's last name; nothing for a disk's root.
pub(crate) fn base_name(path: &str) -> String {
    let name = Path::new(path).file_name();
    name.map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A folder Althar won't make a project's repository of as it is.
pub(crate) fn folder_refused(why: FolderRefusal, path: &str) -> ActError {
    refused_of(why, path, None, None)
}

fn refused_of(
    why: FolderRefusal,
    path: &str,
    count: Option<usize>,
    names: Option<Vec<String>>,
) -> ActError {
    let above = || Path::new(path).parent().map(Path::to_string_lossy);
    let taken = why == FolderRefusal::Taken;
    ErrorCode::FolderRefused {
        why,
        folder: base_name(path),
        r#in: taken.then(|| base_name(&above().unwrap_or_default())),
        count: count.map(|count| count as f64),
        names,
    }
    .into()
}

fn refused(why: ProjectRefusal) -> ActError {
    ErrorCode::ProjectRefused { why }.into()
}

/// A project still in the window.
fn there(connection: &Connection, project_id: &str) -> Result<(), ReadError> {
    first(
        connection,
        "SELECT 1 FROM projects WHERE id = ?1 AND archived_at IS NULL",
        [project_id],
        |_| Ok(()),
    )?
    .ok_or_else(|| ReadError::not_found("project", project_id))
}

/// Who changes a project, and by which command.
pub struct By<'a> {
    pub instance: &'a Instance,
    pub command_id: Option<&'a str>,
}

/// A project still in the window: its revision.
fn standing(writing: &Writing<'_>, project_id: &str) -> Result<i64, ActError> {
    writing.read(|connection| {
        first(
            connection,
            "SELECT revision FROM projects WHERE id = ?1 AND archived_at IS NULL",
            [project_id],
            |row| row.get(0),
        )?
        .ok_or_else(|| ActError::not_found("project", project_id))
    })
}

impl By<'_> {
    /// Records a change to a project as one of its own, so every read of the project reads again.
    fn changed(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        kind: &'static str,
        payload: Json,
    ) -> Result<(), ActError> {
        let stood = standing(writing, project_id)?;
        let revision = writing.bump(Table::Projects, project_id, stood)?;
        self.record(writing, project_id, revision, kind, payload)
    }

    fn record(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        revision: i64,
        kind: &'static str,
        payload: Json,
    ) -> Result<(), ActError> {
        writing.record(&Fact {
            project_id: Some(project_id),
            aggregate_type: AggregateType::Project,
            aggregate_id: project_id,
            revision,
            kind,
            payload,
            actor_id: &self.instance.person_id,
            command_id: self.command_id,
        })?;
        Ok(())
    }

    /// Gives a project another name.
    pub fn rename(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        name: &str,
    ) -> Result<(), ActError> {
        let name = js::trim(name);
        if name.is_empty() {
            return Err(refused(ProjectRefusal::NoName));
        }
        standing(writing, project_id)?;
        let revision = writing.change(project_id, &set!("projects"; "name" => name.to_owned()))?;
        let payload = fields! { "name" => name };
        self.record(writing, project_id, revision, "project.renamed", payload)
    }

    /// Gives a project another ink.
    pub fn set_ink(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        ink: ProjectInk,
    ) -> Result<(), ActError> {
        standing(writing, project_id)?;
        let ink = ink.as_str();
        let revision = writing.change(project_id, &set!("projects"; "ink" => ink.to_owned()))?;
        let payload = fields! { "ink" => ink };
        self.record(writing, project_id, revision, "project.ink_set", payload)
    }

    /// Binds a project to the tracker its issues come from, a part of it where one is named; none unbinds it.
    pub fn set_tracker(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        tracker: Option<&ProjectTracker>,
    ) -> Result<(), ActError> {
        standing(writing, project_id)?;
        if let Some(tracker) = tracker {
            let connection_id = tracker.connection_id.as_str();
            writing.read(|connection| {
                first(
                    connection,
                    "SELECT 1 FROM connections WHERE id = ?1 AND device_id = ?2 AND state <> 'removed'",
                    (connection_id, &self.instance.device_id),
                    |_| Ok(()),
                )?
                .ok_or_else(|| ActError::not_found("connection", connection_id))
            })?;
        }
        let container = tracker.and_then(|tracker| tracker.container.as_ref());
        let columns = set!("projects";
            "tracker_connection_id" => tracker.map(|tracker| tracker.connection_id.clone()),
            "tracker_container_id" => container.map(|container| container.id.clone()),
            "tracker_container_name" => container.map(|container| container.name.clone()),
        );
        let revision = writing.change(project_id, &columns)?;
        let payload = match tracker {
            None => fields! { "tracker" => Json::Null },
            Some(tracker) => fields! {
                "connectionId" => tracker.connection_id.as_str(),
                "container" => container.map(|container| container.name.clone()),
            },
        };
        self.record(
            writing,
            project_id,
            revision,
            "project.tracker_set",
            payload,
        )
    }

    /// Leaves one of a project's repositories out of it: its last one stays.
    pub fn leave_out(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        repository_id: &str,
    ) -> Result<(), ActError> {
        let (name, others): (String, i64) = writing.read(|connection| {
            first(
                connection,
                "SELECT b.display_name, (SELECT count(*) FROM repository_bindings o
                  WHERE o.project_id = b.project_id AND o.detached_at IS NULL AND o.id <> b.id)
                FROM repository_bindings b WHERE b.id = ?1 AND b.project_id = ?2 AND b.detached_at IS NULL",
                (repository_id, project_id),
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?
            .ok_or_else(|| ActError::not_found("repository", repository_id))
        })?;
        if others == 0 {
            return Err(refused(ProjectRefusal::LastRepository));
        }
        writing.run(
            sql!("UPDATE repository_bindings SET detached_at = ?1 WHERE id = ?2"),
            (writing.timestamp()?, repository_id),
        )?;
        let payload = fields! { "repository" => name };
        self.changed(writing, project_id, "project.repository_left_out", payload)
    }
}
