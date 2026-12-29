//! What the person changes of a project that is only its own rows (packages/runtime/src/workspace/projects/projects.ts):
//! its name, its ink, the tracker it is bound to, and a repository left out of it. Each is one of the project's own
//! facts, so every read of the project reads again. The folders a project comes from are granted in [`grants`].

pub mod grants;

use std::path::Path;

use althar_domain::AggregateType;
use althar_kit::errors::{ErrorCode, ProjectRefusal};
use althar_kit::files::real_path;
use althar_kit::js;
use althar_record::json::Json;
use althar_record::ledger::Table;
use althar_record::{Fact, Writing, fields, set, sql};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, ReadError};
use althar_wire::generated::{ProjectInk, ProjectTracker};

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

/// Who changes a project, and by which command.
pub struct By<'a> {
    pub instance: &'a Instance,
    pub command_id: &'a str,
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
            command_id: Some(self.command_id),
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
            return Err(ErrorCode::ProjectRefused {
                why: ProjectRefusal::NoName,
            }
            .into());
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
            return Err(ErrorCode::ProjectRefused {
                why: ProjectRefusal::LastRepository,
            }
            .into());
        }
        writing.run(
            sql!("UPDATE repository_bindings SET detached_at = ?1 WHERE id = ?2"),
            (writing.timestamp()?, repository_id),
        )?;
        let stood = standing(writing, project_id)?;
        let revision = writing.bump(Table::Projects, project_id, stood)?;
        let payload = fields! { "repository" => name };
        self.record(
            writing,
            project_id,
            revision,
            "project.repository_left_out",
            payload,
        )
    }
}
