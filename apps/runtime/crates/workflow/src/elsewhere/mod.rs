//! Bringing in other tools' work (packages/runtime/src/workflow/tasks/elsewhere.ts; docs/decisions/folders-and-runs.md,
//! "Bringing in other tools' work"; DEV-211, DEV-37). [`Elsewhere::look`] says what other tools left for a project's
//! repositories, and what of it came in already; [`Elsewhere::bring_in`] ([`bringing`]) brings in what the person picked:
//!
//! - **A worktree is a task in place.** Its folder stays where its tool made it, on its own branch, with what it holds, set
//!   up already, so Althar never runs a setup in it, and never removes it. Its plan is the person's lead and reviewer, held
//!   until they start it; a detached one is a quick task's, whose branch is made where its lead first writes.
//! - **A conversation is a thread's history,** at its own times. One that ran in a worktree brought in is that task's, and
//!   comes with it; any other is an aside, on Scratch, whose copy of the default branch is made only once the person writes
//!   to it.
//! - **A setup is its repository's,** as a lead's `record_setup` keeps one.

mod bringing;
mod making;
mod words;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use althar_agents::system::System;
use althar_git::Git;
use althar_kit::files::TaskRoot;
use althar_kit::machine::spawner::Spawner;
use althar_record::Ledger;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::elsewhere::conversations::Agent;
use althar_rt_place::elsewhere::look::{Found, FoundSetupItem, Ours, Repository, look_at};
use althar_rt_place::elsewhere::open::{Kept, open_elsewhere};
use althar_rt_place::elsewhere::places::Places;
use althar_rt_place::projects::Projects;
use althar_rt_place::projects::reading::read_folder;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};

pub use bringing::{BroughtIn, Missed, Picked};

use crate::changes::Changes;
use crate::plans::Plans;

/// What other tools' work is brought in with.
#[derive(Clone)]
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub git: Git,
    pub projects: Projects,
    pub plans: Plans,
    pub changes: Changes,
    pub limits: Limits,
    /// Lists this computer's processes, for whether a tool still has a conversation open.
    pub spawner: Arc<dyn Spawner>,
    pub system: System,
    /// Where the tools keep their work.
    pub places: Places,
    /// Where Althar makes its tasks' folders.
    pub worktree_root: TaskRoot,
}

/// Other tools' work, looked at and brought in.
pub struct Elsewhere {
    parts: Parts,
    reads: Reads,
}

/// What was found, each thing with what it became where it was brought in already.
#[derive(Clone, Debug, Default)]
pub struct Looked {
    pub found: Found,
    /// The task a worktree or a conversation became, by its key.
    pub tasks: HashMap<String, String>,
    /// The setups that are their repositories' own now, by their keys.
    pub current: Vec<String>,
}

/// A project whose repositories are looked in.
#[derive(Clone, Debug)]
struct Project {
    id: String,
    slug: String,
}

/// A repository of the project's here, with what it records of its setup.
#[derive(Clone, Debug)]
struct Bound {
    id: String,
    slug: String,
    name: String,
    path: String,
    base: Option<String>,
    recorded: Option<String>,
}

fn repositories_of(
    connection: &Connection,
    device_id: &str,
    project_id: &str,
) -> Result<(Project, Vec<Bound>), ReadError> {
    let project = first(
        connection,
        "SELECT id, slug FROM projects WHERE id = ?1 AND archived_at IS NULL",
        [project_id],
        |row| {
            Ok(Project {
                id: row.get(0)?,
                slug: row.get(1)?,
            })
        },
    )?;
    let project = project.ok_or_else(|| ReadError::not_found("project", project_id))?;
    let bound = rows(
        connection,
        "SELECT b.id, b.slug, b.display_name AS name, l.path, b.default_base_ref AS base, b.recorded_setup AS recorded
            FROM repository_bindings b JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
            WHERE b.project_id = ?2 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
        [device_id, project_id],
        |row| {
            Ok(Bound {
                id: row.get(0)?,
                slug: row.get(1)?,
                name: row.get(2)?,
                path: row.get(3)?,
                base: row.get(4)?,
                recorded: row.get(5)?,
            })
        },
    )?;
    Ok((project, bound))
}

fn real(path: &Path) -> String {
    let real = althar_kit::files::real_path(path);
    let real = real.unwrap_or_else(|_| path.to_owned());
    real.to_string_lossy().into_owned()
}

/// Whether what a repository records of its setup is these commands.
fn is_current(bound: &[Bound], setup: &FoundSetupItem) -> bool {
    let bound = bound.iter().find(|one| one.id == setup.binding_id);
    let recorded = bound.and_then(|bound| Json::parse(bound.recorded.as_deref()?).ok());
    let commands = recorded
        .as_ref()
        .and_then(|recorded| recorded.get("commands"));
    let found: Vec<Json> = (setup.setup.commands.iter())
        .map(|command| command.as_str().into())
        .collect();
    commands == Some(&Json::List(found))
}

impl Elsewhere {
    pub fn new(parts: Parts) -> Self {
        Self {
            reads: Reads::new(parts.ledger.store().clone()),
            parts,
        }
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.reads.run(Lane::Interactive, read).await
    }

    async fn repositories(&self, project_id: &str) -> Result<(Project, Vec<Bound>), ReadError> {
        let (device, project) = (self.parts.instance.device_id.clone(), project_id.to_owned());
        self.read(move |connection| repositories_of(connection, &device, &project))
            .await
    }

    /// What is Althar's own, never offered: its folders, whatever project they are a task's, and the sessions its agents ran.
    async fn ours(&self) -> Result<Ours, ReadError> {
        let device = self.parts.instance.device_id.clone();
        let read = self.read(move |connection| {
            let folders = "SELECT path FROM folders WHERE device_id = ?1 AND made_by IS NULL";
            let folders: Vec<String> = rows(connection, folders, [device], |row| row.get(0))?;
            let sessions = "SELECT DISTINCT external_session_id AS id FROM provider_sessions WHERE external_session_id IS NOT NULL";
            Ok((folders, rows(connection, sessions, [], |row| row.get(0))?))
        });
        let (folders, sessions) = read.await?;
        let root = self.parts.worktree_root.now();
        let ours = on_disk(move || Ours {
            root: real(&root),
            folders: folders.iter().map(|path| real(Path::new(path))).collect(),
            sessions,
        });
        ours.await
            .ok_or_else(|| ReadError::unreadable("the disk", "looking at it was cut short"))
    }

    async fn found_in(&self, bound: &[Bound]) -> Result<Found, ReadError> {
        let repositories = bound.iter().map(|one| Repository {
            binding_id: one.id.clone(),
            name: one.name.clone(),
            path: one.path.clone(),
            default_branch: one.base.clone(),
        });
        let ours = self.ours().await?;
        let Parts { git, places, .. } = &self.parts;
        look_at(git, repositories.collect(), places, &ours).await
    }

    /// What other tools left for a project's repositories on this computer, with what came in already.
    pub async fn look(&self, project_id: &str) -> Result<Looked, ReadError> {
        let (project, bound) = self.repositories(project_id).await?;
        let found = self.found_in(&bound).await?;
        let brought = self.read(move |connection| {
            let brought =
                "SELECT key, task_id FROM brought_in WHERE project_id = ?1 AND task_id IS NOT NULL";
            rows(connection, brought, [project.id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
        });
        let current = found
            .setups
            .iter()
            .filter(|setup| is_current(&bound, setup));
        Ok(Looked {
            tasks: brought.await?.into_iter().collect(),
            current: current.map(|setup| setup.key.clone()).collect(),
            found,
        })
    }

    /// The tool that still has a conversation brought into the thread's task open in another process: a send to it waits
    /// until it is closed. None where none does, or where that can't be told.
    pub async fn open_elsewhere(&self, thread_id: &str) -> Option<Agent> {
        let thread_id = thread_id.to_owned();
        let brought = self.read(move |connection| {
            let brought = "SELECT i.key FROM brought_in i JOIN threads t ON t.task_id = i.task_id
                WHERE t.id = ?1 AND i.kind = 'conversation'";
            rows(connection, brought, [thread_id], |row| {
                row.get::<_, String>(0)
            })
        });
        let brought = match brought.await {
            Ok(brought) => brought,
            Err(error) => {
                tracing::warn!(error = %error, "Could not tell whether another tool has a conversation open");
                return None;
            }
        };
        // Keyed `<agent>:<id>` (look.rs).
        let kept = |key: &String| {
            let (agent, id) = key.split_once(':')?;
            let agent = Agent::from_word(agent)?;
            let id = id.to_owned();
            Some(Kept { agent, id })
        };
        let kept: Vec<Kept> = brought.iter().filter_map(kept).collect();
        let Parts {
            spawner,
            places,
            system,
            ..
        } = &self.parts;
        open_elsewhere(&**spawner, &kept, places, *system).await
    }

    /// What other tools left for the repositories at a folder, before it is a project: the same keys as `look` gives once it is.
    pub async fn look_in(&self, path: &str) -> Result<Looked, ActError> {
        let git = &self.parts.git;
        let reading = read_folder(git, path).await?;
        let mut repositories = Vec::new();
        for found in reading.repositories {
            let at = found.path.clone();
            let real = on_disk(move || real(Path::new(&at))).await;
            repositories.push(Repository {
                binding_id: real.unwrap_or_else(|| found.path.clone()),
                default_branch: local_default(git, Path::new(&found.path)).await,
                name: found.name,
                path: found.path,
            });
        }
        let ours = self.ours().await?;
        let found = look_at(git, repositories, &self.parts.places, &ours).await?;
        Ok(Looked {
            found,
            ..Looked::default()
        })
    }
}

/// A repository's default branch as this computer knows it, without the network: origin's, else main or master.
async fn local_default(git: &Git, path: &Path) -> Option<String> {
    let head = ["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"];
    if let Ok(head) = git.git(path, head).await {
        return Some(head.get("refs/remotes/origin/".len()..)?.to_owned());
    }
    for branch in ["main", "master"] {
        let named = format!("refs/heads/{branch}");
        let there = ["rev-parse", "--verify", "--quiet", &named];
        if git.git(path, there).await.is_ok() {
            return Some(branch.to_owned());
        }
    }
    None
}
