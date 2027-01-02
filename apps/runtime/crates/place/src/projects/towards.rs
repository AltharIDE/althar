//! A task pointed at another branch to work toward, before its first step starts (`setToward`,
//! packages/runtime/src/workspace/projects/towards.ts; ADR-093). Its folders say so at once; a worktree made with its draft
//! moves to the new start as that step begins.

use althar_domain::AggregateType;
use althar_git::Git;
use althar_kit::errors::ErrorCode;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use crate::starts_from::start_of;
use crate::worktrees::local::Spot;
use crate::worktrees::making::{Binding, has_branch, toward_in};

/// A folder, and the branch it is to work toward: none for its repository's default branch.
#[derive(Clone, Debug)]
pub struct Pointed {
    folder: Spot,
    toward: Option<String>,
}

/// Where each of a task's folders would work toward `asked`, or its default branch with none, asked of git before anything is
/// written: each repository must have the branch on the remote its work starts from.
pub async fn pointed_at(
    git: &Git,
    folders: Vec<Spot>,
    asked: Option<&str>,
) -> Result<Vec<Pointed>, ActError> {
    let mut pointed = Vec::new();
    for folder in folders {
        let binding = Binding {
            repository: &folder.repository,
            base: folder.base.as_deref(),
            change_target: folder.change_target,
        };
        let toward = toward_in(git, &binding, asked).await;
        pointed.push(Pointed { folder, toward });
    }
    for Pointed { folder, toward } in &pointed {
        let Some(branch) = toward else { continue };
        if folder.toward.as_ref() == Some(branch) {
            continue;
        }
        let (at, base) = (&folder.repository, folder.base.as_deref());
        let start = start_of(git, at, base, folder.change_target, Some(branch)).await;
        if !has_branch(git, at, branch, &start.remote, true).await {
            let (repository, branch) = (folder.name.clone(), branch.clone());
            return Err(ErrorCode::BranchNotFound { repository, branch }.into());
        }
    }
    Ok(pointed)
}

/// An id of its own for an ask to work toward another branch: a random one, as `randomUUID` makes them.
pub fn ask_id(writing: &Writing<'_>) -> Result<String, ActError> {
    let id = "SELECT lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' || substr(hex(randomblob(2)), 2) || '-a'
      || substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6)))";
    writing.read(|connection| {
        let made = first(connection, id, [], |row| row.get(0))?;
        made.ok_or_else(|| ReadError::unreadable("an id", "none was made").into())
    })
}

/// Points the folders there. An ask still waiting to be moved to is a folder about to move: this word takes its place in the
/// same order, as a later ask of its own, even where it names what the task works toward now, so the waiting one can never
/// move it after. Any other is pointed at once.
pub fn set_toward(
    writing: &Writing<'_>,
    system_id: &str,
    pointed: &[Pointed],
) -> Result<(), ActError> {
    for Pointed { folder, toward } in pointed {
        let waiting: bool = writing.read(|connection| {
            let waits = "SELECT toward_asked_id IS NOT NULL FROM folders WHERE id = ?1";
            first(connection, waits, [&folder.id], |row| row.get(0))?
                .ok_or_else(|| ReadError::not_found("folder", &folder.id))
                .map_err(ActError::from)
        })?;
        let ask = waiting.then(|| ask_id(writing)).transpose()?;
        if ask.is_none() && *toward == folder.toward {
            continue;
        }
        let (columns, kind) = match &ask {
            None => {
                let columns = set!("folders"; "toward" => toward.clone());
                (columns, "folder.toward_set")
            }
            Some(ask) => {
                let named = toward.as_ref().map(|branch| format!("refs/heads/{branch}"));
                let columns = set!("folders";
                    "toward_asked" => named.unwrap_or_default(),
                    "toward_asked_id" => ask.clone(),
                );
                (columns, "folder.toward_asked")
            }
        };
        let revision = writing.change(&folder.id, &columns)?;
        writing.record(&Fact {
            project_id: Some(&folder.project_id),
            aggregate_type: AggregateType::Folder,
            aggregate_id: &folder.id,
            revision,
            kind,
            payload: fields! { "toward" => toward.clone(), "ask" if ask },
            actor_id: system_id,
            command_id: None,
        })?;
    }
    Ok(())
}
