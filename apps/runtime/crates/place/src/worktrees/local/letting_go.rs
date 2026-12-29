//! A task's worktree let go as the task works Local instead, and what keeps it.
//!
//! The TypeScript removes it by force. A draft's is taken to be unused by its branch alone, and one a running task moves from
//! by what it held a moment before: what is there and not committed goes with it. Here git is asked what the folder holds as
//! it is to go, and one that holds anything stays where it is, on the disk and in git's list, said in the task's thread.

use std::path::Path;

use althar_git::Git;
use althar_record::json::Json;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use rusqlite::Connection;

use super::super::checkouts::listed;
use super::super::making::is_there;
use super::super::removal::remove_worktree;
use super::super::split;
use super::{Kind, Local, Said, Spot};

/// Why a worktree stays.
enum Stays {
    /// These aren't committed.
    Files(Vec<String>),
    /// Commits there that no branch, tag or remote has.
    Commits,
    /// Git couldn't say what it holds, or couldn't remove it.
    Unknown,
}

impl Stays {
    fn said(&self, spot: &Spot) -> Said {
        let at = spot.path.display();
        let why = match self {
            Self::Files(files) => {
                let have = if files.len() == 1 { "has" } else { "have" };
                format!("{} {have} uncommitted changes there", listed(files))
            }
            Self::Commits => "It has commits on no branch".to_owned(),
            Self::Unknown => "Git couldn’t remove it".to_owned(),
        };
        Said::new(
            format!("{}: its worktree stays", spot.name),
            format!("{why}. It is at {at}, for you to look through and remove."),
        )
    }
}

/// What a worktree holds that would go with its folder; none where nothing would.
async fn held_in(git: &Git, path: &Path) -> Option<Stays> {
    // Said outright, as a repository's config can have `status` leave new files and a submodule's changes out.
    let args = [
        "status",
        "--porcelain",
        "-z",
        "--no-renames",
        "--untracked-files=normal",
        "--ignore-submodules=none",
    ];
    let Ok(changed) = git.exactly(path, args).await else {
        return Some(Stays::Unknown);
    };
    let files: Vec<String> = split(&changed)
        .filter_map(|line| line.get(3..))
        .map(str::to_owned)
        .collect();
    if !files.is_empty() {
        return Some(Stays::Files(files));
    }
    // `--all` would count this worktree's own HEAD.
    let args = [
        "rev-list",
        "--max-count=1",
        "HEAD",
        "--not",
        "--glob=refs/*",
    ];
    match git.git(path, args).await {
        Ok(none) if none.is_empty() => None,
        Ok(_) => Some(Stays::Commits),
        Err(_) => Some(Stays::Unknown),
    }
}

impl Local {
    /// Removes a task's worktree where nothing in it would go with it; else, and where git won't, leaves it, and says so.
    /// What its thread is told, where it stays.
    pub(super) async fn let_go(&self, spot: &Spot) -> Option<Said> {
        if spot.kind != Kind::Worktree || !is_there(&spot.path).await {
            return None;
        }
        let stays = match held_in(&self.git, &spot.path).await {
            Some(stays) => stays,
            None => match remove_worktree(&self.git, &spot.repository, &spot.path).await {
                Ok(()) => return None,
                Err(error) => {
                    tracing::warn!(%error, folder = %spot.path.display(), "Could not remove a task’s worktree as it works Local");
                    Stays::Unknown
                }
            },
        };
        Some(stays.said(spot))
    }

    /// Refuses, before anything is done, where a worktree that is to go has a teardown to run first: running one comes with
    /// launches.
    pub(super) async fn no_teardown(&self, spots: &[&Spot]) -> Result<(), ActError> {
        for spot in spots {
            let (id, device) = (spot.id.clone(), self.instance.device_id.clone());
            let read = move |connection: &Connection| tears_down(connection, &device, &id);
            if self.read(read).await? && is_there(&spot.path).await {
                return Err(ActError::owed("a folder’s teardown"));
            }
        }
        Ok(())
    }
}

/// Whether a worktree has a teardown to run as it goes (`tearDown`, packages/runtime/src/workspace/launches/teardowns.ts):
/// one recorded for its repository, where it was set up here, and no other of the task's changes there shares its stack.
pub fn tears_down(
    connection: &Connection,
    device_id: &str,
    folder_id: &str,
) -> Result<bool, ReadError> {
    let one: Option<(String, String, String, Option<String>)> = first(
        connection,
        "SELECT w.task_id, w.binding_id, w.path, b.recorded_setup FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
        WHERE w.id = ?1 AND w.device_id = ?2 AND w.kind IS NULL AND w.made_by IS NULL
          AND (w.access = 'write' OR w.trust = 'full') AND w.setup IS NOT NULL",
        [folder_id, device_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let Some((task_id, binding_id, path, Some(recorded))) = one else {
        return Ok(false);
    };
    let recorded = Json::parse(&recorded).ok();
    let teardown = recorded
        .as_ref()
        .and_then(|recorded| recorded.get("teardown"));
    if !matches!(teardown, Some(Json::List(lines)) if !lines.is_empty()) {
        return Ok(false);
    }
    let worker: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(parameters, '$.workerId') FROM task_plans WHERE state = 'accepted' AND task_id = ?1
        ORDER BY decided_at DESC, rowid DESC LIMIT 1",
        [&task_id],
        |row| row.get(0),
    )?;
    if worker.flatten().is_some() {
        return Ok(false);
    }
    let beside: Vec<String> = rows(
        connection,
        "SELECT path FROM folders WHERE task_id = ?1 AND binding_id = ?2 AND device_id = ?3 AND id != ?4
          AND state = 'ready' AND kind IS NULL AND made_by IS NULL AND (access = 'write' OR trust = 'full') AND setup IS NOT NULL",
        [&task_id, &binding_id, device_id, folder_id],
        |row| row.get(0),
    )?;
    let own = Path::new(&path).parent();
    Ok(!beside.iter().any(|path| Path::new(path).parent() == own))
}
