//! A helper's copy of its own (ADR-087, task 6): its change's worktree as it stands, untracked files included, committed as a
//! snapshot and checked out apart, under `<project>/.helpers/<task>/<helper>/<repository>`; and what one that writes changed
//! there, kept on `refs/althar/helpers/<task>/<helper>`, never pushed, for its lead to bring in.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use althar_git::GitFailed;
use althar_record::sql;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::{Helper, Helpers};

/// A copy made.
pub(super) struct Copied {
    pub path: String,
    pub commit: String,
}

/// What a helper that writes kept: its new commits, up to `head`, from `from` on.
pub(super) struct Kept {
    pub ref_name: String,
    pub head: String,
    pub from: String,
}

/// Where a helper keeps its work, as its row says.
struct Keeps {
    copy: String,
    snapshot: String,
    kept_ref: Option<String>,
}

impl Helpers {
    pub(super) async fn copy_for(&self, worktree: &Path, id: &str) -> Result<Copied, GitFailed> {
        let git = &self.parts().git;
        let tree = git.tree_of(worktree).await?;
        let head = git.git(worktree, ["rev-parse", "HEAD"]).await?;
        let parents = [head.as_str()];
        let commit = git.commit_tree(worktree, &tree, &parents, "What a helper starts from");
        let commit = commit.await?;
        let task = worktree.parent().unwrap_or(worktree);
        let path = task
            .parent()
            .unwrap_or(task)
            .join(".helpers")
            .join(task.file_name().unwrap_or_default())
            .join(id)
            .join(worktree.file_name().unwrap_or_default());
        let add = ["worktree", "add", "--detach"].map(OsStr::new);
        let at = [path.as_os_str(), OsStr::new(&commit)];
        git.git(worktree, add.into_iter().chain(at)).await?;
        Ok(Copied {
            path: path.to_string_lossy().into_owned(),
            commit,
        })
    }

    /// Removes a helper's copy, where it had one: what it changed there that wasn't kept goes with it.
    pub(super) async fn drop_copy(&self, id: &str) -> Result<(), ReadError> {
        let id = id.to_owned();
        let copy = self.read(move |connection| {
            let copy = "SELECT h.copy_path, w.path FROM helpers h LEFT JOIN folders w ON w.id = h.folder_id
                WHERE h.id = ?1 AND h.copy_path IS NOT NULL";
            first(connection, copy, [id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
        });
        let Some((copy, worktree)) = copy.await? else {
            return Ok(());
        };
        let from = PathBuf::from(worktree.as_deref().unwrap_or(&copy));
        let remove = ["worktree", "remove", "--force", copy.as_str()];
        // What of it git left, or never knew, goes below all the same.
        let _ = self.parts().git.git(&from, remove).await;
        let gone = on_disk(move || {
            let folder = Path::new(&copy).parent();
            folder.is_none_or(|folder| !folder.exists() || std::fs::remove_dir_all(folder).is_ok())
        });
        if gone.await != Some(true) {
            tracing::warn!("Could not remove a helper's copy whole");
        }
        Ok(())
    }

    /// A writing helper's work, kept: what it changed in its copy committed on its snapshot. None where it changed nothing.
    pub(super) async fn keep_work(&self, helper: &Helper) -> Option<Kept> {
        match self.keeps(helper).await {
            Ok(kept) => kept,
            Err(error) => {
                tracing::warn!(%error, "Could not keep what a helper wrote");
                None
            }
        }
    }

    async fn keeps(&self, helper: &Helper) -> Result<Option<Kept>, ActError> {
        let id = helper.id.clone();
        let keeps = self.read(move |connection| {
            let keeps = "SELECT copy_path, snapshot, kept_ref FROM helpers
                WHERE id = ?1 AND copy_path IS NOT NULL AND snapshot IS NOT NULL AND writes = 1";
            first(connection, keeps, [id], |row| {
                Ok(Keeps {
                    copy: row.get(0)?,
                    snapshot: row.get(1)?,
                    kept_ref: row.get(2)?,
                })
            })
        });
        let Some(keeps) = keeps.await? else {
            return Ok(None);
        };
        let (git, copy) = (&self.parts().git, Path::new(&keeps.copy));
        // Asked more after it kept work, what is new is what came after that.
        let from = match &keeps.kept_ref {
            None => keeps.snapshot,
            Some(kept) => git.git(copy, ["rev-parse", kept]).await?,
        };
        git.git(copy, ["add", "-A"]).await?;
        if !git.git(copy, ["status", "--porcelain"]).await?.is_empty() {
            let said = format!("Helper “{}”", helper.name);
            let by = [
                "-c",
                "user.name=Althar",
                "-c",
                "user.email=althar@localhost",
            ];
            let commit = ["commit", "-q", "-m", said.as_str()];
            git.git(copy, by.into_iter().chain(commit)).await?;
        }
        let head = git.git(copy, ["rev-parse", "HEAD"]).await?;
        if head == from {
            return Ok(None);
        }
        let ref_name = format!("refs/althar/helpers/{}/{}", helper.task_id, helper.id);
        git.git(copy, ["update-ref", &ref_name, &head]).await?;
        let (kept, id) = (ref_name.clone(), helper.id.clone());
        self.write(move |writing| {
            let keep = sql!("UPDATE helpers SET kept_ref = ?2 WHERE id = ?1");
            writing.run(keep, (&id, &kept))?;
            Ok(())
        })
        .await?;
        Ok(Some(Kept {
            ref_name,
            head,
            from,
        }))
    }
}
