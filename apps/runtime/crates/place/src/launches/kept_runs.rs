//! The runs a task's lead kept, once its worktrees are cleaned up (`dropCleanedUp`,
//! packages/runtime/src/workspace/launches/launches.ts): each ran what was on the task's branch, so it goes with it, unless
//! every file it names is on the default branch, as when its config merged: then it still runs, and is the project's.

use std::collections::HashMap;
use std::path::Path;

use althar_record::{Writing, fields, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use rusqlite::Connection;

use super::files_named::files_named;
use super::places::{Binding, bindings};
use super::{Launches, on_disk};
use crate::runnables;
use crate::starts_from::start_of;

/// What becomes of one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// Every file it names is on its repository's default branch, as fetched or here, or what it needs can't be told for
    /// sure.
    Keep,
    /// It names none, or one its branch, read, doesn't have.
    Drop,
    /// Its repository, its branch or a folder it runs in can't be read here now (on another device, missing, or git
    /// failing): it is looked at again as Althar next starts.
    Later,
}

/// One a task kept, whose worktrees went.
struct Left {
    id: String,
    project_id: String,
    binding_id: String,
    name: Option<String>,
    command: String,
    task_id: String,
    revision: i64,
}

/// A task's that had a worktree, every one cleaned up now, on any device; a review's copy is no worktree of its.
const CLEANED_UP: &str = "SELECT r.id, r.project_id, r.binding_id, r.name, r.command, r.task_id, r.revision
    FROM runnables r
    WHERE r.dropped_at IS NULL AND r.task_id IS NOT NULL AND r.command IS NOT NULL
      AND (?1 IS NULL OR r.task_id = ?1) AND (?2 IS NULL OR r.id = ?2)
      AND coalesce((SELECT a.kind FROM actors a WHERE a.id = r.kept_by_actor_id), '') <> 'person'
      AND EXISTS (SELECT 1 FROM folders w WHERE w.task_id = r.task_id AND w.access = 'write' AND w.reviewing IS NULL)
      AND NOT EXISTS (SELECT 1 FROM folders w
        WHERE w.task_id = r.task_id AND w.access = 'write' AND w.reviewing IS NULL AND w.state <> 'cleaned')
    ORDER BY r.project_id, r.position";

fn left_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Left> {
    Ok(Left {
        id: row.get(0)?,
        project_id: row.get(1)?,
        binding_id: row.get(2)?,
        name: row.get(3)?,
        command: row.get(4)?,
        task_id: row.get(5)?,
        revision: row.get(6)?,
    })
}

impl Launches {
    /// Drops what the task's lead kept to run, now its worktrees went, or, with no task, every such task's. What fails is
    /// logged, and looked at again as Althar next starts.
    pub(super) async fn folders_gone(&self, task_id: Option<String>) {
        if let Err(error) = self.drop_cleaned_up(task_id).await {
            tracing::warn!(%error, "Could not drop what finished tasks kept to run");
        }
    }

    /// Drops what a task's lead kept to run from its worktrees, or every such task's, once they went; one that still runs as
    /// kept on the default branch becomes the project's.
    async fn drop_cleaned_up(&self, task_id: Option<String>) -> Result<(), ActError> {
        let parts = &self.0.parts;
        let device_id = parts.instance.device_id.clone();
        let read = move |connection: &Connection| {
            let gone = rows(connection, CLEANED_UP, (task_id, None::<String>), left_of)?;
            let mut all: HashMap<String, Vec<Binding>> = HashMap::new();
            for one in &gone {
                if !all.contains_key(&one.project_id) {
                    let of = bindings(connection, &device_id, &one.project_id)?;
                    all.insert(one.project_id.clone(), of);
                }
            }
            Ok::<_, ReadError>((gone, all))
        };
        let (gone, all) = parts.reads.run(Lane::Background, read).await?;
        for run in gone {
            let of = all.get(&run.project_id).into_iter().flatten();
            let binding = of.into_iter().find(|one| one.id == run.binding_id);
            let fate = self.fate_of(binding, &run.command).await?;
            if fate == Fate::Later {
                continue;
            }
            let system_id = parts.instance.system_id.clone();
            let write = move |writing: &Writing<'_>| settled(writing, &run, fate, &system_id);
            parts.ledger.write(None, write).await?;
        }
        Ok(())
    }

    async fn fate_of(&self, binding: Option<&Binding>, command: &str) -> Result<Fate, ActError> {
        let within = binding.and_then(|binding| binding.within.as_deref());
        let Some(named) = files_named(command, within) else {
            return Ok(Fate::Keep);
        };
        // A folder outside the repository it runs in: there, what it needs there can't be told; not here, it may be another
        // device's, so it waits for one that has it.
        if !named.outside.is_empty() {
            let there = move || {
                named
                    .outside
                    .iter()
                    .all(|folder| Path::new(folder).exists())
            };
            return Ok(if on_disk(there).await? {
                Fate::Keep
            } else {
                Fate::Later
            });
        }
        if named.files.is_empty() {
            return Ok(Fate::Drop);
        }
        let Some(binding) = binding else {
            return Ok(Fate::Later);
        };
        let repository = binding.repository.clone();
        if !on_disk(move || repository.exists()).await? {
            return Ok(Fate::Later);
        }
        let git = &self.0.parts.git;
        let base = binding.default_base.as_deref();
        let start = start_of(git, &binding.repository, base, binding.change_target, None).await;
        let mut refs = Vec::new();
        for named in [
            format!("refs/remotes/{}/{}", start.remote, start.base),
            format!("refs/heads/{}", start.base),
        ] {
            let commit = format!("{named}^{{commit}}");
            let asked = ["rev-parse", "--verify", "--quiet", &commit];
            if git.git(&binding.repository, asked).await.is_ok() {
                refs.push(named);
            }
        }
        if refs.is_empty() {
            return Ok(Fate::Later);
        }
        // Its branch read, a file it lists nothing for isn't there; where git can't list it, it can't be told yet.
        for named_ref in &refs {
            let mut holds = true;
            for file in &named.files {
                let listing = ["--literal-pathspecs", "ls-tree", "-z", "--name-only"];
                let of = ["--full-tree", named_ref, "--", file];
                let listed = git.git(&binding.repository, listing.into_iter().chain(of));
                match listed.await {
                    Err(_) => return Ok(Fate::Later),
                    Ok(listed) if listed.is_empty() => {
                        holds = false;
                        break;
                    }
                    Ok(_) => {}
                }
            }
            if holds {
                return Ok(Fate::Keep);
            }
        }
        Ok(Fate::Drop)
    }
}

/// Only as it was read, and still its task's to drop: changed meanwhile, as by the person, or dropped by another sweep, it is
/// left, and nothing is said.
fn settled(writing: &Writing<'_>, run: &Left, fate: Fate, system_id: &str) -> Result<(), ActError> {
    let still = writing.read::<_, ActError>(|connection| {
        let asked = (Some(&run.task_id), Some(&run.id));
        Ok(first(connection, CLEANED_UP, asked, left_of)?)
    })?;
    if still.is_none_or(|now| now.revision != run.revision) {
        return Ok(());
    }
    if fate == Fate::Keep {
        // It runs as kept on the default branch, or can't be told not to: the project's now, not the task's.
        writing.change(&run.id, &set!("runnables"; "task_id" => None::<String>))?;
        return Ok(());
    }
    let dropped = set!("runnables";
        "dropped_at" => writing.timestamp()?,
        "dropped_by_actor_id" => system_id.to_owned(),
    );
    writing.change(&run.id, &dropped)?;
    let payload = fields! {
        "id" => run.id.as_str(),
        "name" => run.name.clone(),
        "command" => run.command.as_str(),
        "task" => run.task_id.as_str(),
        "why" => "worktree_cleaned",
    };
    runnables::record(
        writing,
        &run.project_id,
        system_id,
        "project.runnable_dropped",
        payload,
    )
}
