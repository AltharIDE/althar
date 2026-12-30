//! A plan as its moves read it and write it (`load` and `transition`, packages/runtime/src/workflow/plans/plans.ts): read and
//! changed in one transaction, so a start and a hold, or two starts, can't both happen.

use althar_domain::{AggregateType, PlanState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::plans::{PlanFact, move_plan_from};
use althar_record::states::{Move, MoveFrom};
use althar_record::{Fact, Writing, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

/// A plan as the store has it.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub id: String,
    pub project: String,
    pub task: String,
    pub state: PlanState,
    pub parameters: Json,
    /// When it starts by itself; none for one held.
    pub starts_at: Option<String>,
    pub revision: i64,
}

impl Plan {
    /// The plan, but one of a project removed since.
    pub fn load(connection: &Connection, plan_id: &str) -> Result<Self, ReadError> {
        let sql =
            "SELECT project_id, task_id, state, parameters, starts_at, revision FROM task_plans
            WHERE id = ?1 AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)";
        type Row = (String, String, String, String, Option<String>, i64);
        let found: Option<Row> = first(connection, sql, [plan_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?;
        let (project, task, word, parameters, starts_at, revision) =
            found.ok_or_else(|| ReadError::not_found("plan", plan_id))?;
        let state = PlanState::from_word(&word)
            .ok_or_else(|| ReadError::unreadable("a plan", format!("in state {word}")))?;
        Ok(Self {
            id: plan_id.to_owned(),
            project,
            task,
            state,
            parameters: Json::parse(&parameters)
                .map_err(|error| ReadError::unreadable("a task’s plan", error))?,
            starts_at,
            revision,
        })
    }

    /// The same, inside the transaction that changes it.
    pub fn now(writing: &Writing<'_>, plan_id: &str) -> Result<Self, ActError> {
        writing.read(|connection| Self::load(connection, plan_id).map_err(ActError::from))
    }

    /// Whether it still counts down.
    pub fn counts_down(&self) -> bool {
        self.state == PlanState::Proposed && self.starts_at.is_some()
    }

    /// Whether it says something of itself, as `reads` or `here`.
    pub fn says(&self, flag: &str) -> bool {
        says(&self.parameters, flag)
    }

    /// Holds it, waiting for the person where it counted down, and says so.
    pub fn held(&self, writing: &Writing<'_>, actor_id: &str) -> Result<(), ActError> {
        let columns = set!("task_plans"; "starts_at" => None::<String>);
        self.changed(writing, columns, "task_plan.held", actor_id)
    }

    /// What it holds from now on.
    pub fn holds(
        &self,
        writing: &Writing<'_>,
        parameters: &Json,
        actor_id: &str,
    ) -> Result<(), ActError> {
        let columns = set!("task_plans"; "parameters" => parameters.text());
        self.changed(writing, columns, "task_plan.changed", actor_id)
    }

    fn changed(
        &self,
        writing: &Writing<'_>,
        columns: althar_record::ledger::Set,
        kind: &'static str,
        actor_id: &str,
    ) -> Result<(), ActError> {
        let revision = writing.change(&self.id, &columns)?;
        writing.record(&Fact {
            project_id: Some(&self.project),
            aggregate_type: AggregateType::TaskPlan,
            aggregate_id: &self.id,
            revision,
            kind,
            payload: Json::Fields(Vec::new()),
            actor_id,
            command_id: None,
        })?;
        touch_card(writing, &self.task)
    }

    /// Moves it from where it was read, and says so, but on its card.
    pub fn moves(
        &self,
        writing: &Writing<'_>,
        edge: Move<PlanState>,
        kind: &'static str,
        actor_id: &str,
    ) -> Result<(), ActError> {
        let from = MoveFrom {
            from: &[self.state],
            edge,
        };
        let fact = PlanFact {
            project_id: &self.project,
            kind,
            actor_id,
            command_id: None,
        };
        move_plan_from(writing, &self.id, from, fact)?;
        Ok(())
    }

    /// Back from accepted to a plan the person starts, nothing of it begun.
    pub fn goes_back(
        &self,
        writing: &Writing<'_>,
        actor_id: &str,
        by: &'static str,
    ) -> Result<(), ActError> {
        let back = Move {
            to: PlanState::Proposed,
            set: set!("task_plans"; "starts_at" => None::<String>, "decided_at" => None::<String>),
            by,
        };
        self.moves(writing, back, "task_plan.held", actor_id)?;
        touch_card(writing, &self.task)
    }
}

/// Whether a plan's parameters say something of it, as `reads` or `here`.
pub(super) fn says(parameters: &Json, flag: &str) -> bool {
    matches!(parameters.get(flag), Some(Json::Bool(true)))
}

/// A field of a plan's parameters, where it is said and isn't null.
pub(super) fn said<'a>(parameters: &'a Json, name: &str) -> Option<&'a Json> {
    parameters
        .get(name)
        .filter(|value| !matches!(value, Json::Null))
}
