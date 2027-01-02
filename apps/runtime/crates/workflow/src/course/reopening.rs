//! An abandoned task opened again, on its worktree and branch (`reopen`, packages/runtime/src/workflow/tasks/tasks.ts): a
//! run that was cut short resumes like a stopped one, a run that passed is ready again, and a plan that never started waits,
//! held.

use althar_domain::{TaskState, kinds};
use althar_kit::errors::TaskRefusal;
use althar_record::json::Json;
use althar_record::states::Move;
use althar_record::states::plans::{PlanFact, propose_plan};
use althar_record::states::tasks::move_task;
use althar_record::{Envelope, Writing, fields, set};
use althar_rt_store::cards::{post_card, touch_card};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::{Course, Stands, cause_of, record, refused, standing};

/// When its checkout went back, as its thread is told.
const SETTLED: &str = "when it was settled";

impl Course {
    /// Opens an abandoned task again (`reopen`). Refused for a merged one.
    pub async fn reopen(&self, said: Envelope, task_id: &str) -> Result<(), ActError> {
        let turn = async {
            let id = task_id.to_owned();
            let abandoned = self
                .queries
                .read(Lane::Interactive, move |connection, _| {
                    let task = standing(connection, &id)?;
                    let there = "SELECT 1 FROM projects WHERE id = ?1 AND archived_at IS NULL";
                    let there = first(connection, there, [&task.project_id], |_| Ok(()))?;
                    Ok((task, there.is_some()))
                })
                .await?;
            match abandoned {
                (task, _) if task.state == TaskState::Done => {
                    return Err(refused(TaskRefusal::Merged));
                }
                (task, _) if task.state != TaskState::Abandoned => return Ok(()),
                (task, false) => return Err(ActError::not_found("project", task.project_id)),
                (_, true) => {}
            }
            // Its folders, removed to free the disk or deleted by hand, come back first, each on its branch: git runs before
            // the task is written.
            let back = self.folders.bring_back(task_id, &said.actor_id).await?;
            // Local, its checkout gone back as it was settled: it carries on in a worktree of its own, on its branch.
            for spot in self.local.spots(task_id).await? {
                self.local.reopened(&spot, SETTLED).await?;
            }
            let id = task_id.to_owned();
            self.ledger
                .write(Some(cause_of(&said)), move |writing| {
                    reopened(writing, &said, &id)
                })
                .await?;
            if back {
                self.setups.begin(task_id);
            }
            Ok(())
        };
        self.turns.with_lock(task_id, turn).await
    }
}

/// A plan that was declined, with the version of the workflow it was made by.
struct Declined {
    parameters: Json,
    workflow: String,
}

fn reopened(writing: &Writing<'_>, said: &Envelope, task_id: &str) -> Result<(), ActError> {
    let Stands { project_id, state } =
        writing.read(|connection| standing(connection, task_id).map_err(ActError::from))?;
    // Opened again meanwhile, it is as asked.
    if state != TaskState::Abandoned {
        return Ok(());
    }
    // Abandoned before its plan started, its plan comes back held, and it is a draft again, which starts when the person
    // says. A run taken back as its plan was held, off its plan and cancelled, started nothing.
    let declined = writing.read(|connection| {
        let found: Option<(String, String)> = first(
            connection,
            "SELECT parameters, workflow_version_id FROM task_plans WHERE task_id = ?1 AND state = 'declined'
              AND NOT EXISTS (SELECT 1 FROM runs WHERE task_id = ?1 AND (plan_id IS NOT NULL OR state <> 'cancelled'))
            ORDER BY proposed_at DESC LIMIT 1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let read = |(parameters, workflow): (String, String)| {
            let parameters = Json::parse(&parameters)
                .map_err(|error| ReadError::unreadable("a task’s plan", error))?;
            Ok::<_, ReadError>(Declined {
                parameters,
                workflow,
            })
        };
        Ok::<_, ActError>(found.map(read).transpose()?)
    })?;
    // A review is never a draft: it is open from the start, its lead waiting for its plan.
    let reads = |plan: &Declined| plan.parameters.get("reads") == Some(&Json::Bool(true));
    let to = match &declined {
        Some(plan) if !reads(plan) => TaskState::Draft,
        _ => TaskState::Open,
    };
    let open = Move {
        to,
        set: set!("tasks"; "settled_at" => None::<String>),
        by: "Tasks.reopen",
    };
    let revision = move_task(writing, task_id, open)?;
    let of = (project_id.as_str(), task_id, revision);
    record(writing, said, of, "task.reopened", Json::Fields(Vec::new()))?;
    if let Some(plan) = declined {
        propose_again(writing, said, &project_id, task_id, &plan)?;
    }
    touch_card(writing, task_id)
}

/// The fields of a plan's step, in the order it is kept with; one it hasn't is left out.
const STEP: [&str; 5] = ["key", "agentId", "model", "effort", "skipped"];

/// The plan's steps as they are kept, and as another plan of them would be.
fn steps_of(plan: &Json) -> Result<Json, ReadError> {
    let Some(Json::List(steps)) = plan.get("steps") else {
        return Err(ReadError::unreadable("a task’s plan", "it has no steps"));
    };
    let step = |step: &Json| {
        let field = |name: &str| Some((name.to_owned(), step.get(name)?.clone()));
        Json::Fields(STEP.into_iter().filter_map(field).collect())
    };
    Ok(Json::List(steps.iter().map(step).collect()))
}

/// Proposes a declined plan again, held (`propose`, workflow/plans/plans.ts, `held`): its steps and why its lead was chosen,
/// how it ends, and whether it stays on this computer.
fn propose_again(
    writing: &Writing<'_>,
    said: &Envelope,
    project_id: &str,
    task_id: &str,
    plan: &Declined,
) -> Result<(), ActError> {
    let kept = |name: &str| plan.parameters.get(name).cloned().unwrap_or(Json::Null);
    let is = |name: &str| (plan.parameters.get(name) == Some(&Json::Bool(true))).then_some(true);
    let steps = steps_of(&plan.parameters)?;
    let parameters = fields! {
        "steps" => steps.clone(),
        "reason" => kept("reason"),
        "end" => kept("end"),
        // A quick task's stays on this computer, as it was started.
        "here" if is("here"),
        "workspaceOnly" if plan.parameters.get("workspaceOnly").cloned(),
        "reads" if is("reads"),
    };
    // The one version of the workflow there is; the plan's own, which it was made by, where the store has none by its name.
    let workflow: Option<String> = writing.read(|connection| {
        let known = "SELECT v.id FROM workflow_versions v JOIN workflow_definitions d ON d.id = v.definition_id
          WHERE d.name = 'task' AND v.version = 1";
        first(connection, known, [], |row| row.get(0)).map_err(ActError::from)
    })?;
    let columns = set!("task_plans";
        "project_id" => project_id.to_owned(),
        "task_id" => task_id.to_owned(),
        "workflow_version_id" => workflow.unwrap_or_else(|| plan.workflow.clone()),
        "parameters" => parameters.text(),
        "proposed_by_actor_id" => said.actor_id.clone(),
        "proposed_at" => writing.timestamp()?,
        "starts_at" => None::<String>,
    );
    let fact = PlanFact {
        project_id,
        kind: "task_plan.proposed",
        actor_id: &said.actor_id,
        command_id: None,
    };
    let payload = fields! {
        "steps" => steps,
        "reason" => kept("reason"),
        "end" => kept("end"),
        "startsAt" => Json::Null,
    };
    let plan_id = writing.id::<kinds::TaskPlan>()?;
    propose_plan(writing, &plan_id, columns, fact, payload)?;
    post_card(writing, project_id, task_id)
}
