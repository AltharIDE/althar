//! The task's branch brought to a pull request's head, with the task's own commits on top: picked off to the side first, so a
//! conflict, or a stop, leaves the folder and its branch as they were.

use althar_kit::errors::AttachRefusedWhy as Why;
use althar_rt_place::connections::git_target;
use althar_rt_place::worktrees::checkouts::{KEEPING_IGNORED, overwritten_by};
use althar_rt_store::items::At;

use super::super::aside::Made;
use super::super::turns::Listening;
use super::finding::{Pull, host_said};
use super::own::Own;
use super::{Because, Row, Task, named, refused};
use crate::failed::Failed;

/// Where the folder's branch was before it started from a pull request's head, by its name: so what it was on is never lost.
const BEFORE: &str = "refs/althar/before-attach/";

/// The folder's branch on the pull request's head.
pub(super) struct Started {
    /// Whether it was started again from there now.
    pub again: bool,
    /// Where its change starts, and whether that isn't what the record has.
    pub base: Option<String>,
    pub rebased: bool,
    /// How many commits of the task's own are on top.
    pub kept: u64,
}

pub(super) enum Stands {
    On(Started),
    /// Not based on the head: the person says whether it starts there, with this many commits of the task's own on top.
    Asks {
        own: u64,
    },
}

impl Listening {
    /// Puts the folder's branch on the pull request's head where it isn't, as the person says so with `start`.
    pub(super) async fn starts_there(
        &self,
        task: &Task,
        pull: &Pull,
        start: bool,
    ) -> Result<Stands, Failed> {
        let (git, row, tip) = (&self.git, &pull.row, pull.tip.as_str());
        let path = row.path.as_path();
        // One with a branch of its own is on it: what is on another is that one's, whatever the head is behind of.
        if row.branched {
            self.on_its_branch(path, &row.branch).await?;
        }
        let mut again = false;
        if !git.on_head(path, tip).await {
            let own = self.own_beside_pull(pull).await?;
            if !start {
                let own = own.commits.len() as u64;
                return Ok(Stands::Asks { own });
            }
            self.started_from(task, pull, &own).await?;
            again = true;
        } else if !row.branched && !self.is_on_its_own(row).await? {
            self.isn_t_taken(pull).await?;
            git.git(path, ["checkout", "-q", "-b", &row.branch]).await?;
        }
        // Where its change starts: where what it started from meets the head. So too where a stop kept that from the record.
        let mut base = row.base_commit.clone();
        let behind = match &base {
            Some(base) => git.on_head(path, base).await,
            None => !again,
        };
        if again || !behind {
            let from = base.as_deref().unwrap_or(tip);
            let met = git.outcome(path, ["merge-base", from, tip]).await;
            base = Some(match met.code {
                0 => met.stdout.trim().to_owned(),
                _ => tip.to_owned(),
            });
        }
        let kept = git.commits_ahead(path, tip, "HEAD").await.unwrap_or(0);
        Ok(Stands::On(Started {
            again,
            rebased: again || !behind,
            base,
            kept,
        }))
    }

    async fn own_beside_pull(&self, pull: &Pull) -> Result<Own, Failed> {
        let (now, repository) = (&pull.now, &pull.repository);
        let into = git_target(pull.host.push_target(repository).await.map_err(host_said)?);
        let own = self.own_beside(&pull.row, &pull.tip, (&into, &now.target));
        own.await?.ok_or_else(|| {
            let because = Because {
                branch: Some(now.target.clone()),
                path: Some(repository.path.join("/")),
                ..named(&pull.name())
            };
            refused(Why::Unfetched, because)
        })
    }

    /// Whether a folder the record has no branch of yet is on the one it is to have, as a stop before its record leaves it.
    async fn is_on_its_own(&self, row: &Row) -> Result<bool, Failed> {
        Ok(self.branch_in(&row.path).await?.as_ref() == Some(&row.branch))
    }

    /// A folder with no branch yet gets the task's; one of that name left from before isn't taken over, nor moved.
    async fn isn_t_taken(&self, pull: &Pull) -> Result<(), Failed> {
        let row = &pull.row;
        let at = format!("refs/heads/{}", row.branch);
        let there = ["rev-parse", "--verify", "--quiet", &at];
        if !self.git.outcome(&row.path, there).await.is_ok() {
            return Ok(());
        }
        let because = Because {
            branch: Some(row.branch.clone()),
            ..named(&pull.name())
        };
        Err(refused(Why::BranchTaken, because))
    }

    /// Starts the folder's branch from the pull request's head, with the task's own commits on top.
    async fn started_from(&self, task: &Task, pull: &Pull, own: &Own) -> Result<(), Failed> {
        let (git, row, name) = (&self.git, &pull.row, pull.name());
        let path = row.path.as_path();
        if !row.branched && !self.is_on_its_own(row).await? {
            self.isn_t_taken(pull).await?;
        }
        let thread = task.thread_id.as_str();
        if self.lead.running(thread) || self.going.at_turn(thread) {
            return Err(refused(Why::LeadWorking, named(&name)));
        }
        let before = git.commit_of(path, "HEAD").await?;
        self.has_all_committed(row, &name).await?;
        let conflicts = |files| {
            let because = Because {
                files: Some(files),
                ..named(&name)
            };
            refused(Why::Conflicts, because)
        };
        // What a merge settled by hand would be left behind without a word.
        if let Some(files) = own.settled(git, path).await? {
            return Err(conflicts(files));
        }
        let made = match &own.commits[..] {
            [] => pull.tip.clone(),
            own => {
                let to = At::of(&task.project_id, &task.thread_id);
                let who = self.committer_in(path, &to).await?;
                let picking = self.picked_aside((&row.folder_id, path), &pull.tip, own, &who);
                match picking.await? {
                    Made::At(made) => made,
                    Made::Conflicts(files) => return Err(conflicts(files)),
                }
            }
        };
        // What was committed, or changed, as they were picked would be on neither.
        if git.commit_of(path, "HEAD").await? != before || self.going.at_turn(thread) {
            return Err(refused(Why::LeadWorking, named(&name)));
        }
        self.has_all_committed(row, &name).await?;
        self.keep_before(row, &before).await?;
        // A file git ignores here that the head has is the person's, such as an .env, and nothing else has it.
        let there = ["checkout", "-q", KEEPING_IGNORED, "-B", &row.branch, &made];
        if let Err(failed) = git.git(path, there).await {
            let files = overwritten_by(&failed);
            if files.is_empty() {
                return Err(failed.into());
            }
            return Err(uncommitted(files, &name));
        }
        Ok(())
    }

    /// Keeps where the folder's branch was, by its name: beside what an earlier start kept.
    async fn keep_before(&self, row: &Row, before: &str) -> Result<(), Failed> {
        let path = row.path.as_path();
        let mut n = 1;
        loop {
            let at = match n {
                1 => format!("{BEFORE}{}", row.branch),
                n => format!("{BEFORE}{}-{n}", row.branch),
            };
            let kept = ["rev-parse", "--verify", "--quiet", &at];
            let kept = self.git.outcome(path, kept).await;
            if !kept.is_ok() || kept.stdout.trim() == before {
                self.git.git(path, ["update-ref", &at, before]).await?;
                return Ok(());
            }
            n += 1;
        }
    }

    async fn has_all_committed(&self, row: &Row, name: &str) -> Result<(), Failed> {
        let left = self.local.left_in(&row.folder_id, &row.path).await?;
        if left.is_empty() {
            return Ok(());
        }
        Err(uncommitted(left, name))
    }
}

/// Its worktree has what no commit has, by its files, which starting over would lose.
fn uncommitted(files: Vec<String>, name: &str) -> Failed {
    let because = Because {
        files: Some(files),
        ..named(name)
    };
    refused(Why::Uncommitted, because)
}
