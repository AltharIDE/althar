//! What a task's run that ends asks of its worktrees and its changes (`startOf` and `madeSince`,
//! packages/runtime/src/workflow/runs/runShipping.ts; `settleIfMerged`, changes.ts): whether a round of work made anything
//! new since it started (ADR-034), a quick task's branch where its lead first changed the repository, and a task settled
//! where all of it is merged.

use std::path::{Path, PathBuf};

use althar_record::json::Json;
use althar_rt_place::worktrees::first_write::{Writes, branch_on_first_write};
use althar_rt_store::evidence::{handed_as, handed_pictures};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::Changes;
use super::records::links_of;
use super::ship::Worktree;
use super::turns::Listening;
use crate::failed::Failed;

/// Where a worktree is now, or was as a round started.
struct Stood {
    head: String,
    /// All it holds, as a tree id; empty where git couldn't say.
    held: String,
    uncommitted: Vec<String>,
}

/// What a round's start keeps under a worktree's path.
fn kept<'a>(start: &'a Json, name: &str, path: &Path) -> Option<&'a Json> {
    start.get(name)?.get(&path.to_string_lossy())
}

impl Listening {
    async fn stood(&self, worktree: &Worktree) -> Stood {
        let path = &worktree.path;
        Stood {
            head: self.git.commit_of(path, "HEAD").await.unwrap_or_default(),
            held: self.git.tree_of(path).await.unwrap_or_default(),
            uncommitted: self.git.uncommitted_files(path).await.unwrap_or_default(),
        }
    }

    /// The files that differ between what a worktree held then and what it holds now, whether or not they had changes before;
    /// none where either isn't known.
    async fn differ(&self, path: &Path, from: &str, to: &str) -> Option<Vec<String>> {
        if from.is_empty() || to.is_empty() {
            return None;
        }
        let args = [
            "-c",
            "core.quotePath=false",
            "diff",
            "--name-only",
            from,
            to,
        ];
        let listed = self.git.git(path, args).await.ok()?;
        let files = listed.split('\n').filter(|file| !file.is_empty());
        Some(files.map(str::to_owned).collect())
    }

    async fn made_since(&self, task_id: &str, start: &Json) -> Result<bool, ReadError> {
        let worktrees = self.worktrees(task_id).await?;
        let mut now = Vec::new();
        for worktree in worktrees {
            let stands = self.stood(&worktree).await;
            now.push((worktree.path, stands));
        }
        let head = |path: &Path| match kept(start, "heads", path) {
            Some(Json::Text(head)) => Some(head.as_str()),
            _ => None,
        };
        if (now.iter()).any(|(path, stands)| head(path) != Some(stands.head.as_str())) {
            return Ok(true);
        }
        let held: Vec<&str> = now.iter().map(|(_, stands)| stands.held.as_str()).collect();
        let digest = start.text_of("digest").unwrap_or_default();
        if held.join(" ") == digest {
            return Ok(false);
        }
        let task = task_id.to_owned();
        let pictures = (self.read(move |connection| handed_pictures(connection, &task))).await?;
        // Where the start kept no trees, as a round a quick task is made a change in, the files changed that weren't then.
        let then: Vec<&str> = digest.split(' ').collect();
        let same_folders = then.len() == held.len();
        for (index, (path, stands)) in now.iter().enumerate() {
            let from = then.get(index).copied().unwrap_or_default();
            if from == stands.held && !from.is_empty() {
                continue;
            }
            let differ = match same_folders {
                true => self.differ(path, from, &stands.held).await,
                false => None,
            };
            let files = differ.unwrap_or_else(|| {
                let already = match kept(start, "uncommitted", path) {
                    Some(Json::List(files)) => files.as_slice(),
                    _ => &[],
                };
                let already = |file: &str| {
                    let mut already = already.iter();
                    already.any(|one| matches!(one, Json::Text(one) if one == file))
                };
                let files = stands.uncommitted.iter();
                files.filter(|file| !already(file)).cloned().collect()
            });
            if files.iter().any(|file| !handed_as(&pictures, path, file)) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Changes {
    /// Whether a task's lead made anything new since its last run of work was over ([`Listening::rested`]).
    pub(crate) async fn made_since_rest(&self, task_id: &str) -> Result<bool, ReadError> {
        self.0.listening.made_since_rest(task_id).await
    }

    /// Whether anything was committed in any of the task's repositories since a round started.
    pub(crate) async fn committed_since(
        &self,
        task_id: &str,
        start: &Json,
    ) -> Result<bool, ReadError> {
        let listening = &self.0.listening;
        for worktree in listening.worktrees(task_id).await? {
            let path = &worktree.path;
            let head = listening.git.commit_of(path, "HEAD").await;
            let was = Json::from(head.unwrap_or_default());
            if kept(start, "heads", path) != Some(&was) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether a round made new work since it started: new commits in any of the task's repositories, or changes left
    /// uncommitted that weren't there then and aren't evidence the lead handed.
    pub(crate) async fn made_since(&self, task_id: &str, start: &Json) -> Result<bool, ReadError> {
        self.0.listening.made_since(task_id, start).await
    }

    /// Settles a task with pull requests as done where every repository of it is merged and no commit is left after them, as a
    /// merge seen on its host does. One with none stays as it is: the person settles it.
    pub(crate) async fn settles_if_merged(&self, task_id: &str) {
        let settling = async {
            let (listening, task) = (&self.0.listening, task_id.to_owned());
            let linked = listening.read(move |connection| links_of(connection, &task));
            match linked.await?.is_empty() {
                true => Ok(()),
                false => listening.settle_if_done(task_id).await,
            }
        };
        if let Err(error) = self.alone(task_id, settling).await {
            tracing::warn!(%error, "Could not settle a task after its round");
        }
    }

    /// Where a task's lead's turn ends, or its session goes, a quick task whose lead changed the repository gets its branch,
    /// one thing at a time with publishing the task. Nothing for any other thread, or a task with its branch already.
    pub(crate) async fn first_written(&self, thread_id: &str) {
        let looking = async {
            let (listening, thread) = (&self.0.listening, thread_id.to_owned());
            let open = listening.read(move |connection| {
                let open = "SELECT t.task_id FROM threads t WHERE t.id = ?1 AND t.kind = 'task'
                    AND EXISTS (SELECT 1 FROM folders w WHERE w.task_id = t.task_id AND w.access = 'write' AND w.branched_at IS NULL)";
                first(connection, open, [&thread], |row| row.get::<_, String>(0))
            });
            let Some(task_id) = open.await? else {
                return Ok::<_, Failed>(());
            };
            self.branches_now(&task_id, &[]).await?;
            Ok(())
        };
        if let Err(error) = looking.await {
            tracing::warn!(%error, "Could not look for a plain task’s first change");
        }
    }

    /// A quick task whose lead changed the repository gets its branch now, but for the pictures it hands as evidence: the
    /// branches made, none where it changed nothing or has its own.
    pub(crate) async fn branches_now(
        &self,
        task_id: &str,
        handed: &[(PathBuf, String)],
    ) -> Result<Vec<String>, ActError> {
        let listening = &self.0.listening;
        let writes = Writes {
            task_id,
            handed,
            made: false,
        };
        let (git, ledger) = (&listening.git, &listening.ledger);
        let branched = branch_on_first_write(git, ledger, &listening.instance, &writes);
        Box::pin(self.alone(task_id, branched)).await
    }

    /// A task made a change gets its branch now, whether or not its lead changed anything: the branches made.
    pub(crate) async fn branches_change(&self, task_id: &str) -> Result<Vec<String>, ActError> {
        let listening = &self.0.listening;
        let writes = Writes {
            task_id,
            handed: &[],
            made: true,
        };
        let (git, ledger) = (&listening.git, &listening.ledger);
        let branched = branch_on_first_write(git, ledger, &listening.instance, &writes);
        Box::pin(self.alone(task_id, branched)).await
    }

    /// Stops what a settled task left running, its agents once their turns end.
    pub(crate) async fn settled(&self, project_id: String, task_id: String) {
        let going = self.0.listening.going.clone();
        going.task_settled(project_id, task_id, false).await;
    }
}
