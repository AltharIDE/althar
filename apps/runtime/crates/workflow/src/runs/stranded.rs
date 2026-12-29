//! The Ships nothing would carry on, put right as Althar starts (packages/runtime/src/workflow/runs/strandedShips.ts). A task
//! is open while a Ship of it is under way, as what waits for a place, a reset or the connection is only looked at on a task
//! that isn't settled. An Althar before DEV-362 left a merged task done as its Ship began, so a review of it that had to wait
//! was never started, nor ended.

use althar_domain::{AggregateType, AttentionState, NodeAttemptState, RunState, TaskState};
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Params, Row};
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::states::runs::move_run;
use althar_record::states::tasks::move_task;
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_read::standing::waiting;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, ReadError, content};

const BY: &str = "strandedShips.mendStrandedShips";

/// A Ship found under way.
struct Ship {
    run: String,
    task: String,
    project: String,
    thread: String,
    parameters: Json,
    task_state: String,
}

struct Step {
    node_key: String,
    state: String,
    hold_reason: Option<String>,
    output: Option<String>,
    session: Option<String>,
}

/// What a Ship found under way as Althar starts is owed: nothing, or to end, or to go on, its task open, `kept` here once
/// reviewed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mend {
    Nothing,
    End,
    GoOn { kept: bool },
}

/// One with no step yet, Althar having stopped between admitting it and its first step, has nothing to carry on: it ends, on
/// an open task too. The rest are put right only on a done task, where an Althar before DEV-362 left them. One at work as
/// Althar stopped goes on as it was asked. One waiting to begin ends: nothing of it is lost, and it may have been asked for
/// long ago. One waiting to go on (after a restart, back from a limit, or its lead to settle what its review found) keeps what
/// it did.
fn mend_of(task_state: &str, steps: &[Step]) -> Mend {
    if steps.is_empty() {
        return Mend::End;
    }
    if task_state != TaskState::Done.as_str() {
        return Mend::Nothing;
    }
    let held = |step: &&Step| step.state == "held" && step.node_key != "publish";
    let Some(held) = steps.iter().find(held) else {
        return Mend::GoOn { kept: false };
    };
    // Only a step that was let in is carried on after a restart; a hold for a limit says no such thing, but keeps its session.
    let restarted = held.hold_reason.as_deref() == Some("machine_busy")
        && waiting(held.output.as_deref()).0 == "restart";
    match steps.len() > 1 || held.session.is_some() || restarted {
        true => Mend::GoOn { kept: true },
        false => Mend::End,
    }
}

/// The Ships under way. Only a Ship: a plan's own run may stay under way on a task the person settled, for its lead to be
/// written to again.
fn under_way(connection: &Connection) -> Result<Vec<Ship>, ReadError> {
    let running = rows(
        connection,
        "SELECT r.id, r.task_id, r.project_id, t.id AS thread_id, r.parameters, k.state AS task_state
      FROM runs r JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = r.project_id
      JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE r.state = 'running' AND k.state IN ('open', 'done') AND p.archived_at IS NULL",
        [],
        |row| {
            let parameters: String = row.get(4)?;
            Ok(Ship {
                run: row.get(0)?,
                task: row.get(1)?,
                project: row.get(2)?,
                thread: row.get(3)?,
                parameters: Json::parse(&parameters).unwrap_or(Json::Null),
                task_state: row.get(5)?,
            })
        },
    )?;
    let ships = running.into_iter();
    Ok(ships
        .filter(|run| run.parameters.get("ships").is_some())
        .collect())
}

fn steps_of(connection: &Connection, run: &str) -> Result<Vec<Step>, ReadError> {
    rows(
        connection,
        "SELECT n.node_key, a.state, a.hold_reason, a.output, a.provider_session_id AS session_id FROM node_attempts a
              JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
              WHERE e.run_id = ?1 ORDER BY a.admitted_at, a.rowid",
        [run],
        |row| {
            Ok(Step {
                node_key: row.get(0)?,
                state: row.get(1)?,
                hold_reason: row.get(2)?,
                output: row.get(3)?,
                session: row.get(4)?,
            })
        },
    )
}

/// Puts them right before any step is carried on. What ends sends nothing: its task stays as it is and its commits stay held
/// on the branch, for the person's next Ship. What goes on after a wait of unknown length only finishes its review: nothing
/// goes up that the person asked for too long ago to expect. With no runtime to carry a Ship's steps on (`carries_on`), what
/// would go on is left as it is, for one that does.
pub async fn mend_stranded_ships(ledger: &Ledger, instance: &Instance, carries_on: bool) {
    let found = ledger.write(None, |writing| {
        writing.read(|connection| under_way(connection).map_err(ActError::from))
    });
    let found = match found.await {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!(%error, "Could not read which Ships were under way as Althar stopped");
            return;
        }
    };
    for ship in found {
        let system = instance.system_id.clone();
        let mending = move |writing: &Writing<'_>| {
            let mending = Mending {
                writing,
                ship: &ship,
                system: &system,
            };
            mending.mend(carries_on)
        };
        // One that can't be put right is left as it is, and the rest go on.
        if let Err(error) = ledger.write(None, mending).await {
            tracing::warn!(%error, "Could not put right a Ship nothing would carry on");
        }
    }
}

struct Mending<'a> {
    writing: &'a Writing<'a>,
    ship: &'a Ship,
    system: &'a str,
}

impl Mending<'_> {
    fn mend(&self, carries_on: bool) -> Result<(), ActError> {
        let ship = self.ship;
        let steps = self
            .writing
            .read(|connection| steps_of(connection, &ship.run).map_err(ActError::from))?;
        match mend_of(&ship.task_state, &steps) {
            Mend::Nothing => return Ok(()),
            Mend::End => {
                self.retire()?;
                let said = match steps.is_empty() {
                    true => "A Ship cut short as Althar stopped has ended. Nothing went up.",
                    false => "A Ship left waiting on this task has ended. Nothing went up.",
                };
                self.say(
                    said,
                    "Anything it was to send is still on the branch. Ship again if it should go up.",
                )?;
            }
            Mend::GoOn { .. } if !carries_on => return Ok(()),
            Mend::GoOn { kept } => {
                if kept {
                    self.keep_here()?;
                }
                self.reopen()?;
            }
        }
        touch_card(self.writing, &ship.task)
    }

    fn say(&self, title: &str, description: &str) -> Result<(), ActError> {
        let notice = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
            "description" => description,
        );
        let at = At::of(&self.ship.project, &self.ship.thread);
        add_item(self.writing, &at, &notice).map(|_| ())
    }

    fn record(
        &self,
        (aggregate_type, aggregate_id, revision): (AggregateType, &str, i64),
        kind: &'static str,
        payload: Json,
    ) -> Result<(), ActError> {
        self.writing.record(&Fact {
            project_id: Some(&self.ship.project),
            aggregate_type,
            aggregate_id,
            revision,
            kind,
            payload,
            actor_id: self.system,
            command_id: None,
        })?;
        Ok(())
    }

    /// Kept here, as where a task comes to stay here as it ships, and no other change ships after it. One that only reviews
    /// sends nothing anyway.
    fn keep_here(&self) -> Result<(), ActError> {
        let mut parameters = self.ship.parameters.clone();
        let Some(ships) = parameters.get_mut("ships") else {
            return Ok(());
        };
        if matches!(ships.get("reviewOnly"), Some(Json::Bool(true))) {
            return Ok(());
        }
        ships.remove("next");
        ships.set_before("stays", true, &[]);
        let kept = set!("runs"; "parameters" => parameters.text());
        self.writing.change(&self.ship.run, &kept)?;
        self.say(
            "A Ship left waiting on this task finishes its review now. Nothing goes up.",
            "What it was to send stays on the branch. Ship again if it should go up.",
        )
    }

    /// A merged task whose new work ships is open again, until that merges too (`reopenedToShip`).
    fn reopen(&self) -> Result<(), ActError> {
        let task = self.ship.task.as_str();
        let now: Option<String> = self.writing.read(|connection| {
            let state = "SELECT state FROM tasks WHERE id = ?1";
            first(connection, state, [task], |row| row.get(0)).map_err(ActError::from)
        })?;
        if now.as_deref() != Some(TaskState::Done.as_str()) {
            return Ok(());
        }
        let open = Move {
            to: TaskState::Open,
            set: set!("tasks"; "settled_at" => None::<String>),
            by: BY,
        };
        let revision = move_task(self.writing, task, open)?;
        let of = (AggregateType::Task, task, revision);
        self.record(of, "task.reopened", fields! { "shipped" => true })
    }

    /// Ends a run that goes no further, with its steps not over and what they asked the person (`retireRun`).
    fn retire(&self) -> Result<(), ActError> {
        let (writing, run) = (self.writing, self.ship.run.as_str());
        let at = writing.timestamp()?;
        let left: Vec<(String, String, Option<String>)> = self.listed(
            "SELECT a.id, a.node_id, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      JOIN workflow_executions e ON e.id = n.execution_id WHERE e.run_id = ?1
        AND a.state NOT IN ('succeeded', 'failed', 'cancelled', 'superseded')",
            [run],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        for (attempt, node, output) in left {
            let cancel = Move {
                to: NodeAttemptState::Cancelled,
                set: set!("node_attempts";
                    "hold_reason" => None::<String>,
                    "output" => stranded_output(output.as_deref())?,
                    "ended_at" => at.to_owned()),
                by: BY,
            };
            let revision = move_attempt(writing, &attempt, cancel)?;
            writing.change(&node, &set!("nodes"; "state" => "cancelled".to_owned()))?;
            let of = (AggregateType::NodeAttempt, attempt.as_str(), revision);
            let why = fields! { "stopped" => true, "stranded" => true };
            self.record(of, "node_attempt.cancelled", why)?;
        }
        let calls: Vec<String> = self.listed(
            "SELECT id FROM attention_requests WHERE task_id = ?1
      AND state = 'open' AND node_attempt_id IN (SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id WHERE e.run_id = ?2)",
            [&self.ship.task, run],
            |row| row.get(0),
        )?;
        for call in calls {
            let withdraw = Move {
                to: AttentionState::Withdrawn,
                set: set!("attention_requests";),
                by: BY,
            };
            let revision = move_attention(writing, &call, withdraw)?;
            let of = (AggregateType::AttentionRequest, call.as_str(), revision);
            let why = fields! { "stranded" => true };
            self.record(of, "attention_request.withdrawn", why)?;
        }
        let active = "SELECT id FROM run_attempts WHERE run_id = ?1 AND state = 'active'";
        for one in self.listed(active, [run], |row| row.get::<_, String>(0))? {
            let ended = set!("run_attempts"; "state" => "interrupted".to_owned(), "ended_at" => at.to_owned());
            writing.change(&one, &ended)?;
        }
        let executions = "SELECT id FROM workflow_executions WHERE run_id = ?1";
        for one in self.listed(executions, [run], |row| row.get::<_, String>(0))? {
            let ended = set!("workflow_executions"; "state" => "cancelled".to_owned(), "ended_at" => at.to_owned());
            writing.change(&one, &ended)?;
        }
        let cancel = Move {
            to: RunState::Cancelled,
            set: set!("runs"; "ended_at" => at.to_owned()),
            by: BY,
        };
        let revision = move_run(writing, run, cancel)?;
        let of = (AggregateType::Run, run, revision);
        self.record(of, "run.cancelled", fields! { "stranded" => true })
    }

    fn listed<T>(
        &self,
        query: &'static str,
        of: impl Params,
        row: impl FnMut(&Row<'_>) -> althar_record::rusqlite::Result<T>,
    ) -> Result<Vec<T>, ActError> {
        self.writing
            .read(|connection| rows(connection, query, of, row).map_err(ActError::from))
    }
}

/// What a step kept of its output, with the marks that say why it ended.
fn stranded_output(output: Option<&str>) -> Result<String, ActError> {
    let unreadable = |error| ReadError::unreadable("a step’s output", error);
    let mut kept = Json::parse(output.unwrap_or("{}")).map_err(unreadable)?;
    if kept.fields().is_none() {
        kept = Json::Fields(Vec::new());
    }
    kept.set_before("stopped", true, &[]);
    kept.set_before("stranded", true, &[]);
    Ok(kept.text())
}
