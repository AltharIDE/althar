//! What a project's repositories are, as its page shows them, and more of them added
//! (packages/runtime/src/workspace/projects/projects.ts).

use std::path::Path;

use althar_domain::{ChangeTarget, RepositoryRole};
use althar_git::forks::By as SaidBy;
use althar_git::remotes::Which;
use althar_kit::errors::ProjectRefusal;
use althar_record::json::Json;
use althar_record::{Cause, Writing, fields, sql};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, ReadError};
use rusqlite::Connection;

use super::names::{free_slug, slugify};
use super::opening::{Kept, bind};
use super::reading::{Found, not_a_repository, read_folder};
use super::setup::{Recorded, recorded_of};
use super::vocabulary::{Read, vocabulary};
use super::{By, Projects, on_disk, real, refused, there};
use crate::starts_from::{Start, fork_at, start_of};

/// A repository that is a fork, as its project's page says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryFork {
    pub fork: String,
    pub upstream: String,
    /// Where the repository it was forked from is.
    pub upstream_url: String,
    pub upstream_remote: Option<String>,
    pub by: SaidBy,
    pub target: ChangeTarget,
    /// Whether pushing there was offered already, and answered.
    pub offered: bool,
}

/// A repository of a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectRepository {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub folder: Option<String>,
    pub branch: Option<String>,
    pub remote: Option<String>,
    pub role: RepositoryRole,
    pub fork: Option<RepositoryFork>,
    pub tasks: i64,
    pub setup: Option<Recorded>,
    pub default_branch: String,
    pub work_toward: Option<String>,
    /// What Work toward offers.
    pub branches: Vec<String>,
}

/// A repository's row, as it is bound.
struct Bound {
    id: String,
    name: String,
    path: Option<String>,
    folder: Option<String>,
    role: String,
    change_target: Option<String>,
    offered: bool,
    remotes: String,
    recorded_setup: Option<String>,
    base: Option<String>,
    work_toward: Option<String>,
    tasks: i64,
}

fn bound(
    connection: &Connection,
    instance: &Instance,
    project_id: &str,
) -> Result<Vec<Bound>, ReadError> {
    rows(
        connection,
        "SELECT b.id, b.display_name, l.path, b.folder, b.role, b.change_target, b.upstream_offer_at IS NOT NULL,
          b.remote_fingerprints, b.recorded_setup, b.default_base_ref, b.work_toward,
          (SELECT count(DISTINCT w.task_id) FROM folders w JOIN tasks k ON k.id = w.task_id
            WHERE w.binding_id = b.id AND k.state NOT IN ('done', 'abandoned'))
        FROM repository_bindings b
        LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
        WHERE b.project_id = ?2 AND b.detached_at IS NULL
        ORDER BY b.created_at, b.rowid",
        [&instance.device_id, project_id],
        |row| {
            Ok(Bound {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                folder: row.get(3)?,
                role: row.get(4)?,
                change_target: row.get(5)?,
                offered: row.get(6)?,
                remotes: row.get(7)?,
                recorded_setup: row.get(8)?,
                base: row.get(9)?,
                work_toward: row.get(10)?,
                tasks: row.get(11)?,
            })
        },
    )
}

/// A repository of the project's, still in it: its id, its name, and where it is here.
pub(super) struct Binding {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) path: Option<String>,
}

pub(super) fn binding_of(
    connection: &Connection,
    instance: &Instance,
    project_id: &str,
    repository_id: &str,
) -> Result<Binding, ReadError> {
    first(
        connection,
        "SELECT b.id, b.display_name, l.path FROM repository_bindings b
        LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
        WHERE b.id = ?2 AND b.project_id = ?3 AND b.detached_at IS NULL",
        [&instance.device_id, repository_id, project_id],
        |row| {
            Ok(Binding {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
            })
        },
    )?
    .ok_or_else(|| ReadError::not_found("repository", repository_id))
}

impl Projects {
    /// A project's repositories, each with what git says of its clone here.
    pub async fn repositories(
        &self,
        project_id: &str,
    ) -> Result<Vec<ProjectRepository>, ReadError> {
        let project_id = project_id.to_owned();
        let read = move |connection: &Connection, instance: &Instance| {
            there(connection, &project_id)?;
            bound(connection, instance, &project_id)
        };
        let rows = self.read(read).await?;
        let mut repositories = Vec::with_capacity(rows.len());
        for row in rows {
            repositories.push(self.repository(row).await);
        }
        Ok(repositories)
    }

    /// Where one of a project's repositories is here, by its id, or by its slug, as a task's names it.
    pub async fn root_of(&self, project_id: &str, repository: &str) -> Result<String, ReadError> {
        let (project_id, named) = (project_id.to_owned(), repository.to_owned());
        let read = move |connection: &Connection, instance: &Instance| {
            there(connection, &project_id)?;
            let path: Option<Option<String>> = first(
                connection,
                "SELECT l.path FROM repository_bindings b
                LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
                WHERE b.project_id = ?2 AND b.detached_at IS NULL AND (b.id = ?3 OR b.slug = ?3)
                ORDER BY b.created_at, b.rowid LIMIT 1",
                [&instance.device_id, &project_id, &named],
                |row| row.get(0),
            )?;
            path.flatten()
                .ok_or_else(|| ReadError::not_found("repository", named))
        };
        self.read(read).await
    }

    async fn repository(&self, row: Bound) -> ProjectRepository {
        let git = &self.git;
        let here = row.path.as_deref().map(Path::new);
        let target = row
            .change_target
            .as_deref()
            .and_then(ChangeTarget::from_word);
        // Its remotes as its clone here has them; where there is none, as it was added.
        let named = match here {
            Some(at) => git
                .named_remotes(at, Which::Fetch)
                .await
                .unwrap_or_default(),
            None => Vec::new(),
        };
        let added: Vec<String> = serde_json::from_str(&row.remotes).unwrap_or_default();
        let origin = named.iter().find(|remote| remote.name == "origin");
        let remote = match origin.or_else(|| named.first()) {
            Some(remote) => Some(remote.url.clone()),
            None if here.is_none() => added.into_iter().next(),
            None => None,
        };
        let fork = git.forks().fork_of(&named).map(|fork| RepositoryFork {
            fork: fork.fork.path.join("/"),
            upstream: fork.upstream.path.join("/"),
            upstream_url: fork.upstream.url,
            upstream_remote: fork.upstream.remote,
            by: fork.by,
            target: target.unwrap_or(ChangeTarget::Fork),
            offered: row.offered,
        });
        // What Work toward offers: the branches of the remote its tasks start from, a fork's upstream where its work goes
        // there, with that remote's default.
        let (branch, start, branches) = match here {
            Some(at) => {
                let start = start_of(git, at, row.base.as_deref(), target, None).await;
                let branches = git.remote_branches(at, &start.remote, &start.base).await;
                (git.current_branch(at).await, start, branches)
            }
            None => {
                let base = row.base.unwrap_or_else(|| "main".to_owned());
                let branches = vec![base.clone()];
                let remote = "origin".to_owned();
                (None, Start { remote, base }, branches)
            }
        };
        ProjectRepository {
            setup: recorded_of(row.recorded_setup.as_deref()),
            role: RepositoryRole::from_word(&row.role).unwrap_or(RepositoryRole::Other),
            id: row.id,
            name: row.name,
            path: row.path,
            folder: row.folder,
            tasks: row.tasks,
            work_toward: row.work_toward,
            default_branch: start.base,
            branch,
            remote,
            fork,
            branches,
        }
    }

    /// Adds to a project the repository a folder is, or is in, or those directly inside it, each whole: a folder inside
    /// one adds the repository it is in. One left out before comes back.
    pub async fn add_repositories(
        &self,
        cause: &Cause,
        project_id: &str,
        path: &str,
    ) -> Result<(), ActError> {
        let project = project_id.to_owned();
        self.read(move |connection, _| there(connection, &project))
            .await?;
        let named = path.to_owned();
        let path = on_disk(move || real(&named)).await?;
        let reading = read_folder(&self.git, &path).await?;
        if reading.repositories.is_empty() {
            return Err(not_a_repository(&path));
        }
        let whole = |found: Found| Found {
            folder: None,
            ..found
        };
        let found = self.kept(reading.repositories.into_iter().map(whole).collect());
        let found = found.await?;
        let (project_id, command_id) = (project_id.to_owned(), cause.command_id.clone());
        let add = move |writing: &Writing<'_>, instance: &Instance| {
            let by = By {
                instance,
                command_id: command_id.as_deref(),
            };
            by.add(writing, &project_id, &found)
        };
        self.write(cause, add).await
    }

    /// Adds the repository a fork came from as a remote of its clone here, `upstream` or another name where that is
    /// taken, and fetches it: the remote it is by. One there already is left as it is.
    pub async fn add_parent_remote(
        &self,
        cause: &Cause,
        project_id: &str,
        repository_id: &str,
    ) -> Result<String, ActError> {
        let (project, repository) = (project_id.to_owned(), repository_id.to_owned());
        let read = move |connection: &Connection, instance: &Instance| {
            binding_of(connection, instance, &project, &repository)
        };
        let Binding { name, path, .. } = self.read(read).await?;
        let path = path.ok_or_else(|| refused(ProjectRefusal::NotAFork))?;
        let add = self.parent_remote(cause, project_id, name, &path);
        self.parent_adds.with_lock(&path, add).await
    }

    async fn parent_remote(
        &self,
        cause: &Cause,
        project_id: &str,
        repository: String,
        path: &str,
    ) -> Result<String, ActError> {
        let at = Path::new(path);
        let remotes = self.git.named_remotes(at, Which::Fetch).await;
        let remotes = remotes.unwrap_or_default();
        let fork = self.git.forks().fork_of(&remotes);
        let upstream = fork
            .ok_or_else(|| refused(ProjectRefusal::NotAFork))?
            .upstream;
        if let Some(remote) = upstream.remote {
            return Ok(remote);
        }
        let taken: Vec<String> = remotes.into_iter().map(|remote| remote.name).collect();
        let name = if taken.iter().any(|one| one == "upstream") {
            free_slug("parent", &taken)
        } else {
            "upstream".to_owned()
        };
        self.git
            .git(at, ["remote", "add", &name, &upstream.url])
            .await?;
        // Its branches, to start tasks from; where it can't be reached now, the next fetch brings them. Its default branch
        // too, as refs/remotes/<name>/HEAD, so starting a task from it needn't ask the remote each time.
        if self.git.fetch_remote(at, &name).await {
            let head = ["remote", "set-head", &name, "--auto"];
            let _ = self.git.git(at, head).await;
        }
        let (project_id, command_id) = (project_id.to_owned(), cause.command_id.clone());
        let payload = fields! {
            "repository" => repository,
            "parentRemote" => name.as_str(),
            "url" => upstream.url,
        };
        let change = move |writing: &Writing<'_>, instance: &Instance| {
            let by = By {
                instance,
                command_id: command_id.as_deref(),
            };
            by.changed(writing, &project_id, "project.repository_changed", payload)
        };
        self.write(cause, change).await?;
        Ok(name)
    }

    /// The project's own words, for dictation.
    pub async fn words(&self, project_id: &str) -> Result<Vec<String>, ReadError> {
        let project_id = project_id.to_owned();
        let read = move |connection: &Connection, instance: &Instance| {
            let name: Option<String> = first(
                connection,
                "SELECT name FROM projects WHERE id = ?1",
                [&project_id],
                |row| row.get(0),
            )?;
            let name = name.ok_or_else(|| ReadError::not_found("project", &project_id))?;
            let repositories = rows(
                connection,
                "SELECT b.display_name, l.path, b.folder FROM repository_bindings b
                JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
                WHERE b.project_id = ?2 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
                [&instance.device_id, &project_id],
                |row| {
                    Ok(Read {
                        name: row.get(0)?,
                        path: row.get(1)?,
                        within: row.get(2)?,
                    })
                },
            )?;
            Ok((name, repositories))
        };
        let (name, repositories) = self.read(read).await?;
        Ok(vocabulary(&self.git, &name, &repositories).await)
    }

    /// Where a project's repositories are on this device, each still in it.
    pub async fn roots(&self, project_id: &str) -> Result<Vec<(String, String)>, ReadError> {
        let project_id = project_id.to_owned();
        self.read(move |connection, instance| {
            rows(
                connection,
                "SELECT b.id, l.path FROM repository_bindings b
                JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
                WHERE b.project_id = ?2 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
                [&instance.device_id, &project_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
    }
}

impl By<'_> {
    fn add(&self, writing: &Writing<'_>, project_id: &str, found: &[Kept]) -> Result<(), ActError> {
        struct Known {
            id: String,
            slug: String,
            path: Option<String>,
            left_out: bool,
        }
        let known: Vec<Known> = writing.read(|connection| {
            rows(
                connection,
                "SELECT b.id, b.slug, l.path, b.detached_at IS NOT NULL FROM repository_bindings b
                LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
                WHERE b.project_id = ?2",
                [&self.instance.device_id, project_id],
                |row| {
                    Ok(Known {
                        id: row.get(0)?,
                        slug: row.get(1)?,
                        path: row.get(2)?,
                        left_out: row.get(3)?,
                    })
                },
            )
            .map_err(ActError::from)
        })?;
        let mut slugs: Vec<String> = known.iter().map(|one| one.slug.clone()).collect();
        let mut added: Vec<Json> = Vec::new();
        for kept in found {
            let name = kept.found.name.as_str();
            // Known by its root, whatever folder in it the project was opened at.
            let there = known
                .iter()
                .find(|one| one.path.as_deref() == Some(&kept.found.path));
            match there {
                // One left out before comes back, with its role and slug, so its tasks' worktrees still name it.
                Some(one) if one.left_out => {
                    let back =
                        sql!("UPDATE repository_bindings SET detached_at = NULL WHERE id = ?1");
                    writing.run(back, [&one.id])?;
                }
                Some(_) => continue,
                None => {
                    let slug = free_slug(&slugify(name, "repository"), &slugs);
                    bind(writing, self.instance, project_id, &slug, kept)?;
                    slugs.push(slug);
                }
            }
            added.push(name.into());
        }
        if added.is_empty() {
            return Ok(());
        }
        let payload = fields! { "repositories" => added };
        self.changed(writing, project_id, "project.repositories_added", payload)
    }
}

/// Whether a clone here is a fork.
pub(super) async fn is_fork(git: &althar_git::Git, path: Option<&str>) -> bool {
    fork_at(git, path.map(Path::new)).await.is_some()
}
