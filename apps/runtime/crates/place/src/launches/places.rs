//! What a project runs and where, as the record and the disk say it (`placesOf`, `keptOf`, `runOfKept`,
//! packages/runtime/src/workspace/launches/launches.ts), and why it can't be run as asked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use althar_domain::ChangeTarget;
use althar_kit::errors::{ErrorCode, LaunchRefusedWhy};
use althar_kit::js;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use althar_rules::reach::RunCommand;
use althar_rules::system::{Machine, Platform};
use rusqlite::Connection;

use super::run_process::{KeptFor, ready_first, run_of};

/// One of the project's repositories with a copy on this computer.
#[derive(Clone, Debug)]
pub(super) struct Binding {
    pub id: String,
    pub slug: String,
    pub name: String,
    /// Its default branch, where its work goes, and the branch it works toward: where a run with no task starts, as its
    /// tasks do.
    pub default_base: Option<String>,
    pub change_target: Option<ChangeTarget>,
    pub work_toward: Option<String>,
    /// The folder in it the project is about.
    pub within: Option<String>,
    /// Its folder on this computer.
    pub repository: PathBuf,
    pub run_command: Option<String>,
    pub run_setup: Option<String>,
}

impl Binding {
    /// Where it runs from a root of it.
    pub fn within(&self, root: &Path) -> PathBuf {
        match &self.within {
            Some(within) => root.join(within),
            None => root.to_owned(),
        }
    }

    /// The branch a copy of it is of, where nothing else says: the one it works toward, else its default.
    pub fn base(&self) -> &str {
        let named = self.work_toward.as_deref().or(self.default_base.as_deref());
        named.unwrap_or("main")
    }
}

/// A repository a run can be in, with the root it runs from now.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub binding: Binding,
    pub root: PathBuf,
}

/// One of the project's runnables as kept: no command is its repository's own way.
#[derive(Clone, Debug)]
pub(super) struct Kept {
    pub id: String,
    pub binding_id: String,
    pub name: Option<String>,
    pub command: Option<String>,
}

/// A project as a run reads it.
#[derive(Clone, Debug)]
pub(super) struct Project {
    /// The name its folder goes by under Althar's worktrees; its id where it isn't there any more.
    pub slug: String,
    pub places: Vec<Place>,
    /// What it runs, in its order.
    pub kept: Vec<Kept>,
}

/// What a refusal names, for its words.
#[derive(Default)]
pub(super) struct Facts {
    pub repository: Option<String>,
    pub repositories: Option<Vec<String>>,
    pub task: Option<bool>,
    pub runnable: Option<String>,
    pub on: Option<String>,
    pub port: Option<i64>,
    /// The worker it is of, as the person calls it.
    pub worker: Option<String>,
}

fn code(why: LaunchRefusedWhy, facts: Facts) -> ErrorCode {
    ErrorCode::LaunchRefused {
        why,
        repository: facts.repository,
        repositories: facts.repositories,
        task: facts.task,
        runnable: facts.runnable,
        worker: facts.worker,
        on: facts.on,
        port: facts.port,
    }
}

/// Refused by its code, in its words.
pub(super) fn refused(why: LaunchRefusedWhy) -> ActError {
    refused_with(why, Facts::default())
}

/// Refused by its code, with what its words name.
pub(super) fn refused_with(why: LaunchRefusedWhy, facts: Facts) -> ActError {
    code(why, facts).into()
}

/// Refused in words only this workspace has: what names its computer, or what a fetch said.
pub(super) fn refused_saying(why: LaunchRefusedWhy, words: String) -> ActError {
    ActError::Said {
        code: Box::new(code(why, Facts::default())),
        words,
    }
}

/// The names of the repositories runs can be in.
pub(super) fn names_of(places: &[Place]) -> Vec<String> {
    places.iter().map(|one| one.binding.name.clone()).collect()
}

pub(super) fn bindings(
    connection: &Connection,
    device_id: &str,
    project_id: &str,
) -> Result<Vec<Binding>, ReadError> {
    rows(
        connection,
        "SELECT b.id, b.slug, b.display_name, b.default_base_ref, b.change_target, b.work_toward, b.folder, l.path,
            b.run_command, b.run_setup
        FROM repository_bindings b
        JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
        WHERE b.project_id = ?2 AND b.detached_at IS NULL
        ORDER BY b.created_at, b.rowid",
        (device_id, project_id),
        |row| {
            let target: Option<String> = row.get(4)?;
            Ok(Binding {
                id: row.get(0)?,
                slug: row.get(1)?,
                name: row.get(2)?,
                default_base: row.get(3)?,
                change_target: target.as_deref().and_then(ChangeTarget::from_word),
                work_toward: row.get(5)?,
                within: row.get(6)?,
                repository: row.get::<_, String>(7)?.into(),
                run_command: row.get(8)?,
                run_setup: row.get(9)?,
            })
        },
    )
}

/// Where each repository runs for a task: its worktree, or the folder in it the project is about; never a copy it only
/// reads, as a review's.
fn worktrees(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<HashMap<String, PathBuf>, ReadError> {
    let found = rows(
        connection,
        "SELECT binding_id, path FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'write'",
        (task_id, device_id),
        |row| Ok((row.get(0)?, PathBuf::from(row.get::<_, String>(1)?))),
    )?;
    Ok(found.into_iter().collect())
}

/// The project as a run reads it: its repositories here, each with the root it runs from now, for the task or on its own,
/// and what is kept to run.
pub(super) fn project(
    connection: &Connection,
    device_id: &str,
    project_id: &str,
    task_id: Option<&str>,
) -> Result<Project, ReadError> {
    let mut worktrees = match task_id {
        Some(task_id) => Some(worktrees(connection, device_id, task_id)?),
        None => None,
    };
    let bound = bindings(connection, device_id, project_id)?;
    let here = bound.into_iter().filter_map(|binding| {
        let root = match &mut worktrees {
            Some(worktrees) => worktrees.remove(&binding.id)?,
            None => binding.repository.clone(),
        };
        Some(Place { binding, root })
    });
    let kept = rows(
        connection,
        "SELECT id, binding_id, name, command FROM runnables WHERE project_id = ?1 AND dropped_at IS NULL
        ORDER BY position, created_at, rowid",
        [project_id],
        |row| {
            Ok(Kept {
                id: row.get(0)?,
                binding_id: row.get(1)?,
                name: row.get(2)?,
                command: row.get(3)?,
            })
        },
    )?;
    let slug = "SELECT slug FROM projects WHERE id = ?1";
    let slug: Option<String> = first(connection, slug, [project_id], |row| row.get(0))?;
    Ok(Project {
        slug: slug.unwrap_or_else(|| project_id.to_owned()),
        places: here.collect(),
        kept,
    })
}

impl Project {
    /// Its repositories a run can be in, the one named alone where one is; refused where none here has that name.
    pub fn named(&self, named: Option<&str>, in_task: bool) -> Result<Vec<Place>, ActError> {
        let Some(named) = named else {
            return Ok(self.places.clone());
        };
        let wanted = js::trim(named).to_lowercase();
        let is_it =
            |one: &&Place| one.binding.name.to_lowercase() == wanted || one.binding.slug == wanted;
        let found: Vec<Place> = self.places.iter().filter(is_it).cloned().collect();
        if found.is_empty() {
            let facts = Facts {
                repository: Some(named.to_owned()),
                repositories: Some(names_of(&self.places)),
                task: in_task.then_some(true),
                ..Facts::default()
            };
            return Err(refused_with(LaunchRefusedWhy::NoRepositoryNamed, facts));
        }
        Ok(found)
    }

    /// The runnable asked for, where one is; refused where the project keeps none of that id any more.
    pub fn asked(&self, id: Option<&str>) -> Result<Option<&Kept>, ActError> {
        let Some(id) = id else {
            return Ok(None);
        };
        let found = self.kept.iter().find(|one| one.id == id);
        found
            .map(Some)
            .ok_or_else(|| refused(LaunchRefusedWhy::RunnableGone))
    }
}

/// How a runnable runs from a root: its repository's own way, or its command after its repository's setup; none where its
/// own way can't be told. It waits on the disk.
pub(super) fn run_of_kept(
    kept: &Kept,
    binding: &Binding,
    root: &Path,
    on: Platform,
) -> Option<RunCommand> {
    // Its files are read here, for the system it runs on.
    let machine = Machine {
        platform: on,
        ..Machine::local()
    };
    let folder = binding.within(root);
    let (folder, root) = (folder.to_string_lossy(), root.to_string_lossy());
    let setup = binding.run_setup.as_deref();
    match &kept.command {
        Some(command) => Some(ready_first(command, setup, &folder, &root, &machine)),
        None => {
            let kept = KeptFor {
                command: binding.run_command.as_deref(),
                setup,
            };
            run_of(kept, &folder, &root, &machine)
        }
    }
}
