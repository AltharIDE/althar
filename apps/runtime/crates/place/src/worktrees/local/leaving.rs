//! A task that took its checkouts and was moved to a worktree before its first step began: they are the person's again.

use althar_rt_store::ActError;

use super::super::checkouts::read_checkout;
use super::moving::Stays;
use super::placing::Placed;
use super::{Local, Spot, git_failed};

impl Local {
    /// Leaves each checkout a task took, back on what it was on, for a worktree on the task's branch: what it waits for where
    /// one can't be left, as changes not committed there are the person's. Nothing of the task has run there, so files git
    /// doesn't track are the person's too, and stay.
    pub(super) async fn leaving(&self, task_id: &str) -> Result<Option<Placed>, ActError> {
        let held = self.spots(task_id).await?.into_iter().filter(Spot::holds);
        for spot in held {
            let now = read_checkout(&self.git, &spot.repository).await;
            let midway = now.map_err(git_failed)?.midway;
            let repository = spot.name.clone();
            match self.leaves_checkout(&spot, &[]).await? {
                None => {}
                Some(Stays::Changes) => return Ok(Some(Placed::Changes { repository, midway })),
                Some(Stays::Overwrites(files)) => {
                    return Ok(Some(Placed::Overwrites { repository, files }));
                }
            }
        }
        Ok(None)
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
