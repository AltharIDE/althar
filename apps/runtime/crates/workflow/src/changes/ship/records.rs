//! A run as its Ship's steps write it (`currentRun`, `admit`, `ended`, `ends`, `result`, `stuckAsked`, `unstuck`,
//! packages/runtime/src/workflow/runs/runs.ts): its one step Althar does itself, publishing, begun, over, or waiting on the
//! person. What a stop or another attempt took over meanwhile is left as it is.

use althar_domain::{AggregateType, NodeAttemptState, RunState, kinds};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::attention::open_attention;
use althar_record::states::node_attempts::{Admitted, admit_attempt, move_attempt, reopen_attempt};
use althar_record::states::{Move, MoveFrom};
use althar_record::{Writing, fields, set, sql};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::Content;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::parameters::{Ship, plan_of};
pub(super) use crate::runs::admission::Attempt;
pub(super) use crate::runs::record::{Run, current_run};
pub(super) use crate::runs::steps::attempt_state;

/// The step a Ship ends with.
pub(super) const PUBLISH: &str = "publish";

/// The states an attempt not over yet is in.
pub(super) const UNENDED: [NodeAttemptState; 4] = [
    NodeAttemptState::Admitted,
    NodeAttemptState::Running,
    NodeAttemptState::Held,
    NodeAttemptState::WaitingAttention,
];

impl Run {
    /// Its plan as it has it now, whose parts may have changed since it was admitted.
    pub fn plan(&self, connection: &Connection) -> Result<Json, ReadError> {
        let kept = "SELECT parameters FROM runs WHERE id = ?1";
        let kept: Option<String> = first(connection, kept, [&self.id], |row| row.get(0))?;
        plan_of(&kept.unwrap_or_default())
    }

    /// The folders a Ship's review reads: those it was admitted with, as ones added later wait for the next Ship. None for all of
    /// its task's.
    pub fn reviews_only(&self, connection: &Connection) -> Result<Option<Vec<String>>, ReadError> {
        let Some(ship) = self.ship(connection)? else {
            return Ok(None);
        };
        let admitted = ship.heads.as_ref();
        let admitted =
            admitted.map(|heads| heads.iter().map(|(folder, _)| folder.clone()).collect());
        Ok(admitted.or(ship.only))
    }

    /// The Ship it is, as it has it now; none where it is no Ship's.
    pub(super) fn ship(&self, connection: &Connection) -> Result<Option<Ship>, ReadError> {
        Ok(Ship::of(&self.plan(connection)?))
    }

    /// Says a line in its task's thread.
    pub fn note(&self, writing: &Writing<'_>, note: (&str, &str)) -> Result<(), ActError> {
        let (severity, title) = note;
        let said = content!(Notice;
            "source" => "runtime",
            "severity" => severity,
            "title" => title,
            "description" => None::<String>,
        );
        self.say(writing, &said)
    }

    /// Sets something of its Ship, at a path in its parameters.
    pub fn sets(&self, writing: &Writing<'_>, at: &str, value: &Json) -> Result<(), ActError> {
        writing.run(
            sql!(
                "UPDATE runs SET parameters = json_set(parameters, ?1, json(?2)), revision = revision + 1 WHERE id = ?3"
            ),
            (at, value.text(), &self.id),
        )?;
        Ok(())
    }

    /// Begins its publishing, a new attempt at it; none where it isn't going any more.
    pub fn publishes(
        &self,
        writing: &Writing<'_>,
        actor: &str,
        end: Option<&str>,
    ) -> Result<Option<Attempt>, ActError> {
        if !self.reads_going(writing)? {
            return Ok(None);
        }
        let at = writing.timestamp()?;
        let existing: Option<String> = writing.read(|connection| {
            let node =
                "SELECT id FROM nodes WHERE execution_id = ?1 AND node_key = ?2 AND iteration = 0";
            first(connection, node, [&self.execution, PUBLISH], |row| {
                row.get(0)
            })
            .map_err(ActError::from)
        })?;
        let node = match existing {
            Some(node) => {
                writing.change(&node, &set!("nodes"; "state" => "running".to_owned()))?;
                node
            }
            None => {
                let node = writing.id::<kinds::Node>()?;
                let config = fields! { "end" => end, "ships" => true };
                writing.insert(&set!("nodes";
                    "id" => node.clone(),
                    "project_id" => self.project.clone(),
                    "execution_id" => self.execution.clone(),
                    "node_key" => PUBLISH.to_owned(),
                    "iteration" => 0,
                    // What Althar does itself, outside, is an integration node; the rest is an agent's.
                    "type" => "integration".to_owned(),
                    "added_in_revision" => 1,
                    "config" => config.text(),
                    "state" => "running".to_owned(),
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
                project_id: &self.project,
                node_id: &node,
                attempt_number: before.unwrap_or_default() + 1,
                run_attempt_id: &self.attempt,
                input: "{}",
                admitted_at: &at,
            },
        )?;
        let of = |revision| (AggregateType::NodeAttempt, id.as_str(), revision);
        let payload = fields! { "node" => PUBLISH, "iteration" => 0 };
        self.record(writing, actor, of(1), ("node_attempt.admitted", payload))?;
        let begin = Move {
            to: NodeAttemptState::Running,
            set: set!("node_attempts"; "started_at" => writing.timestamp()?),
            by: "runShipping.shipEnding",
        };
        let revision = move_attempt(writing, &id, begin)?;
        self.record(
            writing,
            actor,
            of(revision),
            ("node_attempt.running", fields! {}),
        )?;
        Ok(Some(Attempt { id, node }))
    }

    /// Its publishing went, and it is over with it, in one write. Whether it is: one stopped, or gone on from, meanwhile isn't.
    pub fn succeeds(
        &self,
        writing: &Writing<'_>,
        actor: &str,
        attempt: &Attempt,
        output: &Json,
        said: Option<&Content>,
    ) -> Result<bool, ActError> {
        let still = self.state_of(writing, &attempt.id)?.as_deref() == Some("running");
        if !still || !self.reads_going(writing)? {
            if let Some(said) = said {
                self.say(writing, said)?;
            }
            return Ok(false);
        }
        let ended = Move {
            to: NodeAttemptState::Succeeded,
            set: set!("node_attempts"; "output" => output.text(), "ended_at" => writing.timestamp()?),
            by: "Runs.ended",
        };
        let revision = move_attempt(writing, &attempt.id, ended)?;
        writing.change(
            &attempt.node,
            &set!("nodes"; "state" => "succeeded".to_owned()),
        )?;
        let of = (AggregateType::NodeAttempt, attempt.id.as_str(), revision);
        self.record(
            writing,
            actor,
            of,
            ("node_attempt.succeeded", output.clone()),
        )?;
        self.unstuck(writing, actor)?;
        if let Some(said) = said {
            self.say(writing, said)?;
        }
        self.ends(writing, actor, RunState::Succeeded)?;
        Ok(true)
    }

    /// Ends an attempt the person, or Althar as it starts again, goes on from: whether it was still to be ended.
    pub fn goes_on_from(
        &self,
        writing: &Writing<'_>,
        actor: &str,
        attempt: &Attempt,
        (to, output): (NodeAttemptState, Json),
    ) -> Result<bool, ActError> {
        if !self.reads_going(writing)? {
            return Ok(false);
        }
        let edge = Move {
            to,
            set: set!("node_attempts";
                "hold_reason" => None::<String>,
                "output" => output.text(),
                "ended_at" => writing.timestamp()?,
            ),
            by: "runRecovery.carryOn",
        };
        let ending = MoveFrom {
            from: &UNENDED,
            edge,
        };
        let moved =
            althar_record::states::node_attempts::move_attempt_from(writing, &attempt.id, ending)?;
        let Some(revision) = moved else {
            return Ok(false);
        };
        let state = to.as_str();
        writing.change(&attempt.node, &set!("nodes"; "state" => state.to_owned()))?;
        let kind = match to {
            NodeAttemptState::Failed => "node_attempt.failed",
            _ => "node_attempt.cancelled",
        };
        let of = (AggregateType::NodeAttempt, attempt.id.as_str(), revision);
        self.record(writing, actor, of, (kind, output))?;
        Ok(true)
    }

    /// Its publishing needs the person: its attempt waits on them, and a call in the task says why. A run has one such call
    /// open at a time, and one stopped, or gone on from, asks nothing.
    pub fn asks(
        &self,
        writing: &Writing<'_>,
        (system, person): (&str, &str),
        attempt: &Attempt,
        why: &Json,
    ) -> Result<(), ActError> {
        let open: Option<i64> = writing.read(|connection| {
            let open = "SELECT 1 FROM attention_requests WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open' LIMIT 1";
            first(connection, open, [&self.task], |row| row.get(0)).map_err(ActError::from)
        })?;
        if open.is_some() || !self.reads_going(writing)? {
            return Ok(());
        }
        const BY: &str = "Runs.stuckAsked";
        let state = self.state_of(writing, &attempt.id)?;
        let state = state.as_deref().unwrap_or_default();
        let revision = if state == "failed" {
            reopen_attempt(writing, &attempt.id, BY)?
        } else if UNENDED.iter().any(|one| one.as_str() == state) {
            let waits = Move {
                to: NodeAttemptState::WaitingAttention,
                set: set!("node_attempts"; "hold_reason" => None::<String>),
                by: BY,
            };
            Some(move_attempt(writing, &attempt.id, waits)?)
        } else {
            None
        };
        let Some(revision) = revision else {
            return Ok(());
        };
        let of = (AggregateType::NodeAttempt, attempt.id.as_str(), revision);
        let waits = ("node_attempt.waiting_attention", why.clone());
        self.record(writing, system, of, waits)?;
        let id = writing.id::<kinds::AttentionRequest>()?;
        let call = set!("attention_requests";
            "id" => id.clone(),
            "project_id" => self.project.clone(),
            "task_id" => self.task.clone(),
            "node_attempt_id" => attempt.id.clone(),
            "kind" => "stuck".to_owned(),
            "addressee_actor_id" => person.to_owned(),
            "payload" => why.text(),
            "created_at" => writing.timestamp()?,
        );
        open_attention(writing, call, BY)?;
        let of = (AggregateType::AttentionRequest, id.as_str(), 1);
        let opened = ("attention_request.opened", why.clone());
        self.record(writing, system, of, opened)?;
        touch_card(writing, &self.task)
    }
}
