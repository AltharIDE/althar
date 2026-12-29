//! A project removed from Althar (`remove`, packages/runtime/src/workspace/projects/projects.ts): nothing of it is
//! deleted, on the disk or in the store, and opening its folder again brings it back.

use althar_domain::{AggregateType, AttentionState, NodeAttemptState, PlanState, RunState};
use althar_record::json::Json;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::states::plans::{PlanFact, move_plan_from};
use althar_record::states::runs::move_run;
use althar_record::states::{Move, MoveFrom};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::ActError;
use althar_rt_store::reads::rows;
use futures_util::future::BoxFuture;

use super::{By, there};

/// What the person's work runs on this computer, which the layers above this one start: agents' sessions, what a project
/// launches, terminals. Told as what it runs for goes, it stops it.
pub trait Going: Send + Sync {
    /// Stops all of a project's that is removed: the agents on `threads`, and what it launched and had open. It never
    /// fails: what can't be stopped is logged.
    fn project_removed(&self, project_id: String, threads: Vec<String>) -> BoxFuture<'static, ()>;
}

/// A runtime that starts nothing has nothing to stop.
#[derive(Clone, Copy, Debug, Default)]
pub struct NothingGoes;

impl Going for NothingGoes {
    fn project_removed(&self, _: String, _: Vec<String>) -> BoxFuture<'static, ()> {
        Box::pin(std::future::ready(()))
    }
}

/// Whose moves these are.
const BY: &str = "Projects.remove";

fn ids(writing: &Writing<'_>, query: &'static str, of: &str) -> Result<Vec<String>, ActError> {
    writing
        .read(|connection| rows(connection, query, [of], |row| row.get(0)).map_err(ActError::from))
}

impl By<'_> {
    /// Removes a project from Althar, with what it still had going on: the threads agents may still be on, for the caller
    /// to stop.
    pub fn remove(&self, writing: &Writing<'_>, project_id: &str) -> Result<Vec<String>, ActError> {
        writing.read(|connection| there(connection, project_id).map_err(ActError::from))?;
        let at = writing.timestamp()?;
        self.decline_plans(writing, project_id, &at)?;
        self.withdraw_calls(writing, project_id)?;
        self.cancel_runs(writing, project_id, &at)?;
        let columns = set!("projects"; "archived_at" => at);
        let revision = writing.change(project_id, &columns)?;
        writing.record(&Fact {
            project_id: Some(project_id),
            aggregate_type: AggregateType::Project,
            aggregate_id: project_id,
            revision,
            kind: "project.removed",
            payload: Json::Fields(Vec::new()),
            actor_id: &self.instance.person_id,
            command_id: self.command_id,
        })?;
        ids(
            writing,
            "SELECT DISTINCT thread_id FROM provider_sessions WHERE project_id = ?1",
            project_id,
        )
    }

    /// Nothing it planned starts: each plan still proposed is declined, its countdown with it.
    fn decline_plans(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        at: &str,
    ) -> Result<(), ActError> {
        let proposed = "SELECT id FROM task_plans WHERE project_id = ?1 AND state = 'proposed'";
        for plan in ids(writing, proposed, project_id)? {
            let decline = MoveFrom {
                from: &[PlanState::Proposed],
                edge: Move {
                    to: PlanState::Declined,
                    set: set!("task_plans"; "starts_at" => None::<String>, "decided_at" => at.to_owned()),
                    by: BY,
                },
            };
            let fact = PlanFact {
                project_id,
                kind: "task_plan.declined",
                actor_id: &self.instance.person_id,
                command_id: None,
            };
            move_plan_from(writing, &plan, decline, fact)?;
        }
        Ok(())
    }

    /// Its calls go: there is no one left to answer them.
    fn withdraw_calls(&self, writing: &Writing<'_>, project_id: &str) -> Result<(), ActError> {
        let open = "SELECT id FROM attention_requests WHERE project_id = ?1 AND state = 'open'";
        for call in ids(writing, open, project_id)? {
            let withdraw = Move {
                to: AttentionState::Withdrawn,
                set: set!("attention_requests";),
                by: BY,
            };
            let revision = move_attention(writing, &call, withdraw)?;
            writing.record(&Fact {
                project_id: Some(project_id),
                aggregate_type: AggregateType::AttentionRequest,
                aggregate_id: &call,
                revision,
                kind: "attention_request.withdrawn",
                payload: Json::Fields(Vec::new()),
                actor_id: &self.instance.person_id,
                command_id: None,
            })?;
        }
        Ok(())
    }

    /// Its runs end, cancelled, with the steps they were on: no step is told to carry on, or handed to another agent.
    fn cancel_runs(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        at: &str,
    ) -> Result<(), ActError> {
        let live = "SELECT id FROM runs WHERE project_id = ?1 AND state IN ('admitted', 'running', 'suspended')";
        for run in ids(writing, live, project_id)? {
            let attempts = "SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
              WHERE e.run_id = ?1 AND a.state IN ('ready', 'admitted', 'running', 'waiting_attention', 'verifying', 'held', 'reconciling')";
            for attempt in ids(writing, attempts, &run)? {
                // One held is held no longer: the TypeScript keeps why, which the row refuses, so such a project can't be removed.
                let cancel = Move {
                    to: NodeAttemptState::Cancelled,
                    set: set!("node_attempts"; "ended_at" => at.to_owned(), "hold_reason" => None::<String>),
                    by: BY,
                };
                move_attempt(writing, &attempt, cancel)?;
            }
            let on = "SELECT id FROM run_attempts WHERE run_id = ?1 AND state = 'active'";
            for one in ids(writing, on, &run)? {
                let columns = set!("run_attempts"; "state" => "cancelled".to_owned(), "ended_at" => at.to_owned());
                writing.change(&one, &columns)?;
            }
            let on = "SELECT id FROM workflow_executions WHERE run_id = ?1 AND state = 'running'";
            for one in ids(writing, on, &run)? {
                let columns = set!("workflow_executions"; "state" => "cancelled".to_owned(), "ended_at" => at.to_owned());
                writing.change(&one, &columns)?;
            }
            let cancel = Move {
                to: RunState::Cancelled,
                set: set!("runs"; "ended_at" => at.to_owned()),
                by: BY,
            };
            let revision = move_run(writing, &run, cancel)?;
            writing.record(&Fact {
                project_id: Some(project_id),
                aggregate_type: AggregateType::Run,
                aggregate_id: &run,
                revision,
                kind: "run.cancelled",
                payload: fields! { "projectRemoved" => true },
                actor_id: &self.instance.person_id,
                command_id: None,
            })?;
        }
        Ok(())
    }
}
