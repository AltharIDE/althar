//! A lead's helpers (`start_helper`, `ask_helper` and `stop_helper`; packages/runtime/src/coordinator/coordinator.ts and
//! helpers.ts): started on any model, each on one of the task's changes, heard as a new turn when done.

use althar_rt_sessions::briefs::news::ModelNames;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::planner::{Planner, Planning, text};
use crate::helpers::{Start, StoppedBy};
use crate::picks::{Asked, Pick, Step};

/// The task whose lead calls.
fn task_of(access: &Access) -> Result<&str, Failure> {
    let refused = || Failure::Refused("Helpers are a task lead’s.".to_owned());
    access.task_id.as_deref().ok_or_else(refused)
}

impl Planner {
    async fn starts_helper(&self, Call { access, input, .. }: Call) -> Result<Answer, Failure> {
        let task_id = task_of(&access)?.to_owned();
        let given = input.unwrap_or(Json::Null);
        let pick = Pick::of(&given);
        let step = if pick.model.is_some() || pick.agent.is_some() {
            let step = self
                .picks
                .step_of(&access.project_id, &pick, Asked::default());
            Box::pin(step).await?
        } else {
            // The lead's own agent, where it names none.
            let own = self.sessions.on(&access.thread_id).ok_or_else(|| {
                Failure::Refused("Name the model it runs on, as list_models writes it.".to_owned())
            })?;
            Step {
                agent_id: own.agent.id.clone(),
                model: None,
                effort: None,
            }
        };
        let names = ModelNames::read(&self.parts.limits).await;
        let names = names.map_err(|error| self.failed(error))?;
        let is = |name| matches!(given.field(name), Some(Json::Bool(true)));
        let start = Start {
            task_id,
            name: text(&given, "name").unwrap_or_default().to_owned(),
            brief: text(&given, "brief").unwrap_or_default().to_owned(),
            model_name: names.of(&step.agent_id, step.model.as_deref()),
            agent_id: step.agent_id,
            model: step.model,
            effort: step.effort,
            change: text(&given, "change").map(str::to_owned),
            in_copy: is("in_copy"),
            writes: is("writes"),
        };
        let told = Box::pin(self.helpers.start(start)).await;
        told.map(Answer::Text).map_err(|error| self.failed(error))
    }

    async fn asks_helper(&self, Call { access, input, .. }: Call) -> Result<Answer, Failure> {
        let task_id = task_of(&access)?;
        let given = input.unwrap_or(Json::Null);
        let [helper, message] =
            ["helper", "message"].map(|name| text(&given, name).unwrap_or_default());
        let told = Box::pin(self.helpers.ask(task_id, helper, message)).await;
        told.map(Answer::Text).map_err(|error| self.failed(error))
    }

    async fn stops_helper(&self, Call { access, input, .. }: Call) -> Result<Answer, Failure> {
        let task_id = task_of(&access)?;
        let given = input.unwrap_or(Json::Null);
        let helper = text(&given, "helper").unwrap_or_default();
        let told = Box::pin(self.helpers.stop(task_id, helper, StoppedBy::Lead)).await;
        told.map(Answer::Text).map_err(|error| self.failed(error))
    }
}

/// `start_helper`.
pub(super) async fn start_helper(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.starts_helper(call).await
}

/// `ask_helper`.
pub(super) async fn ask_helper(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.asks_helper(call).await
}

/// `stop_helper`.
pub(super) async fn stop_helper(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.stops_helper(call).await
}
