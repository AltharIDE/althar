//! What the runs, the setups they wait for and the person's terminals are told as what they run for goes ([`Going`]): they
//! stop with their project, and before the folders they run from do. A task that settles stops its runs alone: a terminal
//! is the person's own, and goes on for as long as its folder is there. Agents are others' to stop.

use std::collections::HashSet;

use futures_util::future::BoxFuture;

use super::Launches;
use super::terminals::Terminals;
use crate::going::{Going, NothingGoes, Quiet};

/// The runs and the terminals, as what a project's, a task's or a folder's going stops.
pub struct LaunchesGo {
    pub launches: Launches,
    pub terminals: Terminals,
}

impl Going for LaunchesGo {
    fn project_removed(&self, project_id: String, _: Vec<String>) -> BoxFuture<'static, ()> {
        let (launches, terminals) = (self.launches.clone(), self.terminals.clone());
        Box::pin(async move {
            launches.over(&project_id, None).await;
            terminals.close_all(&project_id, None).await;
        })
    }

    fn task_settled(&self, project_id: String, task_id: String, _: bool) -> BoxFuture<'static, ()> {
        let launches = self.launches.clone();
        Box::pin(async move { launches.over(&project_id, Some(&task_id)).await })
    }

    /// Nothing of these: what a task runs goes on as its agents stop.
    fn task_stopped(&self, task_id: String) -> BoxFuture<'static, ()> {
        NothingGoes.task_stopped(task_id)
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
        self.launches.using(task_id, settled_at)
    }

    fn keep_quiet(&self, task_id: String) -> BoxFuture<'static, Option<Quiet>> {
        NothingGoes.keep_quiet(task_id)
    }

    /// Without waiting for one that starts, as its removal holds the task's folders, which a start waits for with its place
    /// held: none is on its way, as `runs_from` was asked under the same hold.
    fn folders_go(&self, project_id: String, task_id: String) -> BoxFuture<'static, ()> {
        let (launches, terminals) = (self.launches.clone(), self.terminals.clone());
        Box::pin(async move {
            launches.stop_those(&project_id, Some(&task_id)).await;
            terminals.close_all(&project_id, Some(&task_id)).await;
        })
    }

    fn folders_gone(&self, task_id: String) -> BoxFuture<'static, ()> {
        let launches = self.launches.clone();
        Box::pin(async move { launches.folders_gone(Some(task_id)).await })
    }
}
