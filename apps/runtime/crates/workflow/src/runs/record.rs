//! A task's run as what moves it on reads it (packages/runtime/src/workflow/runs/runRecords.ts), and the workflow every
//! task runs.

use althar_domain::kinds;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, set};
use althar_rt_place::agents::accounts::limits::Choice;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

/// How many rounds of review the workflow says a task has. A run's own come from the person's setting as it is made.
const ROUNDS: i64 = 3;

/// A task's run, under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    /// Its own attempt, which a stop ends: what read it before then writes to it no more.
    pub attempt: String,
    pub execution: String,
    pub project: String,
    pub task: String,
    pub thread: String,
    /// Its plan's parameters, as they were when it was read.
    pub parameters: String,
    /// The plan it was made from.
    pub plan: Option<String>,
}

/// The run a task is on now.
pub fn current_run(connection: &Connection, task_id: &str) -> Result<Option<Run>, ReadError> {
    first(
        connection,
        "SELECT r.id AS run_id, a.id AS run_attempt_id, e.id AS execution_id, r.project_id, r.task_id, t.id AS thread_id, r.parameters,
              r.plan_id
            FROM runs r
            JOIN run_attempts a ON a.run_id = r.id AND a.state = 'active'
            JOIN workflow_executions e ON e.run_id = r.id
            JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task'
            WHERE r.task_id = ?1 AND r.state = 'running'
            ORDER BY r.created_at DESC LIMIT 1",
        [task_id],
        |row| {
            Ok(Run {
                id: row.get(0)?,
                attempt: row.get(1)?,
                execution: row.get(2)?,
                project: row.get(3)?,
                task: row.get(4)?,
                thread: row.get(5)?,
                parameters: row.get(6)?,
                plan: row.get(7)?,
            })
        },
    )
}

impl Run {
    /// Whether it is still the one this was read from: running, on the same attempt.
    pub fn is_going(&self, connection: &Connection) -> Result<bool, ReadError> {
        let going = first(
            connection,
            "SELECT 1 FROM runs r JOIN run_attempts a ON a.run_id = r.id
            WHERE r.id = ?1 AND r.state = 'running' AND a.id = ?2 AND a.state = 'active'",
            [&self.id, &self.attempt],
            |_| Ok(()),
        )?;
        Ok(going.is_some())
    }

    /// Whether it works Local, in its repositories' own checkouts, as its plan said when it was read.
    pub fn is_local(&self) -> bool {
        let plan = Json::parse(&self.parameters).ok();
        plan.is_some_and(|plan| plan.text_of("worksIn") == Some("checkout"))
    }

    /// The worker its plan placed it on, as it said when it was read; none on this computer.
    pub fn runs_on(&self) -> Option<String> {
        let plan = Json::parse(&self.parameters).ok()?;
        plan.text_of("workerId").map(str::to_owned)
    }

    /// Its plan's steps and its ending, as it was read.
    pub fn steps(&self) -> Result<Steps, ReadError> {
        Steps::of(&self.parameters)
    }
}

/// A step a plan names an agent for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Planned {
    /// A plan's step as it is kept; none where it names no agent.
    pub fn of(step: &Json) -> Option<Self> {
        let text = |name: &str| step.text_of(name).map(str::to_owned);
        Some(Self {
            agent_id: text("agentId")?,
            model: text("model"),
            effort: text("effort"),
        })
    }

    pub fn choice(&self) -> Choice<'_> {
        Choice {
            agent_id: &self.agent_id,
            model: self.model.as_deref(),
        }
    }
}

/// What a run goes by of its plan's parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct Steps {
    pub implement: Option<Planned>,
    /// The lead's step, as its node keeps it.
    pub implement_config: Option<Json>,
    /// None where it is skipped.
    pub review: Option<Planned>,
    /// The review's step, as its node keeps it.
    pub review_config: Option<Json>,
    /// How the plan ends, where it says.
    pub end: Option<String>,
    /// Nothing of it leaves this computer when it is done.
    pub here: bool,
    /// It is made to publish what the task has, and nothing else.
    pub publishes: bool,
    /// It is a Ship's.
    pub ships: bool,
}

impl Steps {
    pub fn of(parameters: &str) -> Result<Self, ReadError> {
        let plan = Json::parse(parameters)
            .map_err(|error| ReadError::unreadable("a run’s parameters", error))?;
        let steps = steps_of(&plan);
        let is = |name: &str| plan.get(name) == Some(&Json::Bool(true));
        let review_config = (steps.iter())
            .find(|step| step.text_of("key") == Some("review") && !is_skipped(step))
            .cloned();
        Ok(Self {
            implement: implement_of(&steps).and_then(Planned::of),
            implement_config: implement_of(&steps).cloned(),
            review: review_config.as_ref().and_then(Planned::of),
            review_config,
            end: plan.text_of("end").map(str::to_owned),
            here: is("here"),
            publishes: is("publishes"),
            ships: plan.get("ships").is_some(),
        })
    }
}

/// The steps a plan's parameters have, each as a plan's step is kept and nothing more of it.
pub fn steps_of(parameters: &Json) -> Vec<Json> {
    let Some(Json::List(steps)) = parameters.get("steps") else {
        return Vec::new();
    };
    let kept = |step: &Json| {
        let kept = ["key", "agentId", "model", "effort", "skipped"];
        let fields = kept.iter().filter_map(|name| {
            let value = step.get(name)?;
            Some(((*name).to_owned(), value.clone()))
        });
        Json::Fields(fields.collect())
    };
    steps.iter().map(kept).collect()
}

/// Whether a plan's step is left out of it.
pub fn is_skipped(step: &Json) -> bool {
    matches!(step.get("skipped"), Some(Json::Bool(true)))
}

/// The step of a plan that does its work.
pub fn implement_of(steps: &[Json]) -> Option<&Json> {
    steps
        .iter()
        .find(|step| step.text_of("key") == Some("implement"))
}

/// The version of the workflow every task runs, for now: made once in a workspace.
pub fn workflow_version(writing: &Writing<'_>) -> Result<String, ActError> {
    let known: Option<String> = writing.read(|connection| {
        let known = "SELECT v.id FROM workflow_versions v JOIN workflow_definitions d ON d.id = v.definition_id
          WHERE d.name = 'task' AND v.version = 1";
        first(connection, known, [], |row| row.get(0)).map_err(ActError::from)
    })?;
    if let Some(known) = known {
        return Ok(known);
    }
    let definition = fields! {
        "steps" => vec!["implement", "review"],
        "review" => fields! { "rounds" => ROUNDS, "settledBy" => "lead" },
    }
    .text();
    let definition_id = writing.id::<kinds::WorkflowDefinition>()?;
    let version_id = writing.id::<kinds::WorkflowVersion>()?;
    let at = writing.timestamp()?;
    writing.insert(&set!("workflow_definitions";
        "id" => definition_id.clone(),
        "name" => "task".to_owned(),
        "created_at" => at.clone(),
    ))?;
    writing.insert(&set!("workflow_versions";
        "id" => version_id.clone(),
        "definition_id" => definition_id,
        "version" => 1,
        "content_hash" => sha256_hex(&definition),
        "definition" => definition,
        "created_at" => at,
    ))?;
    Ok(version_id)
}
