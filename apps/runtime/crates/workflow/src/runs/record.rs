//! A task's run as what moves it on reads it (packages/runtime/src/workflow/runs/runRecords.ts), and the workflow every
//! task runs.

use althar_domain::kinds;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, set};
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
}

/// The run a task is on now.
pub fn current_run(connection: &Connection, task_id: &str) -> Result<Option<Run>, ReadError> {
    first(
        connection,
        "SELECT r.id AS run_id, a.id AS run_attempt_id, e.id AS execution_id, r.project_id, r.task_id, t.id AS thread_id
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
