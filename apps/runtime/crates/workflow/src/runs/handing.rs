//! The person hands a step held for a usage limit to another agent, on the account and model they picked, without waiting for the
//! reset (`handOverHeld`, packages/runtime/src/workflow/runs/recovery.ts): as answering its call would, had the project asked.
//! Its hold ends where it is read, so the reset doesn't bring it back too. A lead's step takes a place among the agents at work
//! on this computer as the work of a task under way: without one it waits its turn in Up next, after a restart too, and carries
//! on as handed once one frees. One that can't start then needs the person.

use althar_domain::{AggregateType, NodeAttemptState};
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Envelope, Writing, fields, set};
use althar_rt_read::standing::line::queue::Order;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::carrying::{Carrying, Picked, StepAnswer};
use super::record::{Run, current_run};
use super::resuming::ResumingThere;
use super::service::Runs;
use super::stuck_info::{On, StepKind, StuckInfo};
use super::tools::refuses;
use crate::busy::{Entering, Hold};

/// A run's step held for a usage limit.
struct Held {
    run: Run,
    attempt: String,
    node: String,
    round: i64,
    /// Whose limit it waits for.
    held_for: Option<String>,
}

fn held_on(connection: &Connection, task_id: &str) -> Result<Option<Held>, ReadError> {
    let Some(run) = current_run(connection, task_id)? else {
        return Ok(None);
    };
    let held = "SELECT a.id, n.node_key, n.iteration, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        WHERE n.execution_id = ?1 AND a.state = 'held' AND a.hold_reason = 'usage_limit' ORDER BY a.admitted_at DESC LIMIT 1";
    type Row = (String, String, i64, Option<String>);
    let held: Option<Row> = first(connection, held, [&run.execution], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    Ok(held.map(|(attempt, node, round, output)| {
        let hold = output.and_then(|output| Json::parse(&output).ok());
        let held_for = hold.and_then(|hold| hold.text_of("heldFor").map(str::to_owned));
        Held {
            run,
            attempt,
            node,
            round,
            held_for,
        }
    }))
}

/// How a hold ended.
enum Released {
    /// Its lead's step has a place, held until its lead is on it.
    Now(Hold),
    /// It waits for one.
    Waits,
    /// The reset, or the person's stop, came first.
    Gone,
}

/// Ends the hold, read where it is written: whether it was one still. Who it goes to stays with it until they have started, so
/// a restart hands it on still.
fn releases(
    writing: &Writing<'_>,
    held: &Held,
    (said, answer, place): (&Envelope, &Json, &Json),
    resuming: &ResumingThere,
) -> Result<bool, ActError> {
    let still: Option<(String, Option<String>)> = writing.read(|connection| {
        let still = "SELECT state, hold_reason FROM node_attempts WHERE id = ?1";
        let row = first(connection, still, [&held.attempt], |row| {
            Ok((row.get(0)?, row.get(1)?))
        });
        row.map_err(ActError::from)
    })?;
    let waits =
        still.is_some_and(|(state, why)| state == "held" && why.as_deref() == Some("usage_limit"));
    // Its worker is starting who it was held for already.
    let waits = waits && !resuming.is_resuming(&held.attempt);
    if !waits || !held.run.reads_going(writing)? {
        return Ok(false);
    }
    let kept = fields! { "place" => place.clone(), "since" => writing.timestamp()? };
    let admitted = Move {
        to: NodeAttemptState::Admitted,
        set: set!("node_attempts"; "hold_reason" => None::<String>, "output" => kept.text()),
        by: "runRecovery.handOverHeld",
    };
    let revision = move_attempt(writing, &held.attempt, admitted)?;
    writing.record(&althar_record::Fact {
        project_id: Some(&held.run.project),
        aggregate_type: AggregateType::NodeAttempt,
        aggregate_id: &held.attempt,
        revision,
        kind: "node_attempt.admitted",
        payload: fields! {
            "node" => held.node.as_str(),
            "iteration" => held.round,
            "handedTo" => answer.clone(),
        },
        actor_id: &said.actor_id,
        command_id: Some(&said.command_id),
    })?;
    Ok(true)
}

impl Runs {
    /// Hands a task's step held for a usage limit to the agent picked. Refused where none of it is held so, or the account
    /// picked isn't one of the agent's own.
    pub async fn hand_over_held(
        &self,
        said: Envelope,
        task_id: &str,
        picked: Picked,
    ) -> Result<(), ActError> {
        let inner = &self.0;
        let (task, account) = (task_id.to_owned(), picked.account_id.clone());
        let read = inner.read(move |connection| {
            let held = held_on(connection, &task)?;
            let owner: Option<String> = match &account {
                None => None,
                Some(account) => {
                    let owner =
                        "SELECT agent_id FROM agent_accounts WHERE id = ?1 AND removed_at IS NULL";
                    first(connection, owner, [account], |row| row.get(0))?
                }
            };
            Ok((held, owner))
        });
        let (held, owner) = read.await?;
        let held = held.ok_or(ActError::from(ErrorCode::NotHeld))?;
        if let Some(account) = &picked.account_id
            && owner.as_deref() != Some(&picked.agent_id)
        {
            return Err(ActError::not_found("account", account));
        }
        let step = StepKind::of(&held.node).unwrap_or(StepKind::Implement);
        let on = On {
            step,
            round: held.round,
            agent_id: held.held_for.as_deref(),
        };
        let info = StuckInfo::new(on, "usage_limit", None);
        let answer = StepAnswer::Retry(picked);
        let of = (held.run.project.as_str(), held.run.task.as_str());
        if let Some(why) = inner.unfit_there(of, step, &answer).await? {
            return Err(refuses(why));
        }
        let place = fields! {
            "how" => "handed",
            "info" => info.json().clone(),
            "answer" => answer.json(),
        };
        let (run, attempt) = (held.run.clone(), held.attempt.clone());
        let (admits, by, to) = (inner.own(), said.clone(), answer.json());
        let resuming = inner.resuming_there.clone();
        let released = inner.write(move |writing| {
            let asked = Entering {
                order: Order::Underway,
                ..Entering::first(&held.run.task)
            };
            let room = admits.enter(writing, &asked)?;
            if !releases(writing, &held, (&by, &to, &place), &resuming)? {
                return Ok(Released::Gone);
            }
            let Some(room) = room else {
                // Admitted only to be held again at once, for a place this time.
                let admitting = admits.admitting();
                admitting.wait_for_place(writing, &held.run, &held.attempt, place, None)?;
                return Ok(Released::Waits);
            };
            Ok(Released::Now(room))
        });
        match released.await? {
            Released::Gone => return Err(ErrorCode::NotHeld.into()),
            Released::Waits => inner.busy.wake(),
            Released::Now(_place) => {
                let carrying = Carrying::of(answer, said, None);
                let carried: BoxFuture<'_, _> =
                    Box::pin(inner.carries_on(&run, Some(&attempt), &info, carrying.clone()));
                if let Err(error) = carried.await {
                    let asks = inner.answered_not_started(&run, &attempt, (&info, carrying), error);
                    asks.await?;
                }
            }
        }
        inner.touched(&run).await
    }
}
