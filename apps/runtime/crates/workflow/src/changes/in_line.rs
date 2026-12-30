//! What the merge line asks of a task's changes before it merges one of them (`exclusive`, `publishLeft`, `waitsForShip`,
//! packages/runtime/src/workflow/changes/changes.ts): that nothing here would be left out of it, nor its work go nowhere.

use super::Changes;
use super::merging::LeftOut;
use crate::failed::Failed;

impl Changes {
    /// Does something with nothing else under way on the task's changes.
    pub(crate) async fn alone<T>(&self, task_id: &str, work: impl Future<Output = T>) -> T {
        self.0.listening.locks.with_lock(task_id, work).await
    }

    /// Refuses a task whose work is done on a worker.
    pub(crate) async fn is_here(&self, task_id: &str) -> Result<(), Failed> {
        self.0.listening.is_here(task_id).await
    }

    /// The commits here that merging the task's pull request at `url` as it stands would leave out.
    pub(crate) async fn left_out(&self, task_id: &str, url: &str) -> Result<LeftOut, Failed> {
        let listening = &self.0.listening;
        let on = listening.current(task_id, Some(url)).await?;
        if !on.seen.is_open() {
            return Ok(LeftOut::Nothing);
        }
        listening.left_out(&on).await
    }

    /// As `left_out`, with what the last turn left held for Ship first, as its end would have, and what Althar was to send sent:
    /// `SentNow` or `Unsent` where there was any.
    pub(crate) async fn left_out_now(&self, task_id: &str, url: &str) -> Result<LeftOut, Failed> {
        let urls = [url.to_owned()];
        match self.0.listening.sent_first(task_id, &urls).await? {
            LeftOut::Nothing => self.left_out(task_id, url).await,
            left => Ok(left),
        }
    }

    /// Where the task's pull request at `url` is to go, where merging it into `target` would leave its work out of there.
    pub(crate) async fn strays(
        &self,
        on: (&str, &str),
        target: &str,
    ) -> Result<Option<String>, Failed> {
        Ok(self.0.listening.strays_from(on, target).await?)
    }
}
