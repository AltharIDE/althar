//! A Ship's publishing carried on (`interrupted`, `carryOnAfterRestart`, `answerStuck`, `reopenStuck`,
//! packages/runtime/src/workflow/runs/recovery.ts): by Althar as it starts, where a stop cut it short, or as the person says,
//! where it needed them. Either way what went up already isn't sent again, and only what was shipped goes.

use std::sync::Arc;

use althar_domain::{AggregateType, AttentionState, NodeAttemptState, RunState, kinds};
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::ledger::{Cause, Envelope};
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::decided_from::{DecidedFrom, Sender};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

use super::again::{Again, Mended};
use super::queue::unshipped_since;
use super::records::{Attempt, PUBLISH, Run, UNENDED, current_run};
use crate::changes::{Changes, Inner, cut_short};
use crate::failed::Failed;

const BY: &str = "runRecovery.answerStuck";

/// What the person says of a Ship that couldn't go up.
#[derive(Clone, Debug, PartialEq)]
pub enum StuckAnswer {
    /// Try again, whoever is named or told: it is Althar's own step.
    Retry(Json),
    /// Go on without it: the task is ready on its branch.
    Abandon(Json),
    /// Wait for the reset, which only an agent's step has.
    Wait,
}

/// An answer a Ship takes, as the record keeps it.
#[derive(Clone, Debug)]
struct Answer {
    said: Json,
    abandons: bool,
}

/// A publishing step a stop cut short.
struct Left {
    run: Run,
    attempt: Attempt,
    /// It needed the person after restarts, by a version that couldn't tell them from crashes.
    paused: bool,
    /// Althar crashed on it twice in a row.
    crashed_again: bool,
}

/// When Althar last carried a step on, and whether that was after a crash.
pub(crate) fn last_carried(
    connection: &Connection,
    run: &Run,
    node: &str,
) -> Result<Option<(String, bool)>, ReadError> {
    first(
        connection,
        "SELECT created_at, json_extract(content, '$.crashed') AS crashed FROM thread_items
            WHERE thread_id = ?1 AND kind = 'notice' AND json_extract(content, '$.restarted') = ?2
            ORDER BY sequence DESC LIMIT 1",
        [&run.thread, node],
        |row| Ok((row.get(0)?, row.get::<_, Option<i64>>(1)? == Some(1))),
    )
}

/// Whether Althar crashed on the step twice in a row, the second time within five minutes of carrying it on: nothing
/// of the task's came after.
pub(crate) fn crashed_again(
    connection: &Connection,
    run: &Run,
    node: &str,
) -> Result<bool, ReadError> {
    let Some((at, true)) = last_carried(connection, run, node)? else {
        return Ok(false);
    };
    let later: Option<i64> = first(
        connection,
        "SELECT count(*) AS later FROM thread_items i JOIN threads t ON t.id = i.thread_id
            WHERE t.task_id = ?1 AND (t.kind = 'task' OR (t.kind = 'step' AND t.node_key = 'review'))
              AND i.created_at >= strftime('%Y-%m-%dT%H:%M:%fZ', ?2, '+300 seconds')",
        [&run.task, &at],
        |row| row.get(0),
    )?;
    Ok(later == Some(0))
}

/// The Ships whose publishing a stop cut short.
fn left_of(connection: &Connection, after_crash: bool) -> Result<Vec<Left>, ReadError> {
    let steps: Vec<(String, String, String, String)> = rows(
        connection,
        "SELECT r.task_id, n.id AS node_id, a.id AS attempt_id, a.state
            FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
            JOIN node_attempts a ON a.node_id = n.id
            WHERE r.state = 'running' AND n.node_key = 'publish' AND json_extract(r.parameters, '$.ships') IS NOT NULL
              AND (a.state IN ('admitted', 'running') OR (?1 = 1
              AND a.state = 'waiting_attention' AND EXISTS (SELECT 1 FROM attention_requests q WHERE q.node_attempt_id = a.id
                AND q.kind = 'stuck' AND q.state = 'open' AND json_extract(q.payload, '$.why') = 'restarted')))",
        [i64::from(!after_crash)],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let mut left = Vec::new();
    for (task, node, id, state) in steps {
        let Some(run) = current_run(connection, &task)? else {
            continue;
        };
        let paused = state == NodeAttemptState::WaitingAttention.as_str();
        // Paused for crashes, it still waits on the person; for restarts an earlier version counted, it carries on.
        if paused && last_carried(connection, &run, &node)?.is_some_and(|(_, crashed)| crashed) {
            continue;
        }
        left.push(Left {
            crashed_again: after_crash && crashed_again(connection, &run, &node)?,
            attempt: Attempt { id, node },
            run,
            paused,
        });
    }
    Ok(left)
}

/// A call that waits on the person, as it is answered.
#[derive(Clone, Debug)]
struct Call {
    project: String,
    task: String,
    attempt: Option<String>,
    payload: Json,
    state: String,
}

fn call_of(connection: &Connection, attention_id: &str) -> Result<Option<Call>, ReadError> {
    first(
        connection,
        "SELECT project_id, task_id, node_attempt_id AS attempt_id, payload, state FROM attention_requests
                WHERE id = ?1 AND kind = 'stuck'",
        [attention_id],
        |row| {
            let payload: String = row.get(3)?;
            Ok(Call {
                project: row.get(0)?,
                task: row.get(1)?,
                attempt: row.get(2)?,
                payload: Json::parse(&payload).unwrap_or(Json::Null),
                state: row.get(4)?,
            })
        },
    )
}

/// A call as the person answers it.
#[derive(Clone, Debug)]
pub(super) struct Answering {
    said: Envelope,
    from: DecidedFrom,
    attention_id: String,
    call: Call,
    answer: Answer,
}

impl Answering {
    /// Closes the call, still open, with the person's decision.
    pub fn closes(&self, writing: &Writing<'_>) -> Result<(), ActError> {
        let Self {
            said,
            from,
            attention_id,
            call,
            answer,
        } = self;
        let open =
            writing.read(|connection| call_of(connection, attention_id).map_err(ActError::from))?;
        if open.is_none_or(|now| now.state != "open") {
            return Err(ErrorCode::AttentionClosed.into());
        }
        // An account picked is one of the agent's own, still there; otherwise the call stays open.
        if let Some(account) = answer.said.text_of("accountId") {
            let owner: Option<String> = writing.read(|connection| {
                let owner =
                    "SELECT agent_id FROM agent_accounts WHERE id = ?1 AND removed_at IS NULL";
                first(connection, owner, [account], |row| row.get(0)).map_err(ActError::from)
            })?;
            if owner.as_deref() != answer.said.text_of("agentId") {
                return Err(ActError::not_found("account", account));
            }
        }
        let (project, actor) = (call.project.as_str(), said.actor_id.as_str());
        let at = writing.timestamp()?;
        let answered = Move {
            to: AttentionState::Answered,
            set: set!("attention_requests"; "answered_at" => at.clone()),
            by: BY,
        };
        let revision = move_attention(writing, attention_id, answered)?;
        let record = |aggregate_type, aggregate_id: &str, revision, kind| {
            writing.record(&Fact {
                project_id: Some(project),
                aggregate_type,
                aggregate_id,
                revision,
                kind,
                payload: answer.said.clone(),
                actor_id: actor,
                command_id: Some(&said.command_id),
            })
        };
        record(
            AggregateType::AttentionRequest,
            attention_id.as_str(),
            revision,
            "attention_request.answered",
        )?;
        let decision = writing.id::<kinds::Decision>()?;
        let reason = match (answer.abandons, answer.said.text_of("note")) {
            (true, _) => "Abandon".to_owned(),
            (false, Some(note)) => note.to_owned(),
            (false, None) => format!(
                "Hand the step to {}",
                answer.said.text_of("agentId").unwrap_or_default()
            ),
        };
        writing.insert(&set!("decisions";
            "id" => decision.clone(),
            "project_id" => project.to_owned(),
            "attention_request_id" => attention_id.clone(),
            "outcome" => "answer".to_owned(),
            "reason" => reason,
            "decided_by_actor_id" => actor.to_owned(),
            "sender_kind" => from.sender_kind.to_owned(),
            "sender_device_id" => from.sender_device_id.clone(),
            "decided_at" => at,
        ))?;
        record(AggregateType::Decision, &decision, 1, "decision.made")?;
        Ok(())
    }
}

/// Closes the call and carries its step on, or ends it, in one piece: a stop leaves it asked, or its Ship under way.
fn answer(
    writing: &Writing<'_>,
    answering: &Answering,
    mended: Option<&Mended>,
    system: &str,
) -> Result<Option<(Run, Option<Attempt>)>, ActError> {
    answering.closes(writing)?;
    let Answering { call, answer, .. } = answering;
    let actor = answering.said.actor_id.as_str();
    let read = writing.read(|connection| {
        let run = current_run(connection, &call.task)?;
        let attempt: Option<Attempt> = match &call.attempt {
            None => None,
            Some(id) => first(
                connection,
                "SELECT id, node_id FROM node_attempts WHERE id = ?1",
                [id],
                |row| {
                    Ok(Attempt {
                        id: row.get(0)?,
                        node: row.get(1)?,
                    })
                },
            )?,
        };
        Ok::<_, ActError>((run, attempt))
    })?;
    let (Some(run), attempt) = read else {
        touch_card(writing, &call.task)?;
        return Ok(None);
    };
    if let Some(attempt) = &attempt {
        let ends = match answer.abandons {
            true => (NodeAttemptState::Cancelled, fields! { "skipped" => true }),
            false => (NodeAttemptState::Failed, fields! { "again" => true }),
        };
        if !run.goes_on_from(writing, actor, attempt, ends)? {
            touch_card(writing, &call.task)?;
            return Ok(None);
        }
    }
    if answer.abandons {
        let said = "Gone on without opening the pull request: the task is ready on its branch.";
        run.say(
            writing,
            &content!(Notice; "source" => "runtime", "severity" => "info", "title" => said),
        )?;
        run.ends(writing, system, RunState::Succeeded)?;
        touch_card(writing, &call.task)?;
        return Ok(Some((run, None)));
    }
    if let Some(mended) = mended {
        mended.keep(writing, &run)?;
    }
    // Its card is touched as its step begins again, right after.
    Ok(Some((run, attempt)))
}

impl Changes {
    /// At launch: the Ships whose publishing the stop cut short carry on, once the first screen is there, as do the changes still
    /// to ship after one. One Althar crashed on twice in a row needs the person instead.
    pub fn carry_ships_on(&self, after_crash: bool) {
        let (inner, listening) = (self.0.clone(), &self.0.listening);
        let left = async move {
            let read = inner
                .listening
                .read(move |connection| left_of(connection, after_crash));
            match read.await {
                Ok(left) => {
                    for one in left {
                        inner.carries_on(one, after_crash);
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "Could not read which Ships a restart stopped")
                }
            }
            // And the changes that were to ship after one whose Ship ended just before the stop.
            match inner.listening.read(unshipped_since).await {
                Ok(left) => {
                    for before in left {
                        inner.ships_next(before);
                    }
                }
                Err(error) => tracing::warn!(%error, "Could not read what was still to ship"),
            }
        };
        let gate = listening.after_open.clone();
        (listening.background).after_open("Ship.carryOn", &listening.scope, gate, left);
    }

    /// The person's answer to a Ship that couldn't go up: tried again, or gone on without.
    pub async fn answer_stuck(
        &self,
        said: Envelope,
        sender: Option<Sender>,
        attention_id: String,
        answered: StuckAnswer,
    ) -> Result<(), Failed> {
        let id = attention_id.clone();
        let read = self.0.listening.read(move |connection| {
            let Some(call) = call_of(connection, &id)? else {
                return Ok(None);
            };
            let ships: Option<Option<i64>> = first(
                connection,
                "SELECT json_extract(r.parameters, '$.ships') IS NOT NULL FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                    JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id WHERE a.id = ?1",
                [&call.attempt],
                |row| row.get(0),
            )?;
            Ok(Some((call, ships.flatten() == Some(1))))
        });
        let Some((call, ships)) = read.await? else {
            return Err(ActError::not_found("attention_request", attention_id).into());
        };
        if call.state != "open" {
            return Err(ErrorCode::AttentionClosed.into());
        }
        if call.payload.text_of("step") != Some(PUBLISH) || !ships {
            return Err(ActError::not_found("attention_request", attention_id).into());
        }
        let answered = match answered {
            StuckAnswer::Retry(said) => Answer {
                said,
                abandons: false,
            },
            StuckAnswer::Abandon(said) => Answer {
                said,
                abandons: true,
            },
            StuckAnswer::Wait => {
                return Err(ErrorCode::NothingToWaitFor.into());
            }
        };
        let inner = self.0.clone();
        let (tell, told) = tokio::sync::oneshot::channel();
        let acting = async move {
            let task = call.task.clone();
            let its = inner.clone();
            let cause = Cause {
                actor_id: said.actor_id.clone(),
                command_id: Some(said.command_id.clone()),
            };
            let answering = Answering {
                from: DecidedFrom::of(sender, &said),
                said,
                attention_id,
                call,
                answer: answered,
            };
            let acting = async move {
                match its.answers(&cause, answering).await {
                    Err(failed) => {
                        let _ = tell.send(Err(failed));
                        None
                    }
                    Ok(goes_on) => {
                        let _ = tell.send(Ok(()));
                        match goes_on {
                            GoesOn::Rests => None,
                            GoesOn::Concludes(run) => {
                                its.concludes(&run, Some(cause)).await;
                                None
                            }
                            GoesOn::Afresh(run) => its.begins(*run).await,
                        }
                    }
                }
            };
            if let Some(run) = inner.listening.locks.with_lock(&task, acting).await {
                inner.reviews(run).await;
            }
        };
        let listening = &self.0.listening;
        (listening.background).finish("Ship.answered", &listening.scope, acting);
        told.await.unwrap_or_else(|_| Err(cut_short()))
    }
}

/// What an answered Ship does next.
enum GoesOn {
    /// It is over.
    Rests,
    /// It publishes again.
    Concludes(Box<Run>),
    /// A fresh one took its place.
    Afresh(Box<Run>),
}

impl Inner {
    async fn answers(&self, cause: &Cause, answering: Answering) -> Result<GoesOn, Failed> {
        self.cut()?;
        let listening = &self.listening;
        let abandons = answering.answer.abandons;
        let task = answering.call.task.clone();
        // Going on without opening the pull request doesn't finish a task whose lead is still at work.
        if abandons && listening.is_task_at_work(&task).await? {
            let why = "Its lead is still at work, so the task isn’t finished: the pull request opens when the lead’s work is done.";
            return Err(Failed::Refused(why.into()));
        }
        let answering = Arc::new(answering);
        // What it was to send may not go any more, its lead having mended the branch since: then what waits now does.
        let mut mended = None;
        if !abandons {
            let run = listening.read(move |connection| current_run(connection, &task));
            if let Some(run) = run.await? {
                match listening.mended(&run, (cause, &answering)).await? {
                    Again::AsItWas => {}
                    Again::Mended(now) => mended = Some(now),
                    Again::Afresh(run) => return Ok(GoesOn::Afresh(run)),
                }
            }
        }
        let system = listening.instance.system_id.clone();
        let answers =
            move |writing: &Writing<'_>| answer(writing, &answering, mended.as_ref(), &system);
        let answered = listening.ledger.write(Some(cause.clone()), answers).await?;
        match answered {
            Some((run, _)) if abandons => {
                listening.rest(&run.task).await;
                Ok(GoesOn::Rests)
            }
            Some((run, _)) => Ok(GoesOn::Concludes(Box::new(run))),
            None => Ok(GoesOn::Rests),
        }
    }

    fn carries_on(self: &Arc<Self>, left: Left, after_crash: bool) {
        let inner = self.clone();
        let carrying = async move {
            let task = left.run.task.clone();
            let its = inner.clone();
            let carrying = async move {
                match its.taken_up(&left, after_crash).await {
                    Ok(true) => its.concludes(&left.run, None).await,
                    Ok(false) => {}
                    Err(error) if its.cut().is_ok() => {
                        tracing::warn!(%error, "Could not carry a Ship on after a restart");
                    }
                    Err(_) => {}
                }
            };
            inner.listening.locks.with_lock(&task, carrying).await;
        };
        let listening = &self.listening;
        (listening.background).finish("Ship.carriesOn", &listening.scope, carrying);
    }

    /// Says one goes on and ends the attempt the stop cut short, in one piece; or, crashed on twice, asks the person. Whether it
    /// goes on.
    async fn taken_up(&self, left: &Left, after_crash: bool) -> Result<bool, Failed> {
        self.cut()?;
        let (run, attempt) = (left.run.clone(), left.attempt.clone());
        if left.crashed_again {
            let why = fields! {
                "step" => PUBLISH,
                "why" => "restarted",
                "detail" => Json::Null,
                "agentId" => Json::Null,
                "round" => 0,
                "open" => 0,
            };
            self.asks_person(&run, &attempt, why).await?;
            return Ok(false);
        }
        let paused = left.paused;
        let system = self.listening.instance.system_id.clone();
        let taking = move |writing: &Writing<'_>| {
            let state = writing.read(|connection| {
                super::records::attempt_state(connection, &attempt.id).map_err(ActError::from)
            })?;
            let is_open = UNENDED
                .iter()
                .any(|one| Some(one.as_str()) == state.as_deref());
            if !is_open
                || !writing.read(|connection| run.is_going(connection).map_err(ActError::from))?
            {
                return Ok(false);
            }
            if paused {
                run.unstuck(writing, &system)?;
            }
            // Kept with what it says, so a crash while it goes on counts as one soon after.
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => "Carried on after Althar restarted.",
                "restarted" => attempt.node.as_str(),
                "crashed" if after_crash.then_some(true),
            );
            run.say(writing, &said)?;
            let ends = (NodeAttemptState::Failed, fields! { "again" => true });
            run.goes_on_from(writing, &system, &attempt, ends)
        };
        Ok(self.listening.ledger.write(None, taking).await?)
    }
}
