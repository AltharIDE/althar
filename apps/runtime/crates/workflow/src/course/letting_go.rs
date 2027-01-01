//! What waits on a task let go as it settles (`letGo`, `suspend`, packages/runtime/src/workflow/tasks/tasks.ts): its plans
//! that haven't started declined, its calls withdrawn, its goal paused, its run suspended rather than ended, and what its
//! branches held for Ship held no more. Each in the transaction that settles it.

use althar_domain::{AggregateType, AttentionState, NodeAttemptState, PlanState, RunState};
use althar_record::json::Json;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::states::plans::{PlanFact, move_plan_from};
use althar_record::states::runs::move_run;
use althar_record::states::{Move, MoveFrom};
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_place::policy::questions::touch_question;
use althar_rt_sessions::goals::rounds::pause_task_goal;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, ReadError};

/// Why a task is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    Stopped,
    Abandoned,
}

impl Why {
    fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Abandoned => "abandoned",
        }
    }
}

/// A task let go, by whose command.
pub(super) struct LettingGo<'a> {
    pub writing: &'a Writing<'a>,
    pub task_id: &'a str,
    pub project_id: &'a str,
    pub said: &'a Envelope,
    pub why: Why,
}

impl LettingGo<'_> {
    fn ids(&self, query: &'static str, of: &str) -> Result<Vec<String>, ActError> {
        let read = |connection: &_| rows(connection, query, [of], |row| row.get(0));
        self.writing
            .read(|connection| read(connection).map_err(ActError::from))
    }

    fn record(
        &self,
        of: (AggregateType, &str, i64),
        kind: &'static str,
        payload: Json,
    ) -> Result<(), ActError> {
        let (aggregate_type, aggregate_id, revision) = of;
        self.writing.record(&Fact {
            project_id: Some(self.project_id),
            aggregate_type,
            aggregate_id,
            revision,
            kind,
            payload,
            actor_id: &self.said.actor_id,
            command_id: Some(&self.said.command_id),
        })?;
        Ok(())
    }

    /// All of it.
    pub fn go(&self) -> Result<(), ActError> {
        let at = self.writing.timestamp()?;
        self.decline_plans(&at)?;
        let open = "SELECT id FROM attention_requests WHERE task_id = ?1 AND state = 'open'";
        for call in self.ids(open, self.task_id)? {
            self.withdraw(&call, "Tasks.letGo")?;
        }
        pause_task_goal(self.writing, self.task_id)?;
        self.suspend(&at)
    }

    /// Its run alone, as the person stops it: what its steps wait for them with, and what its agents asked, are withdrawn, as
    /// nothing runs to be answered. An agent asking outside a run too.
    pub fn stop(&self) -> Result<(), ActError> {
        let at = self.writing.timestamp()?;
        let waiting = "SELECT id FROM attention_requests WHERE task_id = ?1 AND kind IN ('stuck', 'question') AND state = 'open'";
        for call in self.ids(waiting, self.task_id)? {
            self.withdraw(&call, "Tasks.suspend")?;
        }
        self.suspend(&at)
    }

    /// Its plan doesn't start: declined, its countdown with it; and one its start had accepted, but made no run of yet.
    fn decline_plans(&self, at: &str) -> Result<(), ActError> {
        let waiting = "SELECT id FROM task_plans p WHERE p.task_id = ?1
              AND (p.state = 'proposed' OR (p.state = 'accepted' AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.plan_id = p.id)))";
        for plan in self.ids(waiting, self.task_id)? {
            let decline = MoveFrom {
                from: &[PlanState::Proposed, PlanState::Accepted],
                edge: Move {
                    to: PlanState::Declined,
                    set: set!("task_plans"; "starts_at" => None::<String>, "decided_at" => at.to_owned()),
                    by: "Tasks.letGo",
                },
            };
            let fact = PlanFact {
                project_id: self.project_id,
                kind: "task_plan.declined",
                actor_id: &self.said.actor_id,
                command_id: Some(&self.said.command_id),
            };
            move_plan_from(self.writing, &plan, decline, fact)?;
        }
        Ok(())
    }

    /// A call goes: there is nothing left to answer it for.
    fn withdraw(&self, call: &str, by: &'static str) -> Result<(), ActError> {
        let withdraw = Move {
            to: AttentionState::Withdrawn,
            set: set!("attention_requests";),
            by,
        };
        let revision = move_attention(self.writing, call, withdraw)?;
        self.record(
            (AggregateType::AttentionRequest, call, revision),
            "attention_request.withdrawn",
            Json::Fields(Vec::new()),
        )?;
        touch_question(self.writing, call)
    }

    /// Suspends its run, if it runs: each attempt it was on is cut short, marked stopped, and its run attempt interrupted. A
    /// run already suspended has whatever started since cut short too. Its calls are withdrawn already.
    fn suspend(&self, at: &str) -> Result<(), ActError> {
        let run: Option<(String, String)> = self.writing.read(|connection| {
            let last = "SELECT id, state FROM runs WHERE task_id = ?1 AND state IN ('running', 'suspended')
            ORDER BY created_at DESC LIMIT 1";
            first(connection, last, [self.task_id], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(ActError::from)
        })?;
        let Some((run, state)) = run else {
            return Ok(());
        };
        self.cut_short(&run, at)?;
        let on = "SELECT id FROM run_attempts WHERE run_id = ?1 AND state = 'active'";
        for attempt in self.ids(on, &run)? {
            let columns = set!("run_attempts"; "state" => "interrupted".to_owned(), "ended_at" => at.to_owned());
            self.writing.change(&attempt, &columns)?;
        }
        if state != "running" {
            return Ok(());
        }
        let suspend = Move {
            to: RunState::Suspended,
            set: set!("runs";),
            by: "Tasks.suspend",
        };
        let revision = move_run(self.writing, &run, suspend)?;
        self.record(
            (AggregateType::Run, &run, revision),
            "run.suspended",
            fields! { "why" => self.why.as_str() },
        )
    }

    fn cut_short(&self, run: &str, at: &str) -> Result<(), ActError> {
        let attempts: Vec<(String, String, Option<String>)> = self.writing.read(|connection| {
            let on = "SELECT a.id, a.node_id, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            JOIN workflow_executions e ON e.id = n.execution_id
            WHERE e.run_id = ?1 AND a.state IN ('ready', 'admitted', 'running', 'waiting_attention', 'verifying', 'held', 'reconciling')";
            let row = |row: &althar_record::rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?));
            rows(connection, on, [run], row).map_err(ActError::from)
        })?;
        for (attempt, node, output) in attempts {
            let cancel = Move {
                to: NodeAttemptState::Cancelled,
                set: set!("node_attempts";
                    "hold_reason" => None::<String>,
                    "output" => stopped_output(output.as_deref())?,
                    "ended_at" => at.to_owned()),
                by: "Tasks.suspend",
            };
            let revision = move_attempt(self.writing, &attempt, cancel)?;
            self.writing
                .change(&node, &set!("nodes"; "state" => "cancelled".to_owned()))?;
            self.record(
                (AggregateType::NodeAttempt, &attempt, revision),
                "node_attempt.cancelled",
                fields! { "stopped" => true, "why" => self.why.as_str() },
            )?;
        }
        Ok(())
    }
}

/// What a stopped attempt kept of its output, with the mark that stopping cut it short.
fn stopped_output(output: Option<&str>) -> Result<String, ActError> {
    let unreadable = |error| ReadError::unreadable("a step’s output", error);
    let mut kept = Json::parse(output.unwrap_or("{}")).map_err(unreadable)?;
    if kept.fields().is_none() {
        kept = Json::Fields(Vec::new());
    }
    kept.set_before("stopped", true, &[]);
    Ok(kept.text())
}

/// Lets go of the task's holds for Ship, left on its branches as it settled (`leaveHolds`, workflow/changes/shipping.ts), or
/// of `only` one folder's (`releaseHolds`). One that settles has its card read again though it held nothing.
pub(crate) fn release_holds(
    writing: &Writing<'_>,
    instance: &Instance,
    task_id: &str,
    only: Option<&str>,
) -> Result<(), ActError> {
    let folders: Vec<(String, String, bool)> = writing.read(|connection| {
        let here = "SELECT id, project_id, held_at IS NOT NULL FROM folders WHERE task_id = ?1
                AND device_id = ?2 AND access = 'write' AND (?3 IS NULL OR id = ?3)";
        let row =
            |row: &althar_record::rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?));
        rows(connection, here, (task_id, &instance.device_id, only), row).map_err(ActError::from)
    })?;
    for (folder, project_id, held) in &folders {
        if !held {
            continue;
        }
        let revision = writing.change(folder, &set!("folders"; "held_at" => None::<String>))?;
        writing.record(&Fact {
            project_id: Some(project_id),
            aggregate_type: AggregateType::Folder,
            aggregate_id: folder,
            revision,
            kind: "folder.hold_left",
            payload: Json::Fields(Vec::new()),
            actor_id: &instance.system_id,
            command_id: None,
        })?;
    }
    if only.is_none() || !folders.is_empty() {
        touch_card(writing, task_id)?;
    }
    Ok(())
}
