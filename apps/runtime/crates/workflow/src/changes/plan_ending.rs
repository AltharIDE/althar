//! A plan's own ending: what its run committed published as the plan says, by the run's `publish` step (`publishForStep`,
//! packages/runtime/src/workflow/runs/runs.ts). What the step keeps of it, and what its thread shows, is the run's to write.

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::plan_parameters::TaskEnd;
use althar_rt_store::reads::first;

use super::cut_short;
use super::open_change::{opened_of, summary_of};
use super::publishing::{Did, Of, Published};
use super::turns::Listening;
use crate::failed::Failed;

/// Whose ending it is: a run of the task, at its attempt to publish.
#[derive(Clone, Debug)]
pub struct Ending {
    pub run_id: String,
    pub attempt_id: String,
    pub end: TaskEnd,
}

/// What came of it.
#[derive(Clone, Debug)]
pub struct Ended {
    /// In words, as its thread says it.
    pub summary: String,
    /// The pull request it opened, for the thread to show: the first of several.
    pub change: Option<Json>,
    /// What it did in each repository, as the step keeps it.
    pub published: Json,
}

pub(super) fn published_json(published: &[Published]) -> Json {
    let one = |one: &Published| {
        let kind = match &one.did {
            Did::Opened(_) => "opened",
            Did::Pushed(_) => "pushed",
            Did::Nothing => "nothing",
            Did::Branch => "branch",
            Did::Kept(_) => "kept",
        };
        let change = match &one.did {
            Did::Opened(opened) => Some(opened.shown()),
            _ => None,
        };
        let branch = match &one.did {
            Did::Pushed(branch) => Some(branch.clone()),
            _ => None,
        };
        let attached = match &one.did {
            Did::Opened(opened) => opened.attached.then_some(true),
            _ => None,
        };
        let kept = match &one.did {
            Did::Kept(name) => Some(name.clone()),
            _ => None,
        };
        fields! {
            "kind" => kind,
            "change" if change,
            "attached" if attached,
            "branch" if branch,
            "pullRequest" if kept,
            "left" => one.left.clone(),
            "repository" => one.repository.as_str(),
        }
    };
    Json::List(published.iter().map(one).collect())
}

impl Listening {
    /// Publishes it, unless its run was stopped while it waited for the task.
    pub(super) async fn publish_ending(
        &self,
        task_id: &str,
        ending: Ending,
    ) -> Result<Ended, Failed> {
        let Ending {
            run_id,
            attempt_id,
            end,
        } = ending;
        let its = (run_id.clone(), attempt_id, task_id.to_owned());
        let project: Option<String> = self
            .read(move |connection| {
                first(
                    connection,
                    "SELECT r.project_id FROM runs r JOIN node_attempts a ON a.id = ?2
                        JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id AND e.run_id = r.id
                        WHERE r.id = ?1 AND r.task_id = ?3 AND r.state = 'running' AND a.state = 'running'",
                    (&its.0, &its.1, &its.2),
                    |row| row.get(0),
                )
            })
            .await?;
        let Some(project_id) = project else {
            return Err(cut_short());
        };
        self.is_here(task_id).await?;
        self.take_up_in(task_id).await?;
        let publishing = self.publish(Of {
            project_id: &project_id,
            task_id,
            run_id: &run_id,
            again: false,
            end,
            shipping: None,
        });
        let published = publishing.await?;
        Ok(Ended {
            summary: summary_of(&published),
            change: opened_of(&published),
            published: published_json(&published),
        })
    }
}
