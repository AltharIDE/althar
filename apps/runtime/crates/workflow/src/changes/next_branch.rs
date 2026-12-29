//! The branch a task's next pull request goes on, after its last one merged or closed with commits after it (ADR-034;
//! `rebranch`, `nextBranch`, `pickOnto`, packages/runtime/src/workflow/changes/changePublishing.ts).
//!
//! The merged or closed branch isn't touched, here or on the host. What a move is doing is marked in the clone while it does
//! it ([`MARK`]): cut short between git's switch and the record of it, the next try puts the worktree back on the branch the
//! record has, with what was committed there since, and starts again. Nothing is left on a branch nobody knows of.

use std::path::Path;

use althar_connectors::model::ChangeState;
use althar_domain::AggregateType;
use althar_git::Target;
use althar_kit::errors::{ErrorCode, OpenRefusal};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::worktrees::checkouts::{Midway, midway_in};
use althar_rt_store::content;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::search_rows::index_task;

use super::publishing::{After, Of, Row};
use super::turns::Listening;
use crate::failed::Failed;

/// Where a move under way is marked: by the folder and the branch it moves to, the commit that branch started from.
const MARK: &str = "refs/althar/moving/";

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
    }
    .into()
}

fn lines(said: &str) -> Vec<String> {
    let lines = said.split('\n').filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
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

    /// Cherry-picks commits onto the worktree's branch, one by one, written as the person: one whose change is there already is
    /// left out. The files they conflict in, with nothing picked left half done; none once all are on it. Where git would write
    /// them as no one or a test, they are Althar's, which is said in the task's thread.
    async fn pick_onto(
        &self,
        path: &Path,
        commits: &[String],
        to: &At,
    ) -> Result<Option<Vec<String>>, Failed> {
        if commits.is_empty() {
            return Ok(None);
        }
        let git = &self.git;
        let who = git.committer_identity(path, git.environment()).await;
        if let Some(warning) = who.warning {
            let to = to.clone();
            let saying = move |writing: &Writing<'_>| {
                let content = content!(Notice;
                    "source" => "runtime",
                    "severity" => "warning",
                    "title" => warning,
                    "description" => None::<String>,
                );
                add_item(writing, &to, &content).map(|_| ())
            };
            self.ledger.write(None, saying).await?;
        }
        for commit in commits {
            let picked = git
                .outcome_with(who.env.clone(), path, ["cherry-pick", commit])
                .await;
            if picked.is_ok() {
                continue;
            }
            let unmerged = ["diff", "--name-only", "--diff-filter=U"];
            let conflicted = lines(&git.outcome(path, unmerged).await.stdout);
            let skip = ["cherry-pick", "--skip"];
            if conflicted.is_empty() && git.outcome_with(who.env.clone(), path, skip).await.is_ok()
            {
                continue;
            }
            git.outcome(path, ["cherry-pick", "--abort"]).await;
            return Ok(Some(conflicted));
        }
        Ok(None)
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

    /// Puts a worktree a move left between git's switch and its record back on the branch the record has: what was committed on
    /// the other since comes with it, and the other goes. Where that conflicts, it stays where it is, and says so. Cut short
    /// itself, it goes on from where it was. In a worktree on neither branch nothing opens: what is on the other would be left out.
    pub(super) async fn put_back(&self, of: &Of<'_>, row: &Row) -> Result<(), Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        let marked = format!("{MARK}{}/", row.folder_id);
        let args = ["for-each-ref", "--format=%(refname) %(objectname)", &marked];
        let marks = git.git(path, args).await?;
        for (mark, started) in marks.lines().filter_map(|line| line.split_once(' ')) {
            let fresh = mark.strip_prefix(&marked).unwrap_or_default();
            if fresh != row.branch && git.branch_exists(path, fresh).await {
                let on = git.current_branch(path).await;
                let other = match on.as_deref() {
                    Some(on) if on == fresh => row.branch.as_str(),
                    Some(on) if on == row.branch => fresh,
                    _ => return Err(no_change(OpenRefusal::Working, Vec::new())),
                };
                let folder = git.git(path, ["rev-parse", "--absolute-git-dir"]).await?;
                if midway_in(Path::new(&folder)) == Some(Midway::CherryPick) {
                    // The move's own takes from the other branch; any other is someone's work.
                    let from = format!("refs/heads/{other}");
                    let own = ["merge-base", "--is-ancestor", "CHERRY_PICK_HEAD", &from];
                    if !git.outcome(path, own).await.is_ok() {
                        return Err(no_change(OpenRefusal::Working, Vec::new()));
                    }
                    git.git(path, ["cherry-pick", "--abort"]).await?;
                }
                let tip = git.commit_of(path, &format!("refs/heads/{fresh}")).await?;
                // Those it picked are on the old branch, by their change; the rest were made since.
                let (both, not) = (
                    format!("refs/heads/{}...{tip}", row.branch),
                    format!("^{started}"),
                );
                let since = [
                    "rev-list",
                    "--reverse",
                    "--no-merges",
                    "--right-only",
                    "--cherry-pick",
                ];
                let since = since.into_iter().chain([both.as_str(), &not]);
                let since = lines(&git.git(path, since).await?);
                git.git(path, ["checkout", "-q", &row.branch]).await?;
                let to = At::of(of.project_id, &row.thread_id);
                if let Some(conflicted) = self.pick_onto(path, &since, &to).await? {
                    git.git(path, ["checkout", "-q", fresh]).await?;
                    return Err(no_change(OpenRefusal::Conflicts, conflicted));
                }
                git.outcome(path, ["branch", "-q", "-D", fresh]).await;
            }
            git.git(path, ["update-ref", "-d", mark]).await?;
        }
        Ok(())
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
        let mark = format!("{MARK}{}/{fresh}", row.folder_id);
        git.git(path, ["update-ref", &mark, from]).await?;
        let switched = git.git(path, ["checkout", "-q", "-b", &fresh, from]).await;
        if let Err(failed) = switched {
            // A file in its way: it is on its branch as it was.
            git.outcome(path, ["update-ref", "-d", &mark]).await;
            return Err(failed.into());
        }
        let to = At::of(of.project_id, &row.thread_id);
        let conflicted = self.pick_onto(path, &commits, &to).await?;
        // One committed as it switched would be left on the old branch alone: it goes back to it, and says the lead is at work.
        let old = format!("refs/heads/{}", row.branch);
        let moved = git.commit_of(path, &old).await.ok().as_ref() != Some(&source);
        if conflicted.is_some() || moved {
            git.git(path, ["checkout", "-q", &row.branch]).await?;
            git.outcome(path, ["branch", "-q", "-D", &fresh]).await;
            git.outcome(path, ["update-ref", "-d", &mark]).await;
            return Err(match conflicted {
                Some(files) => no_change(OpenRefusal::Conflicts, files),
                None => no_change(OpenRefusal::Working, Vec::new()),
            });
        }
        let (project, task) = (of.project_id.to_owned(), of.task_id.to_owned());
        let person = self.instance.person_id.clone();
        let folder = row.folder_id.clone();
        let payload = fields! {
            "from" => row.branch.as_str(),
            "to" => fresh.as_str(),
            "base" => base.clone(),
            "after" => last.map(|last| last.url().to_owned()),
            "commits" => after.commits.len() as i64,
        };
        let set = set!("folders"; "branch" => fresh.clone(), "base_commit" => base.clone());
        let keeping = move |writing: &Writing<'_>| {
            let revision = writing.change(&folder, &set)?;
            writing.record(&Fact {
                project_id: Some(&project),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &folder,
                revision,
                kind: "folder.branched",
                payload,
                actor_id: &person,
                command_id: None,
            })?;
            index_task(writing, &task)
        };
        self.ledger.write(None, keeping).await?;
        git.outcome(path, ["update-ref", "-d", &mark]).await;
        row.branch = fresh;
        row.base_commit = base;
        Ok(())
    }
}
