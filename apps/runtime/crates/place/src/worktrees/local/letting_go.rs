//! A task's worktree let go as the task works Local instead, and what keeps it.
//!
//! A draft's is taken to be unused by its branch alone, and one a running task moves from by what it held a moment before. So
//! git is asked what the folder holds as it is to go, and one that holds anything stays where it is, on the disk and in git's
//! list, said in the task's thread.

use althar_git::Git;
use althar_record::{StoreError, WriteError};
use althar_rt_store::ActError;

use super::super::checkouts::listed;
use super::super::making::is_there;
use super::super::removal::remove_worktree;
use super::super::split;
use super::{Kind, Local, Said, Spot};
use crate::setups::Torn;

/// Why a worktree stays.
enum Stays {
    /// These aren't committed.
    Files(Vec<String>),
    /// Commits there that no branch, tag or remote has.
    Commits,
    /// Commits in a submodule of it that no remote has.
    Submodules,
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
            Self::Submodules => "A submodule in it has commits pushed nowhere".to_owned(),
            Self::Unknown => "Git couldn’t remove it".to_owned(),
        };
        Said::new(
            format!("{}: its worktree stays", spot.name),
            format!("{why}. It is at {at}, for you to look through and remove."),
        )
    }
}

/// What a worktree holds that would go with its folder; none where nothing would.
async fn held_in(git: &Git, spot: &Spot) -> Option<Stays> {
    let path = &spot.path;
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
    let mut files: Vec<String> = split(&changed)
        .filter_map(|line| line.get(3..))
        .map(str::to_owned)
        .collect();
    if files.is_empty() {
        // And what a submodule's own config, or its not being checked out, keeps git from saying.
        match git.uncommitted_whole(path).await {
            Ok(whole) => files = whole,
            Err(_) => return Some(Stays::Unknown),
        }
    }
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
        Ok(none) if none.is_empty() => {}
        Ok(_) => return Some(Stays::Commits),
        Err(_) => return Some(Stays::Unknown),
    }
    // A worktree keeps its submodules' repositories for itself.
    let from = spot.base_commit.as_deref();
    match git.commits_in_submodules(path, from).await {
        Ok(0) => None,
        Ok(_) => Some(Stays::Submodules),
        Err(_) => Some(Stays::Unknown),
    }
}

impl Local {
    /// Undoes what a worktree's setup started outside it, in it, before it goes: whether there was anything to. Fails where
    /// Althar stops meanwhile, so nothing goes, and the next launch carries on from there.
    pub(super) async fn tear_down(&self, spot: &Spot) -> Result<bool, ActError> {
        let Some(teardown) = self.setups.teardown_of(&spot.id).await else {
            return Ok(false);
        };
        match self.setups.run_teardown(&teardown).await {
            Torn::Down => Ok(true),
            Torn::Cut => Err(WriteError::from(StoreError::Closed).into()),
        }
    }

    /// Removes a task's worktree where nothing in it would go with it; else, and where git won't, leaves it, and says so.
    /// What its thread is told, where it stays.
    pub(super) async fn let_go(&self, spot: &Spot) -> Option<Said> {
        if spot.kind != Kind::Worktree || !is_there(&spot.path).await {
            return None;
        }
        let stays = match held_in(&self.git, spot).await {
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
}
