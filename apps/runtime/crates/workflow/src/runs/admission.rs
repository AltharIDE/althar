//! A plan's run made, and its steps admitted (`run`, `admit` and `waitForPlace`, packages/runtime/src/workflow/runs/runs.ts).
//! The run and its first step are written together, so one with no step is never there.

use althar_domain::{AggregateType, NodeAttemptState, RunState, TaskState, kinds};
use althar_record::json::Json;
use althar_record::states::Move;
use althar_record::states::node_attempts::{Admitted, admit_attempt, move_attempt};
use althar_record::states::runs::new_run;
use althar_record::states::tasks::move_task;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_place::settings::plans_and_reviews;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, ReadError};

use super::record::{Run, current_run, implement_of, is_skipped, steps_of};
use crate::busy::{Busy, Entering, Hold};

/// Who admits a run, and what it asks for a place.
#[derive(Clone, Copy)]
pub struct Admitting<'a> {
    pub instance: &'a Instance,
    /// This launch of the runtime, which moves the run on until another does.
    pub launch_id: &'a str,
    pub busy: &'a Busy,
}

/// How a plan's first step stands as its run is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Begun {
    /// It has its place, and its lead is on it, or it needs the person.
    Running,
    /// It waits for its place, or for its checkout.
    Waiting,
}

/// A run as it is made, its first step, and the place that has, held until its agent is started; none where it waits for one.
#[derive(Debug)]
pub struct Made {
    pub run: Run,
    pub attempt: Attempt,
    pub place: Option<Hold>,
}

/// An accepted plan as its run is made from it.
struct Plan {
    project: String,
    task: String,
    state: String,
    parameters: String,
    version: String,
}

fn plan(writing: &Writing<'_>, plan_id: &str) -> Result<Option<Plan>, ActError> {
    writing.read(|connection| {
        // One that has its run already gets no other.
        first(
            connection,
            "SELECT project_id, task_id, state, parameters, workflow_version_id FROM task_plans p
              WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.plan_id = p.id)",
            [plan_id],
            |row| {
                Ok(Plan {
                    project: row.get(0)?,
                    task: row.get(1)?,
                    state: row.get(2)?,
                    parameters: row.get(3)?,
                    version: row.get(4)?,
                })
            },
        )
        .map_err(ActError::from)
    })
}

impl Admitting<'_> {
    fn fact(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        (of, id, revision): (AggregateType, &str, i64),
        (kind, payload): (&'static str, Json),
    ) -> Result<(), ActError> {
        writing.record(&Fact {
            project_id: Some(project_id),
            aggregate_type: of,
            aggregate_id: id,
            revision,
            kind,
            payload,
            actor_id: &self.instance.system_id,
            command_id: None,
        })?;
        Ok(())
    }

    /// Makes an accepted plan's run and admits its first step, which takes a place among the agents at work on this computer
    /// or waits for one. None where no run was made: the plan has one, isn't accepted any more, or its task is over.
    pub fn run(&self, writing: &Writing<'_>, plan_id: &str) -> Result<Option<Made>, ActError> {
        let Some(plan) = plan(writing, plan_id)? else {
            return Ok(None);
        };
        let parameters = Json::parse(&plan.parameters)
            .map_err(|error| ReadError::unreadable("a task’s plan", error))?;
        let steps = steps_of(&parameters);
        let Some(implement) = implement_of(&steps) else {
            return Ok(None);
        };
        let (live, task, rounds) = writing.read(|connection| {
            let live = "SELECT 1 FROM projects WHERE id = ?1 AND archived_at IS NULL";
            let live = first(connection, live, [&plan.project], |_| Ok(()))?.is_some();
            let task = "SELECT state FROM tasks WHERE id = ?1";
            let task: Option<String> = first(connection, task, [&plan.task], |row| row.get(0))?;
            let rounds = plans_and_reviews(connection)?.rounds;
            Ok::<_, ActError>((live, task, rounds))
        })?;
        // Checked where the run is written: a project removed meanwhile gets no run.
        if !live {
            return Err(ActError::not_found("project", &plan.project));
        }
        // Abandoned as its plan was accepted, it gets no run; nor does a plan declined meanwhile.
        if matches!(task.as_deref(), Some("abandoned" | "done")) || plan.state != "accepted" {
            return Ok(None);
        }
        let at = writing.timestamp()?;
        if task.as_deref() == Some("draft") {
            let open = Move {
                to: TaskState::Open,
                set: set!("tasks";),
                by: "Runs.run",
            };
            let revision = move_task(writing, &plan.task, open)?;
            let of = (AggregateType::Task, plan.task.as_str(), revision);
            self.fact(writing, &plan.project, of, ("task.opened", fields! {}))?;
        }
        let reviser = Reviser {
            instance: self.instance,
            actor_id: &self.instance.system_id,
        };
        let policy = reviser.current(writing, &plan.project)?.id;
        let run_id = writing.id::<kinds::Run>()?;
        let attempt_id = writing.id::<kinds::RunAttempt>()?;
        let execution_id = writing.id::<kinds::WorkflowExecution>()?;
        let columns = set!("runs";
            "id" => run_id.clone(),
            "project_id" => plan.project.clone(),
            "task_id" => plan.task.clone(),
            "plan_id" => plan_id.to_owned(),
            "workflow_version_id" => plan.version.clone(),
            "policy_id" => policy,
            "parameters" => plan.parameters.clone(),
            "created_at" => at.clone(),
        );
        new_run(writing, RunState::Running, columns, "Runs.run")?;
        writing.insert(&set!("run_attempts";
            "id" => attempt_id,
            "project_id" => plan.project.clone(),
            "run_id" => run_id.clone(),
            "attempt_number" => 1,
            "device_id" => self.instance.device_id.clone(),
            "controller_generation" => 1,
            "controller_instance_id" => self.launch_id.to_owned(),
            "state" => "active".to_owned(),
            "started_at" => at.clone(),
        ))?;
        writing.insert(&set!("workflow_executions";
            "id" => execution_id.clone(),
            "project_id" => plan.project.clone(),
            "run_id" => run_id.clone(),
            "workflow_version_id" => plan.version.clone(),
            "graph_revision" => 1,
            "state" => "running".to_owned(),
            "created_at" => at.clone(),
        ))?;
        let kept: Vec<Json> = (steps.iter())
            .filter(|step| !is_skipped(step))
            .cloned()
            .collect();
        let graph = fields! {
            "steps" => kept,
            "review" => fields! { "rounds" => i64::from(rounds) },
        };
        writing.insert(&set!("execution_graph_revisions";
            "project_id" => plan.project.clone(),
            "execution_id" => execution_id,
            "revision" => 1,
            "graph" => graph.text(),
            "cause" => "materialized".to_owned(),
            "created_at" => at,
        ))?;
        let made = ("run.admitted", fields! { "planId" => plan_id });
        let of = (AggregateType::Run, run_id.as_str(), 1);
        self.fact(writing, &plan.project, of, made)?;
        let run = writing
            .read(|connection| current_run(connection, &plan.task).map_err(ActError::from))?;
        let Some(run) = run else {
            return Ok(None);
        };
        let place = self.busy.enter(writing, &Entering::first(&plan.task))?;
        let Some(attempt) = self.admit(writing, &run, ("implement", 0), implement, &fields! {})?
        else {
            return Ok(None);
        };
        if place.is_none() {
            self.wait_for_place(
                writing,
                &run,
                &attempt.id,
                fields! { "how" => "start" },
                None,
            )?;
        }
        Ok(Some(Made {
            run,
            attempt,
            place,
        }))
    }

    /// Adds a node for a step, for a round of the review loop, and admits an attempt at it; none where its run isn't going any
    /// more: nothing new starts on one its task's stop suspended. `input`: what the attempt is given.
    pub fn admit(
        &self,
        writing: &Writing<'_>,
        run: &Run,
        (step, iteration): (&str, i64),
        config: &Json,
        input: &Json,
    ) -> Result<Option<Attempt>, ActError> {
        let (going, existing): (bool, Option<String>) = writing.read(|connection| {
            let node =
                "SELECT id FROM nodes WHERE execution_id = ?1 AND node_key = ?2 AND iteration = ?3";
            let node = first(connection, node, (&run.execution, step, iteration), |row| {
                row.get(0)
            })?;
            Ok::<_, ActError>((run.is_going(connection)?, node))
        })?;
        if !going {
            return Ok(None);
        }
        let at = writing.timestamp()?;
        let running = "running".to_owned();
        let node = match existing {
            Some(node) => {
                writing.change(&node, &set!("nodes"; "state" => running))?;
                node
            }
            None => {
                let node = writing.id::<kinds::Node>()?;
                // What Althar does itself, outside, is an integration node; the rest is an agent's.
                let kind = if step == "publish" {
                    "integration"
                } else {
                    "agent"
                };
                writing.insert(&set!("nodes";
                    "id" => node.clone(),
                    "project_id" => run.project.clone(),
                    "execution_id" => run.execution.clone(),
                    "node_key" => step.to_owned(),
                    "iteration" => iteration,
                    "type" => kind.to_owned(),
                    "added_in_revision" => 1,
                    "config" => config.text(),
                    "state" => running,
                    "created_at" => at.clone(),
                ))?;
                node
            }
        };
        let before: Option<i64> = writing.read(|connection| {
            let count = "SELECT count(*) FROM node_attempts WHERE node_id = ?1";
            first(connection, count, [&node], |row| row.get(0)).map_err(ActError::from)
        })?;
        let id = writing.id::<kinds::NodeAttempt>()?;
        admit_attempt(
            writing,
            Admitted {
                id: &id,
                project_id: &run.project,
                node_id: &node,
                attempt_number: before.unwrap_or_default() + 1,
                run_attempt_id: &run.attempt,
                input: &input.text(),
                admitted_at: &at,
            },
        )?;
        let payload = fields! { "node" => step, "iteration" => iteration };
        let of = (AggregateType::NodeAttempt, id.as_str(), 1);
        self.fact(
            writing,
            &run.project,
            of,
            ("node_attempt.admitted", payload),
        )?;
        Ok(Some(Attempt { id, node }))
    }

    /// An attempt waits for a place among the agents at work on this computer, held until one frees, with how it starts then
    /// and since when it waits: now, or, for one a restart stopped, since it was admitted, so it goes before what waited
    /// behind it.
    pub fn wait_for_place(
        &self,
        writing: &Writing<'_>,
        run: &Run,
        attempt_id: &str,
        place: Json,
        since: Option<&str>,
    ) -> Result<(), ActError> {
        let how = place.text_of("how").unwrap_or_default().to_owned();
        let since = match since {
            Some(since) => since.to_owned(),
            None => writing.timestamp()?,
        };
        let waiting = fields! { "place" => place, "since" => since };
        let held = Move {
            to: NodeAttemptState::Held,
            set: set!("node_attempts";
                "hold_reason" => "machine_busy".to_owned(),
                "output" => waiting.text(),
            ),
            by: "Runs.waitForPlace",
        };
        let revision = move_attempt(writing, attempt_id, held)?;
        let payload = fields! { "reason" => "machine_busy", "how" => how };
        let of = (AggregateType::NodeAttempt, attempt_id, revision);
        self.fact(writing, &run.project, of, ("node_attempt.held", payload))
    }
}

/// A step's attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub id: String,
    pub node: String,
}
