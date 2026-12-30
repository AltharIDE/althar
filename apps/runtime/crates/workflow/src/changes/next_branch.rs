//! The branch a task's next pull request goes on, after its last one merged or closed with commits after it (ADR-034;
//! `rebranch`, `nextBranch`, `pickOnto`, packages/runtime/src/workflow/changes/changePublishing.ts).
//!
//! The merged or closed branch isn't touched, here or on the host, nor the folder until the new one is there
//! (`branch_moves.rs`).

use std::path::Path;

use althar_connectors::model::ChangeState;
use althar_git::Target;
use althar_kit::errors::{ErrorCode, OpenRefusal};
use althar_rt_store::items::At;
use althar_rt_store::reads::first;

use super::aside::{Made, brought_in, lines, settled_by_hand};
use super::branch_moves::{Move, Moving, Shipped, Stepped};
use super::publishing::{After, Of, Row};
use super::turns::Listening;
use crate::failed::Failed;

/// How many files a refusal names.
const NAMED: usize = 5;

/// Files named in a sentence, the first few.
pub(super) fn files_word(files: &[String]) -> String {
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

    /// Commits of a branch, oldest first, merges left out, and what `start` has already: a merge of an older default branch
    /// brings some.
    async fn commits_after(
        &self,
        path: &Path,
        (after, tip): (&str, &str),
        start: &str,
    ) -> Result<Vec<String>, Failed> {
        let (range, not) = (format!("{after}..{tip}"), format!("^{start}"));
        let args = ["rev-list", "--reverse", "--no-merges", &range, &not];
        Ok(lines(&self.git.git(path, args).await?))
    }

    /// Moves a repository's worktree onto a new branch for its next pull request. After a merge, the branch starts from the
    /// default branch as the host has it now, and takes the commits after the merged head, cherry-picked, merges left out; where
    /// the lead merged that default branch in since, with what merged, it is the task's branch as it is. After a pull request
    /// closed unmerged, nothing of it is in, so it is the task's branch as it is. What the lead changed and didn't commit would
    /// go with neither, so it refuses; and where the commits conflict with the default branch, or a merge left out settled
    /// something by hand, the worktree stays as it is, and it says which files. Where the person left out commits after it, the
    /// new branch never has them: it starts from the default branch after a merge, else from that pull request's head, and takes
    /// only the commits after where they left them out, cherry-picked.
    pub(super) async fn rebranch(
        &self,
        of: &Of<'_>,
        row: &mut Row,
        after: &After,
        onto: Onto<'_>,
    ) -> Result<(), Failed> {
        let (git, path, source) = (&self.git, row.path.as_path(), row.head.as_str());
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
            let brought = match left_out {
                true => None,
                false => brought_in(git, path, (source, &tip), &after.shipped).await,
            };
            start = brought.is_none().then(|| tip.clone());
            base = Some(brought.unwrap_or(tip));
        }
        let (accepted, made) = match &start {
            Some(start) => self.made_on(of, row, after, start).await?,
            None => (row.accepted.clone(), source.to_owned()),
        };
        let ship = (of.shipping).and(accepted.clone()).map(|head| Shipped {
            run: of.run_id.to_owned(),
            head,
        });
        let step = of.up_to.zip(accepted.clone());
        let step = step.map(|(up_to, head)| Stepped {
            attempt: up_to.attempt.to_owned(),
            head,
        });
        let moving = Moving {
            project_id: of.project_id.to_owned(),
            task_id: of.task_id.to_owned(),
            folder_id: row.folder_id.clone(),
            path: row.path.clone(),
            branch: row.branch.clone(),
        };
        let to = Move {
            source: source.to_owned(),
            made,
            base,
            follows: last.map(|last| last.url().to_owned()),
            commits: after.commits.len() as i64,
            ship,
            step,
        };
        self.move_onto(&moving, &fresh, &to).await?;
        row.branch = fresh;
        row.base_commit = to.base;
        row.head = to.made;
        row.accepted = accepted;
        Ok(())
    }

    /// A branch's commits after its last pull request made again on `start`, off to the side: the last of them, and, for a Ship,
    /// the one its accepted commit became, those committed since going on after it.
    async fn made_on(
        &self,
        of: &Of<'_>,
        row: &Row,
        after: &After,
        start: &str,
    ) -> Result<(Option<String>, String), Failed> {
        let (path, source) = (row.path.as_path(), row.head.as_str());
        // What a merge left out settled by hand would be left behind without a word: the lead merges the default branch in first.
        let (range, not) = (format!("{}..{source}", after.head), format!("^{start}"));
        if let Some(files) = settled_by_hand(&self.git, path, &[&range, &not]).await? {
            return Err(no_change(OpenRefusal::Conflicts, files));
        }
        let first = self.commits_after(path, (&after.head, row.end()), start);
        let mut parts = vec![first.await?];
        if let Some(accepted) = &row.accepted {
            let since = self.commits_after(path, (accepted, source), start);
            parts.push(since.await?);
        }
        let saying = At::of(of.project_id, &row.thread_id);
        let who = match parts.iter().all(Vec::is_empty) {
            true => Default::default(),
            false => self.committer_in(path, &saying).await?,
        };
        let (mut at, mut ends) = (start.to_owned(), Vec::new());
        for commits in parts {
            if !commits.is_empty() {
                let folder = (row.folder_id.as_str(), path);
                at = match self.picked_aside(folder, &at, &commits, &who).await? {
                    Made::At(made) => made,
                    Made::Conflicts(files) => {
                        return Err(no_change(OpenRefusal::Conflicts, files));
                    }
                };
            }
            ends.push(at.clone());
        }
        let accepted = row.accepted.is_some().then(|| ends[0].clone());
        Ok((accepted, at))
    }
}
