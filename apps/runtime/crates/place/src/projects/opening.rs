//! A folder opened as a project, or the project it already is (`read` and `open`,
//! packages/runtime/src/workspace/projects/projects.ts).

use std::path::Path;

use althar_domain::{AggregateType, kinds};
use althar_kit::errors::ProjectRefusal;
use althar_record::json::Json;
use althar_record::{Cause, Envelope, Fact, Writing, fields, set, sql};
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, ReadError, content};
use althar_wire::generated::{FolderReadingKind, ProjectInk};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::names::{free_slug, given, ink_for, role_for, slugify};
use super::reading::{Found, Reading, describe, not_a_repository, read_folder, root_at};
use super::{Projects, on_disk, real, refused};
use crate::policy::revisions::seed_rules;

/// What a project's conversation says as it comes back, its folder added again after it was removed from Althar.
pub const BROUGHT_BACK: &str = "Back in Althar: you added its folder again.";

/// A project as opening its folder answers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedProject {
    pub project_id: String,
    pub slug: String,
    pub name: String,
    pub repository: String,
    pub coordinator_thread_id: String,
}

/// What opening a folder would make, with the project it already is, or the one removed from Althar there, where no other
/// has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    pub reading: Reading,
    pub project: Option<Known>,
    pub removed: Option<Known>,
}

/// A project a folder is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub id: String,
    pub name: String,
    slug: String,
    thread_id: String,
}

impl Known {
    fn opened(self, path: String) -> OpenedProject {
        OpenedProject {
            project_id: self.id,
            slug: self.slug,
            name: self.name,
            repository: path,
            coordinator_thread_id: self.thread_id,
        }
    }
}

/// How a folder is opened.
#[derive(Clone, Debug)]
pub struct Open {
    pub envelope: Envelope,
    pub path: String,
    pub name: Option<String>,
    /// The roots the person kept, which may include ones they added from elsewhere; every repository there without it.
    pub repositories: Option<Vec<String>>,
    /// The id the window made for a project made on purpose, so the mark it drew is the mark it gets: refused where it is
    /// taken. Such a project is made even where its folder is another project's already.
    pub project_id: Option<String>,
    /// With `project_id`, that a project removed from Althar at the folder comes back instead, under its own id.
    pub bring_back: bool,
    /// The ink the person chose; without it, the runtime's pick.
    pub ink: Option<ProjectInk>,
    /// Not a project of the person's but this computer's place for their chats with no project.
    pub computer: bool,
}

/// A repository of a project being made or added to, with what git says of it.
#[derive(Clone, Debug)]
pub(super) struct Kept {
    pub(super) found: Found,
    pub(super) remotes: Vec<String>,
    pub(super) base: String,
}

fn known(row: &rusqlite::Row<'_>) -> rusqlite::Result<Known> {
    Ok(Known {
        id: row.get(0)?,
        slug: row.get(1)?,
        name: row.get(2)?,
        thread_id: row.get(3)?,
    })
}

/// The project already opened at a folder on this device; with `removed`, one removed from Althar there, which adding the
/// folder again brings back: the one with the folder, else the one known by its root removed last. One opened before
/// folders were kept is known by its repository's root. This computer's place for chats is no project a folder opens.
fn known_at(
    connection: &Connection,
    instance: &Instance,
    path: &str,
    kind: FolderReadingKind,
    removed: bool,
) -> Result<Option<Known>, ReadError> {
    let person = &instance.person_id;
    let by_folder = first(
        connection,
        "SELECT p.id, p.slug, p.name, t.id FROM project_folders f JOIN projects p ON p.id = f.project_id
        JOIN threads t ON t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ?1
        WHERE f.path = ?2 AND f.device_id = ?3 AND p.kind = 'repository' AND (p.archived_at IS NOT NULL) = ?4",
        (person, path, &instance.device_id, removed),
        known,
    )?;
    if by_folder.is_some() || kind != FolderReadingKind::Repository {
        return Ok(by_folder);
    }
    let by_root = if removed {
        "SELECT p.id, p.slug, p.name, t.id FROM repository_locations l JOIN projects p ON p.id = l.project_id
        JOIN threads t ON t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ?1
        WHERE l.path = ?2 AND l.device_id = ?3 AND p.kind = 'repository' AND p.archived_at IS NOT NULL
          AND NOT EXISTS (SELECT 1 FROM project_folders f WHERE f.project_id = p.id)
        ORDER BY p.archived_at DESC, p.rowid DESC"
    } else {
        "SELECT p.id, p.slug, p.name, t.id FROM repository_locations l JOIN projects p ON p.id = l.project_id
        JOIN threads t ON t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ?1
        WHERE l.path = ?2 AND l.device_id = ?3 AND p.kind = 'repository' AND p.archived_at IS NULL
          AND NOT EXISTS (SELECT 1 FROM project_folders f WHERE f.project_id = p.id)"
    };
    first(
        connection,
        by_root,
        (person, path, &instance.device_id),
        known,
    )
}

/// This computer's place for chats, where it is made already.
fn computer_place(
    connection: &Connection,
    instance: &Instance,
) -> Result<Option<Known>, ReadError> {
    first(
        connection,
        "SELECT p.id, p.slug, p.name, t.id FROM projects p
        JOIN threads t ON t.project_id = p.id AND t.kind = 'coordinator' AND t.owner_actor_id = ?1
        WHERE p.kind = 'computer' AND p.device_id = ?2",
        (&instance.person_id, &instance.device_id),
        known,
    )
}

/// Binds a repository to a project: its row, where it is on this device, and its own way to run, last in the project's
/// list of what it runs.
pub(super) fn bind(
    writing: &Writing<'_>,
    instance: &Instance,
    project_id: &str,
    slug: &str,
    kept: &Kept,
) -> Result<(), ActError> {
    let created_at = writing.timestamp()?;
    let binding_id = writing.id::<kinds::RepositoryBinding>()?;
    let remotes = Json::from(kept.remotes.clone()).text();
    writing.insert(&set!("repository_bindings";
        "id" => binding_id.clone(),
        "project_id" => project_id.to_owned(),
        "slug" => slug.to_owned(),
        "role" => role_for(&kept.found.name).as_str().to_owned(),
        "display_name" => kept.found.name.clone(),
        "remote_fingerprints" => remotes.clone(),
        "default_base_ref" => kept.base.clone(),
        "folder" => kept.found.folder.clone(),
        "created_at" => created_at.clone(),
    ))?;
    writing.insert(&set!("repository_locations";
        "id" => writing.id::<kinds::RepositoryLocation>()?,
        "project_id" => project_id.to_owned(),
        "binding_id" => binding_id.clone(),
        "device_id" => instance.device_id.clone(),
        "kind" => "existing".to_owned(),
        "path" => kept.found.path.clone(),
        "observed_remotes" => remotes,
        "state" => "ready".to_owned(),
        "verified_at" => created_at.clone(),
        "created_at" => created_at.clone(),
    ))?;
    let last: Option<Option<i64>> = writing.read(|connection| {
        first(
            connection,
            "SELECT max(position) FROM runnables WHERE project_id = ?1",
            [project_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    writing.insert(&set!("runnables";
        "id" => writing.id::<kinds::Runnable>()?,
        "project_id" => project_id.to_owned(),
        "binding_id" => binding_id,
        "position" => last.flatten().unwrap_or(-1) + 1,
        "created_at" => created_at,
    ))?;
    Ok(())
}

impl Projects {
    /// What opening a folder would make, and the project it already is, read without changing anything.
    pub async fn opening(&self, opened: &str) -> Result<Opening, ActError> {
        let reading = read_folder(&self.git, opened).await?;
        // With no git here every folder reads as one git has yet to start in, a repository too: said now, not as it is
        // opened.
        if reading.repositories.is_empty() {
            let at = reading.path.as_deref().unwrap_or(opened);
            if let Err(failed) = self.git.top_level(Path::new(at)).await
                && failed.missing.is_some()
            {
                return Err(failed.into());
            }
        }
        let (at, kind) = (opened.to_owned(), reading.kind);
        let at = on_disk(move || real(&at)).await?;
        // The one removed is said before it is opened, so the window can say it comes back rather than make a new one.
        let (project, removed) = self
            .read(move |connection, instance| {
                let project = known_at(connection, instance, &at, kind, false)?;
                let removed = match &project {
                    Some(_) => None,
                    None => known_at(connection, instance, &at, kind, true)?,
                };
                Ok((project, removed))
            })
            .await?;
        Ok(Opening {
            reading,
            project,
            removed,
        })
    }

    /// The ones the person kept, as read here, or roots they added from elsewhere; each must still be a repository's root.
    async fn chosen(&self, open: &Open, reading: &Reading) -> Result<Vec<Kept>, ActError> {
        let chosen = match &open.repositories {
            None => reading.repositories.clone(),
            Some(roots) => {
                let mut chosen: Vec<Found> = Vec::new();
                for root in roots {
                    let named = root.clone();
                    let at = on_disk(move || real(&named)).await?;
                    if let Some(found) = reading.repositories.iter().find(|one| one.path == at) {
                        chosen.push(found.clone());
                    } else if let Some(at) = root_at(&self.git, root).await?
                        && !chosen.iter().any(|other| other.path == at)
                    {
                        chosen.push(describe(&self.git, &at, None).await);
                    }
                }
                chosen
            }
        };
        if chosen.is_empty() {
            // Said as the person chose it, not as the file system resolves it.
            return Err(not_a_repository(&open.path));
        }
        self.kept(chosen).await
    }

    /// Each repository with its remotes and its default branch.
    pub(super) async fn kept(&self, found: Vec<Found>) -> Result<Vec<Kept>, ActError> {
        let mut kept = Vec::with_capacity(found.len());
        for found in found {
            let at = Path::new(&found.path);
            kept.push(Kept {
                remotes: self.git.remote_urls(at).await?,
                base: self.git.default_branch(at, "origin").await,
                found,
            });
        }
        Ok(kept)
    }

    /// Opens a folder as a project, or finds the project it already is: the repository it is or is in, or the repositories
    /// directly inside it. A folder that was a project removed from Althar, and is no other's now, brings that project back
    /// as it was, whatever the person named or chose for it, and its conversation says so; one made on purpose, only with
    /// `bring_back`.
    pub async fn open(&self, cause: &Cause, open: Open) -> Result<OpenedProject, ActError> {
        let named = open.path.clone();
        let path = on_disk(move || real(&named)).await?;
        let reading = read_folder(&self.git, &path).await?;
        let (at, kind) = (path.clone(), reading.kind);
        let (computer, on_purpose) = (open.computer, open.project_id.is_some());
        let brings_back = !on_purpose || open.bring_back;
        let (known, removed) = self
            .read(move |connection, instance| {
                // This computer's place for chats is this device's one, wherever its folder is; it is made once.
                if computer {
                    return Ok((computer_place(connection, instance)?, None));
                }
                // A project made on purpose is new, wherever its folder is; opening a folder finds the project it is
                // already.
                let known = known_at(connection, instance, &at, kind, false)?;
                let removed = match known {
                    None if brings_back => known_at(connection, instance, &at, kind, true)?,
                    _ => None,
                };
                Ok((known.filter(|_| !on_purpose), removed))
            })
            .await?;
        if let Some(known) = known {
            return Ok(known.opened(path));
        }
        if let Some(removed) = removed {
            let envelope = open.envelope;
            let bring = move |writing: &Writing<'_>, _: &Instance| {
                bring_back(writing, &envelope, removed, path)
            };
            return self.write(cause, bring).await;
        }
        let repositories = self.chosen(&open, &reading).await?;
        let name = given(open.name.as_deref()).map_or(reading.name, str::to_owned);
        let make = move |writing: &Writing<'_>, instance: &Instance| {
            let envelope = open.envelope.clone();
            writing.once(&envelope, None, || {
                make(writing, instance, &open, name, path, &repositories)
            })
        };
        self.write(cause, make).await
    }
}

/// Brings a project removed from Althar back as it was: its tasks, their threads and worktrees, and its settings, under
/// its own id and name.
fn bring_back(
    writing: &Writing<'_>,
    envelope: &Envelope,
    removed: Known,
    path: String,
) -> Result<OpenedProject, ActError> {
    writing.once(envelope, None, || {
        // Read again where it is written: brought back meanwhile, by another open at the same moment, it is as it is, and
        // said once.
        let still: Option<bool> = writing.read(|connection| {
            first(
                connection,
                "SELECT archived_at IS NOT NULL FROM projects WHERE id = ?1",
                [&removed.id],
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        if still == Some(true) {
            let columns = set!("projects"; "archived_at" => None::<String>);
            let revision = writing.change(&removed.id, &columns)?;
            writing.record(&Fact {
                project_id: Some(&removed.id),
                aggregate_type: AggregateType::Project,
                aggregate_id: &removed.id,
                revision,
                kind: "project.brought_back",
                payload: fields! { "folder" => path.as_str() },
                actor_id: &envelope.actor_id,
                command_id: Some(&envelope.command_id),
            })?;
            // Its conversation says so where it picks up, as a line across it.
            let said = content!(Notice;
                "source" => "runtime", "severity" => "info", "title" => BROUGHT_BACK, "description" => None::<String>
            );
            add_item(writing, &At::thread(&removed.id, &removed.thread_id), &said)?;
        }
        Ok(removed.opened(path))
    })
}

fn texts(writing: &Writing<'_>, query: &'static str) -> Result<Vec<String>, ActError> {
    writing.read(|connection| rows(connection, query, [], |row| row.get(0)).map_err(ActError::from))
}

/// How many rows a query counts.
fn count(
    writing: &Writing<'_>,
    query: &'static str,
    params: impl rusqlite::Params,
) -> Result<i64, ActError> {
    let counted = writing.read(|connection| {
        first(connection, query, params, |row| row.get(0)).map_err(ActError::from)
    })?;
    Ok(counted.unwrap_or_default())
}

fn make(
    writing: &Writing<'_>,
    instance: &Instance,
    open: &Open,
    name: String,
    path: String,
    repositories: &[Kept],
) -> Result<OpenedProject, ActError> {
    let created_at = writing.timestamp()?;
    let project_id = match &open.project_id {
        None => writing.id::<kinds::Project>()?,
        Some(id) => {
            // The window's id is the one its mark was drawn from: one taken, by a project removed too, is refused rather
            // than shared.
            if count(writing, "SELECT count(*) FROM projects WHERE id = ?1", [id])? > 0 {
                return Err(refused(ProjectRefusal::IdTaken));
            }
            id.clone()
        }
    };
    let taken = texts(writing, "SELECT slug FROM projects")?;
    let slug = free_slug(&slugify(&name, "project"), &taken);
    let ink = match open.ink {
        Some(ink) => ink,
        None => ink_for(
            &project_id,
            &texts(
                writing,
                "SELECT ink FROM projects WHERE archived_at IS NULL",
            )?,
        ),
    };
    writing.insert(&set!("projects";
        "id" => project_id.clone(),
        "name" => name.clone(),
        "slug" => slug.clone(),
        "ink" => ink.as_str().to_owned(),
        "created_by_actor_id" => open.envelope.actor_id.clone(),
        "created_at" => created_at.clone(),
        "kind" if open.computer.then(|| "computer".to_owned()),
        "device_id" if open.computer.then(|| instance.device_id.clone()),
    ))?;
    // A project removed from Althar that isn't brought back here, as where an older window makes one on purpose at its
    // folder, lets go of the folder for this one: it is known by its repositories' roots from then on.
    writing.run(
        sql!(
            "DELETE FROM project_folders WHERE device_id = ?1 AND path = ?2
              AND project_id IN (SELECT id FROM projects WHERE archived_at IS NOT NULL)"
        ),
        (&instance.device_id, &path),
    )?;
    // One another project has stays that project's, which opening it finds; this one is known by its repositories.
    let held = count(
        writing,
        "SELECT count(*) FROM project_folders WHERE device_id = ?1 AND path = ?2",
        (&instance.device_id, &path),
    )?;
    if held == 0 {
        writing.insert(&set!("project_folders";
            "id" => writing.id::<kinds::ProjectFolder>()?,
            "project_id" => project_id.clone(),
            "device_id" => instance.device_id.clone(),
            "path" => path.clone(),
            "created_at" => created_at.clone(),
        ))?;
    }
    let mut slugs: Vec<String> = Vec::new();
    for kept in repositories {
        let slug = free_slug(&slugify(&kept.found.name, "repository"), &slugs);
        bind(writing, instance, &project_id, &slug, kept)?;
        slugs.push(slug);
    }
    let thread_id = writing.id::<kinds::Thread>()?;
    writing.insert(&set!("threads";
        "id" => thread_id.clone(),
        "project_id" => project_id.clone(),
        "kind" => "coordinator".to_owned(),
        "owner_actor_id" => instance.person_id.clone(),
        "created_at" => created_at,
    ))?;
    // Its rules start from what the person chose for new projects; a project made earlier keeps its own.
    seed_rules(writing, instance, &project_id, open.computer)?;
    let said = |kept: &Kept| {
        fields! {
            "name" => kept.found.name.as_str(),
            "path" => kept.found.path.as_str(),
            "folder" => kept.found.folder.as_deref(),
            "remotes" => kept.remotes.clone(),
            "defaultBranch" => kept.base.as_str(),
        }
    };
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Project,
        aggregate_id: &project_id,
        revision: 1,
        kind: "project.opened",
        payload: fields! {
            "name" => name.as_str(),
            "folder" => path.as_str(),
            "repositories" => repositories.iter().map(said).collect::<Vec<_>>(),
        },
        actor_id: &open.envelope.actor_id,
        command_id: Some(&open.envelope.command_id),
    })?;
    Ok(OpenedProject {
        project_id,
        slug,
        name,
        repository: path,
        coordinator_thread_id: thread_id,
    })
}
