//! The branch a task's next pull request goes on, after its last one merged or closed with commits after it (ADR-034;
//! `rebranch`, `nextBranch`, `pickOnto`, packages/runtime/src/workflow/changes/changePublishing.ts).
//!
//! The merged or closed branch isn't touched, here or on the host. What a move is doing is marked in the clone while it does
//! it (`branch_moves.rs`): cut short between git's switch and the record of it, it is taken up, and nothing is left on a
//! branch nobody knows of.

use std::path::Path;

use althar_connectors::model::ChangeState;
use althar_git::Target;
use althar_kit::errors::{ErrorCode, OpenRefusal};
use althar_rt_store::items::At;
use althar_rt_store::reads::first;

use super::branch_moves::{Move, Moving, When, lines};
use super::publishing::{After, Of, Row};
use super::turns::Listening;
use crate::failed::Failed;

/// How many files a refusal names.
const NAMED: usize = 5;

/// Files named in a sentence, the first few.
fn files_word(files: &[String]) -> String {
    match files.len().checked_sub(NAMED) {
        None | Some(0) => files.join(", "),
        Some(more) => format!("{} and {more} more", files[..NAMED].join(", ")),
    }
}

/// Why no pull request opens, with the files it is for.
pub(super) fn no_change(why: OpenRefusal, files: Vec<String>) -> Failed {
    ErrorCode::NoChangeToOpen {
        why,
        files: (!files.is_empty()).then(|| files_word(&files)),
        paths: (!files.is_empty()).then_some(files),
        branch: None,
        on: None,
    }
    .into()
}

/// Where a repository's next pull request goes: its branch, and what it goes into.
pub(super) struct Onto<'a> {
    /// Where the branch goes: the fork, for a pull request from one.
    pub push: &'a Target,
    /// Where the pull request opens, whose default branch it starts from: the repository a fork came from, for one into it.
    pub base: &'a Target,
    pub target: &'a str,
}

impl Listening {
    /// The name a repository's next pull request's branch takes: the task's first branch's, with `-2` (`-3` and on), the first
    /// free here and on the host. A host that doesn't answer names none: its branch of that name may be another's.
    async fn next_branch(&self, row: &Row, push: &Target) -> Result<String, Failed> {
        let folder = row.folder_id.clone();
        let read = self.read(move |connection| {
            first(
                connection,
                "SELECT (SELECT branch FROM repository_changes WHERE folder_id = ?1 ORDER BY created_at, rowid LIMIT 1) AS branch,
                  (SELECT count(DISTINCT branch) FROM repository_changes WHERE folder_id = ?1) AS n",
                [folder],
                |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, i64>(1)?)),
            )
        });
        let (branch, count) = read.await?.unwrap_or_default();
        let named = branch.unwrap_or_else(|| row.branch.clone());
        let mut n = (count + 1).max(2);
        loop {
            let candidate = format!("{named}-{n}");
            if !self.git.branch_exists(&row.path, &candidate).await
                && (self
                    .git
                    .asked_remote_tip(&row.path, push, &candidate)
                    .await?)
                    .is_none()
            {
                return Ok(candidate);
            }
            n += 1;
        }
    }

    /// Commits of a branch, oldest first, merges left out.
    async fn commits_after(
        &self,
        path: &Path,
        after: &str,
        tip: &str,
    ) -> Result<Vec<String>, Failed> {
        let range = format!("{after}..{tip}");
        let args = ["rev-list", "--reverse", "--no-merges", &range];
        Ok(lines(&self.git.git(path, args).await?))
    }

    /// Moves a repository's worktree onto a new branch for its next pull request. After a merge, the branch starts from the
    /// default branch as the host has it now, and takes the commits after the merged head, cherry-picked, merges left out; where
    /// the lead brought that default branch in already, it is the task's branch as it is. After a pull request closed unmerged,
    /// nothing of it is in, so it is the task's branch as it is. What the lead changed and didn't commit would go with neither, so
    /// it refuses; and where the commits conflict with the default branch, the worktree goes back to its branch, and it says which
    /// files. Where the person left out commits after it, the new branch never has them: it starts from the default branch after
    /// a merge, else from that pull request's head, and takes only the commits after where they left them out, cherry-picked.
    pub(super) async fn rebranch(
        &self,
        of: &Of<'_>,
        row: &mut Row,
        after: &After,
        onto: Onto<'_>,
    ) -> Result<(), Failed> {
        let moved = self.move_onto_next(of, row, after, onto).await;
        if moved.is_err() {
            // One left marked is taken up again at the next try, or as Althar next starts.
            let _ = self.take_up(&row.folder_id, When::Now).await;
        }
        moved
    }

    async fn move_onto_next(
        &self,
        of: &Of<'_>,
        row: &mut Row,
        after: &After,
        onto: Onto<'_>,
    ) -> Result<(), Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        let left_out = after.head != after.shipped;
        let last = after.change.as_ref();
        // Its first pull request takes the branch as it is, unless the person left out commits on it.
        if last.is_none() && !left_out {
            return Ok(());
        }
        // Made for it already, by a try that didn't open it, the branch is the one.
        if after.moved && !left_out {
            return Ok(());
        }
        let changed = ["-c", "core.quotePath=false", "diff", "--name-only", "HEAD"];
        let changed = lines(&git.git(path, changed).await?);
        if !changed.is_empty() {
            return Err(no_change(OpenRefusal::Uncommitted, changed));
        }
        let fresh = self.next_branch(row, onto.push).await?;
        let mut base = row.base_commit.clone();
        // Where the new branch starts, the commits after `head` cherry-picked onto it; none where it is the task's branch as it is.
        let mut start = left_out.then(|| after.shipped.clone());
        if last.is_some_and(|last| last.state() == ChangeState::Merged) {
            // The default branch as its host has it now, with what merged: as last seen here, it may not have that yet. Where it
            // can't be fetched, git's own words say why.
            let into = format!("refs/althar/base/{}", onto.target);
            let tip = git
                .fetched_into(path, onto.base, onto.target, &into)
                .await?;
            let has_it = git.on_head(path, &tip).await;
            start = (left_out || !has_it).then(|| tip.clone());
            base = Some(tip);
        }
        let source = git.commit_of(path, "HEAD").await?;
        let commits = match &start {
            Some(_) => self.commits_after(path, &after.head, &source).await?,
            None => Vec::new(),
        };
        let from = start.as_ref().unwrap_or(&source);
        let moving = Moving {
            project_id: of.project_id.to_owned(),
            task_id: of.task_id.to_owned(),
            thread_id: row.thread_id.clone(),
            folder_id: row.folder_id.clone(),
            path: row.path.clone(),
            branch: row.branch.clone(),
        };
        let to = Move {
            started: from.clone(),
            after: start.as_ref().map_or(&source, |_| &after.head).clone(),
            base,
            follows: last.map(|last| last.url().to_owned()),
            commits: after.commits.len() as i64,
        };
        self.mark_move(&moving, &fresh, &source, &to).await?;
        git.git(path, ["checkout", "-q", "-b", &fresh, from])
            .await?;
        if !commits.is_empty() {
            let at = At::of(of.project_id, &row.thread_id);
            let who = self.committer_in(path, &at).await?;
            // The new branch goes as the move is taken up, with nothing on it but what was picked.
            if let Some(files) = self.pick_onto(path, &commits, &who).await? {
                return Err(no_change(OpenRefusal::Conflicts, files));
            }
        }
        // One committed as it switched would be left on the old branch alone: it goes back to it, and says the lead is at work.
        let old = format!("refs/heads/{}", row.branch);
        if git.commit_of(path, &old).await.ok().as_ref() != Some(&source) {
            return Err(no_change(OpenRefusal::Working, Vec::new()));
        }
        self.record_moved(&moving, &fresh, &to).await?;
        self.unmark_move(&moving, &fresh).await;
        row.branch = fresh;
        row.base_commit = to.base;
        Ok(())
    }
}
