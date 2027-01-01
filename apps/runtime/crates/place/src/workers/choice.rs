//! What can start where a task is assigned (`workerChoiceFor`, packages/runtime/src/workspace/workers/workerOpening.ts): its worker as
//! it is now, by whose word a lead goes to an agent and a model there, and nowhere else.

use std::sync::Arc;

use althar_rt_store::{Lane, ReadError, Reads};
use althar_rt_workers::enrolled::{Listed, WorkersHere};
use althar_rt_workers::placement::refusal;

use super::opening::worker_of;
use crate::agents::accounts::limits::Choice;
use crate::worktrees::on_disk;

/// A task's worker as it is now, for what can start there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerChoice {
    worker_id: String,
    /// As the project lists it; none where it isn't connected to it.
    listed: Option<Listed>,
}

impl WorkerChoice {
    /// Whether it is connected to the project now. One that isn't is waited for, and what it has is looked at when it is back.
    pub fn is_connected(&self) -> bool {
        self.listed.is_some()
    }

    /// Why an agent can't start there on a model, as a person reads it; none where it can.
    pub fn refuses(&self, choice: Choice<'_>) -> Option<String> {
        let Choice { agent_id, model } = choice;
        refusal(self.listed.as_ref(), &self.worker_id, agent_id, model)
    }

    /// Whether an agent can start there on a model.
    pub fn accepts(&self, choice: Choice<'_>) -> bool {
        self.refuses(choice).is_none()
    }
}

/// Where tasks' agents can start, by their workers. Cloning it shares it.
#[derive(Clone)]
pub struct Choices {
    pub reads: Reads,
    pub workers: Arc<dyn WorkersHere>,
}

impl Choices {
    /// What can start where a task works; none where it works on the workspace.
    pub async fn of(
        &self,
        project_id: &str,
        task_id: &str,
    ) -> Result<Option<WorkerChoice>, ReadError> {
        let task = task_id.to_owned();
        let read = move |connection: &rusqlite::Connection| worker_of(connection, &task);
        Ok(match self.reads.run(Lane::Interactive, read).await? {
            Some(worker_id) => Some(self.at(project_id, worker_id).await),
            None => None,
        })
    }

    /// What can start on a worker of a project's.
    pub async fn at(&self, project_id: &str, worker_id: String) -> WorkerChoice {
        let (workers, project, id) = (
            self.workers.clone(),
            project_id.to_owned(),
            worker_id.clone(),
        );
        let listed = on_disk(move || {
            let mut listed = workers.list(&project).into_iter();
            listed.find(|one| one.live.worker_id == id)
        });
        WorkerChoice {
            worker_id,
            listed: listed.await.unwrap_or_default(),
        }
    }
}
