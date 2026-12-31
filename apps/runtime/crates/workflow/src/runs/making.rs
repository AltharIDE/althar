//! A run as it is written, under way: its attempt, its workflow's execution and the graph its steps start from, all at once.
//! A plan's is made in `admission`, a round of work's in `rounds`, and a Ship's as it is pressed.

use althar_domain::{AggregateType, RunState, kinds};
use althar_record::json::Json;
use althar_record::states::runs::new_run;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::settings::plans_and_reviews;
use althar_rt_store::ActError;

use super::record::is_skipped;

/// A run to be made.
pub(crate) struct NewRun<'a> {
    pub id: &'a str,
    pub project: &'a str,
    pub task: &'a str,
    /// The plan it carries out; none for a round of work or a Ship, which follow one.
    pub plan: Option<&'a str>,
    /// The version of the workflow it runs.
    pub version: &'a str,
    pub policy: &'a str,
    pub parameters: &'a str,
    pub graph: Json,
    /// The computer it runs on, and the launch of the runtime that moves it on.
    pub device: &'a str,
    pub launch: &'a str,
}

impl NewRun<'_> {
    /// Makes it, by `actor`, whose move is `by`; its fact says `payload`.
    pub fn make(
        &self,
        writing: &Writing<'_>,
        (actor, by): (&str, &'static str),
        payload: Json,
    ) -> Result<(), ActError> {
        let at = writing.timestamp()?;
        let attempt_id = writing.id::<kinds::RunAttempt>()?;
        let execution_id = writing.id::<kinds::WorkflowExecution>()?;
        let columns = set!("runs";
            "id" => self.id.to_owned(),
            "project_id" => self.project.to_owned(),
            "task_id" => self.task.to_owned(),
            "plan_id" => self.plan.map(str::to_owned),
            "workflow_version_id" => self.version.to_owned(),
            "policy_id" => self.policy.to_owned(),
            "parameters" => self.parameters.to_owned(),
            "created_at" => at.clone(),
        );
        new_run(writing, RunState::Running, columns, by)?;
        writing.insert(&set!("run_attempts";
            "id" => attempt_id,
            "project_id" => self.project.to_owned(),
            "run_id" => self.id.to_owned(),
            "attempt_number" => 1,
            "device_id" => self.device.to_owned(),
            "controller_generation" => 1,
            "controller_instance_id" => self.launch.to_owned(),
            "state" => "active".to_owned(),
            "started_at" => at.clone(),
        ))?;
        writing.insert(&set!("workflow_executions";
            "id" => execution_id.clone(),
            "project_id" => self.project.to_owned(),
            "run_id" => self.id.to_owned(),
            "workflow_version_id" => self.version.to_owned(),
            "graph_revision" => 1,
            "state" => "running".to_owned(),
            "created_at" => at.clone(),
        ))?;
        writing.insert(&set!("execution_graph_revisions";
            "project_id" => self.project.to_owned(),
            "execution_id" => execution_id,
            "revision" => 1,
            "graph" => self.graph.text(),
            "cause" => "materialized".to_owned(),
            "created_at" => at,
        ))?;
        writing.record(&Fact {
            project_id: Some(self.project),
            aggregate_type: AggregateType::Run,
            aggregate_id: self.id,
            revision: 1,
            kind: "run.admitted",
            payload,
            actor_id: actor,
            command_id: None,
        })?;
        Ok(())
    }
}

/// The graph a run's steps start from: those it doesn't skip, and how many rounds of review the person has it take.
pub(super) fn graph_of(
    writing: &Writing<'_>,
    steps: &[Json],
    round: bool,
) -> Result<Json, ActError> {
    let rounds =
        writing.read(|connection| plans_and_reviews(connection).map_err(ActError::from))?;
    let kept: Vec<Json> = (steps.iter())
        .filter(|step| !is_skipped(step))
        .cloned()
        .collect();
    Ok(fields! {
        "steps" => kept,
        "review" => fields! { "rounds" => i64::from(rounds.rounds) },
        "round" if round.then_some(true),
    })
}
