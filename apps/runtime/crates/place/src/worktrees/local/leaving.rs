//! A task that took its checkouts and was moved to a worktree before its first step began: they are the person's again; and one
//! given back while its task goes on, as a move out of it was cut short, never taken for the task's still.

use althar_record::{Writing, fields, set};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use rusqlite::Connection;

use super::super::checkouts::read_checkout;
use super::moving::Stays;
use super::placing::Placed;
use super::{Kept, Local, Spot, git_failed};

/// When a checkout went back, as its task's thread is told, where a move out of it was cut short.
const AS_IT_MOVED: &str = "when it moved";

/// Whether a task's lead had a turn, of this run or before it.
fn worked(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let turn = "SELECT 1 FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
      WHERE t.task_id = ?1 AND t.kind = 'task' AND d.delivered_at IS NOT NULL LIMIT 1";
    Ok(first(connection, turn, [task_id], |_| Ok(()))?.is_some())
}

impl Local {
    /// Leaves each checkout a task took, back on what it was on, for a worktree on the task's branch: what it waits for where
    /// one can't be left, as changes not committed there are the person's. Where nothing of the task has run there, files git
    /// doesn't track are the person's too, and stay; what its lead made in an earlier turn goes with it.
    pub(super) async fn leaving(&self, task_id: &str) -> Result<Option<Placed>, ActError> {
        let task = task_id.to_owned();
        let worked = self
            .read(move |connection| worked(connection, &task))
            .await?;
        self.carries_on(self.spots(task_id).await?).await?;
        let held = self.spots(task_id).await?.into_iter().filter(Spot::holds);
        for spot in held {
            let now = read_checkout(&self.git, &spot.repository).await;
            let now = now.map_err(git_failed)?;
            let midway = now.midway;
            let repository = spot.name.clone();
            let its = worked && now.branch.as_ref() == Some(&spot.branch) && now.is_clean();
            let made = match its {
                true => self.made_here(&spot.id, &spot.repository).await?,
                false => Vec::new(),
            };
            if !made.is_empty() {
                self.commit_made(&spot, &made).await?;
            }
            match self.leaves_checkout(&spot, &made, None).await? {
                None => {}
                Some(Stays::Changes) => return Ok(Some(Placed::Changes { repository, midway })),
                Some(Stays::Overwrites(files)) => {
                    return Ok(Some(Placed::Overwrites { repository, files }));
                }
            }
        }
        Ok(None)
    }

    /// A checkout given back while its task goes on: still on the task's branch, it is the task's again; else a worktree on it.
    /// Whether that. `when` says when it went back, where that wasn't as it moved.
    pub(super) async fn resettled(&self, spot: &Spot, when: &str) -> Result<bool, ActError> {
        if !self.is_on_branch(spot).await {
            let when = spot.moving_to.map_or(when, |_| AS_IT_MOVED);
            self.onto_branch(spot, when).await?;
            return Ok(true);
        }
        let branch = spot.branch.clone();
        let kept = move |_: &Writing<'_>| {
            Ok(Kept {
                set: set!("folders"; "returned_at" => None::<String>, "moving_to" => None::<String>),
                fact: "folder.taken",
                payload: Some(fields! { "branch" => branch, "broughtBack" => true }),
            })
        };
        self.keep(spot, kept, None).await?;
        Ok(false)
    }

    /// Whether a folder's checkout is on the task's branch now.
    async fn is_on_branch(&self, spot: &Spot) -> bool {
        self.git.current_branch(&spot.repository).await.as_ref() == Some(&spot.branch)
    }

    /// The checkouts among these given back as a move out of them was cut short: each the task's again, or a worktree.
    pub(super) async fn carries_on(&self, spots: Vec<Spot>) -> Result<(), ActError> {
        for spot in spots.iter().filter(|spot| spot.gave_back()) {
            self.resettled(spot, AS_IT_MOVED).await?;
        }
        Ok(())
    }

    /// A checkout a task took, looked at before its first step starts in it: it is the task's only while it is on the task's
    /// branch. One given back, as a move out of it that was cut short did, or that the person switched, is taken again as any
    /// other, its branch made anew where nothing is on it; with work on it, the task carries on in a worktree on that branch.
    pub(super) async fn held_still(&self, spot: &Spot) -> Result<(), ActError> {
        if self.is_on_branch(spot).await {
            if spot.returned {
                self.resettled(spot, AS_IT_MOVED).await?;
            }
            return Ok(());
        }
        let git = &self.git;
        let tip = git.commit_of(&spot.repository, &spot.branch).await.ok();
        if tip.is_some() && tip != spot.base_commit {
            return self.onto_branch(spot, AS_IT_MOVED).await;
        }
        if tip.is_some() {
            let args = ["branch", "-D", &spot.branch];
            let _ = git.git(&spot.repository, args).await;
        }
        let kept = move |_: &Writing<'_>| {
            Ok(Kept {
                set: set!("folders";
                    "state" => "preparing".to_owned(), "returns_to" => None::<String>, "returned_at" => None::<String>,
                    "moving_to" => None::<String>, "setup" => None::<String>
                ),
                fact: "folder.planned",
                payload: Some(fields! { "worksIn" => "checkout" }),
            })
        };
        self.keep(spot, kept, None).await
    }

    /// The checkouts a task took and no longer wants, given back as its plan changes, while its first step still waits
    /// (`waits`, read once they are held, as the step may begin meanwhile): one that can't be yet is looked at again, and as
    /// it starts.
    pub async fn leave_checkouts(
        &self,
        task_id: &str,
        waits: impl Future<Output = Result<bool, ActError>> + Send,
    ) -> Result<(), ActError> {
        let spots = self.spots(task_id).await?;
        let leaving = async {
            if waits.await? {
                self.leaving(task_id).await?;
            }
            Ok(())
        };
        self.locking_for(task_id, &spots, leaving).await
    }
}
