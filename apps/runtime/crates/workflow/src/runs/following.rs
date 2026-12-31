//! What says what a task's plan is, wherever it is read: the plan, its run, which the rounds after it copy, and the latest run, a
//! round of it or the same. A change of a plan once its steps began is written in each (`makeChange`, `reshape` and `changeTeam`,
//! packages/runtime/src/workflow/runs/planChanges.ts).

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::making::graph_of;
use super::record::steps_of;

/// A plan, or a run that follows one, with the parameters it keeps.
pub(super) struct Kept {
    of: AggregateType,
    pub id: String,
    pub project: String,
    parameters: String,
}

impl Kept {
    pub fn read(&self) -> Result<Json, ReadError> {
        let read = Json::parse(&self.parameters);
        read.map_err(|error| ReadError::unreadable("a task’s plan", error))
    }

    pub fn parameters(&self) -> Result<Json, ActError> {
        Ok(self.read()?)
    }

    /// Keeps its parameters as `actor` changed them; its fact says `payload`.
    pub fn keeps(
        &self,
        writing: &Writing<'_>,
        parameters: &Json,
        (actor, payload): (&str, Json),
    ) -> Result<(), ActError> {
        let kind = match self.of {
            AggregateType::Run => "run.plan_changed",
            _ => "task_plan.changed",
        };
        self.keeps_as(writing, parameters, (actor, kind, payload))
    }

    pub fn keeps_as(
        &self,
        writing: &Writing<'_>,
        parameters: &Json,
        (actor, kind, payload): (&str, &'static str, Json),
    ) -> Result<(), ActError> {
        let text = parameters.text();
        let set = match self.of {
            AggregateType::Run => set!("runs"; "parameters" => text),
            _ => set!("task_plans"; "parameters" => text),
        };
        let revision = writing.change(&self.id, &set)?;
        writing.record(&Fact {
            project_id: Some(&self.project),
            aggregate_type: self.of,
            aggregate_id: &self.id,
            revision,
            kind,
            payload,
            actor_id: actor,
            command_id: None,
        })?;
        Ok(())
    }
}

/// A task's plan, proposed or carried out.
pub(super) struct Planned {
    pub kept: Kept,
    pub is_accepted: bool,
    pub proposed_at: String,
}

impl std::ops::Deref for Planned {
    type Target = Kept;

    fn deref(&self) -> &Kept {
        &self.kept
    }
}

pub(super) fn planned(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<Planned>, ReadError> {
    let plan = "SELECT id, project_id, parameters, state, proposed_at FROM task_plans
      WHERE task_id = ?1 AND state IN ('proposed', 'accepted') ORDER BY proposed_at DESC LIMIT 1";
    first(connection, plan, [task_id], |row| {
        Ok(Planned {
            kept: Kept {
                of: AggregateType::TaskPlan,
                id: row.get(0)?,
                project: row.get(1)?,
                parameters: row.get(2)?,
            },
            is_accepted: row.get::<_, String>(3)? == "accepted",
            proposed_at: row.get(4)?,
        })
    })
}

/// One of a task's runs its plan's change is in.
pub(super) struct Follows {
    pub kept: Kept,
    /// Whether it follows the plan without being its own: a round of work, or a Ship.
    pub is_round: bool,
    /// Under way, or stopped by the person and to be resumed: its steps from here are as its plan is changed to.
    pub is_going: bool,
    pub execution: String,
}

impl Follows {
    /// Its plan's, which the rounds after it copy, and the latest, a round of it or the same.
    pub fn of(
        connection: &Connection,
        task_id: &str,
        plan_id: Option<&str>,
    ) -> Result<Vec<Self>, ReadError> {
        rows(
            connection,
            "SELECT r.id, r.project_id, r.plan_id, r.parameters, r.state, e.id AS execution_id
            FROM runs r JOIN workflow_executions e ON e.run_id = r.id
            WHERE r.task_id = ?1 AND (r.plan_id = ?2
              OR r.id = (SELECT id FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1))",
            (task_id, plan_id.unwrap_or_default()),
            |row| {
                let state: String = row.get(4)?;
                Ok(Self {
                    kept: Kept {
                        of: AggregateType::Run,
                        id: row.get(0)?,
                        project: row.get(1)?,
                        parameters: row.get(3)?,
                    },
                    is_round: row.get::<_, Option<String>>(2)?.is_none(),
                    is_going: matches!(state.as_str(), "running" | "suspended"),
                    execution: row.get(5)?,
                })
            },
        )
    }

    /// Its graph has the steps it has now, as a patch to it.
    pub fn patches(&self, writing: &Writing<'_>, parameters: &Json) -> Result<(), ActError> {
        let revision: Option<i64> = writing.read(|connection| {
            let graph = "SELECT graph_revision FROM workflow_executions WHERE id = ?1";
            first(connection, graph, [&self.execution], |row| row.get(0)).map_err(ActError::from)
        })?;
        let next = revision.unwrap_or(1) + 1;
        writing.insert(&set!("execution_graph_revisions";
            "project_id" => self.kept.project.clone(),
            "execution_id" => self.execution.clone(),
            "revision" => next,
            "graph" => graph_of(writing, &steps_of(parameters), self.is_round)?.text(),
            "cause" => "patch".to_owned(),
            "created_at" => writing.timestamp()?,
        ))?;
        writing.change(
            &self.execution,
            &set!("workflow_executions"; "graph_revision" => next),
        )?;
        Ok(())
    }
}
