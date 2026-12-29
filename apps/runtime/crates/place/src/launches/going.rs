//! What the runs are told as what they run for goes ([`Going`]): they stop with their project and their task, and before the
//! folders they run from do. Agents and terminals aren't started here yet, so nothing of theirs is stopped.

use std::collections::HashSet;

use althar_rt_store::Lane;
use futures_util::future::BoxFuture;

use super::Launches;
use crate::going::{Going, NothingGoes, Quiet, agents_on_record};

/// The runs, as what a project's, a task's or a folder's going stops.
pub struct LaunchesGo(pub Launches);

impl Going for LaunchesGo {
    fn project_removed(&self, project_id: String, _: Vec<String>) -> BoxFuture<'static, ()> {
        let launches = self.0.clone();
        Box::pin(async move { launches.stop_all(&project_id, None).await })
    }

    fn task_settled(&self, project_id: String, task_id: String, _: bool) -> BoxFuture<'static, ()> {
        let launches = self.0.clone();
        Box::pin(async move { launches.stop_all(&project_id, Some(&task_id)).await })
    }

    fn at_work(&self) -> HashSet<String> {
        NothingGoes.at_work()
    }

    fn at_turn(&self, thread_id: &str) -> bool {
        NothingGoes.at_turn(thread_id)
    }

    fn moved(&self, thread_id: String) -> BoxFuture<'static, ()> {
        NothingGoes.moved(thread_id)
    }

    fn runs_from(&self, task_id: &str, settled_at: &str) -> bool {
        self.0.using(task_id, settled_at)
    }

    fn keep_quiet(&self, task_id: String) -> BoxFuture<'static, Option<Quiet>> {
        let reads = self.0.0.parts.reads.clone();
        Box::pin(async move {
            // No agent is stopped here, so one on record is taken to be at work, and so is one that can't be told.
            match reads.run(Lane::Background, agents_on_record).await {
                Ok(tasks) if !tasks.contains(&task_id) => NothingGoes.keep_quiet(task_id).await,
                Ok(_) => None,
                Err(error) => {
                    tracing::warn!(error = %error, "Could not read whether an agent is at work");
                    None
                }
            }
        })
    }

    /// Without waiting for one that starts, as its removal holds the task's folders, which a start waits for with its place
    /// held: none is on its way, as `runs_from` was asked under the same hold.
    fn folders_go(&self, project_id: String, task_id: String) -> BoxFuture<'static, ()> {
        let launches = self.0.clone();
        Box::pin(async move { launches.stop_those(&project_id, Some(&task_id)).await })
    }

    fn folders_gone(&self, task_id: String) -> BoxFuture<'static, ()> {
        NothingGoes.folders_gone(task_id)
    }
}
