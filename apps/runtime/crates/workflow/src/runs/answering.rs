//! The person's answer to a step that needs them (`answerStuck`, `carryOnPlaced`, `waitForReset` and `reopenStuck`,
//! packages/runtime/src/workflow/runs/recovery.ts): their call closes with it, and its step goes on as they said, once its lead
//! has a place. Never half applied: where carrying on fails before the step is under way, the call is open again.

use std::sync::Arc;

use althar_domain::{AggregateType, AttentionState, NodeAttemptState, kinds};
use althar_kit::errors::ErrorCode;
use althar_kit::js::date_parse;
use althar_record::json::Json;
use althar_record::ledger::Cause;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::{move_attempt, reopen_attempt};
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_place::agents::accounts::limits::Choice;
use althar_rt_place::agents::accounts::limits::words::{capitalized, when_words};
use althar_rt_read::standing::line::queue::Order;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Sender;
use althar_rt_store::cards::touch_card;
use althar_rt_store::decided_from::DecidedFrom;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::capacity::out_step;
use super::carrying::{Carrying, Picked, StepAnswer};
use super::record::{Run, current_run};
use super::service::{Inner, Runs};
use super::stuck_info::{StepKind, StuckInfo};
use super::tools::refuses;
use crate::busy::Entering;

const BY: &str = "runRecovery.answerStuck";

/// What the person answers a call with: how its step goes on, or that it waits for the reset of the limit that stopped it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StuckSaid {
    Goes(StepAnswer),
    Waits,
}

impl StuckSaid {
    /// As the record keeps it.
    pub fn json(&self) -> Json {
        match self {
            Self::Goes(answer) => answer.json(),
            Self::Waits => fields! { "kind" => "wait" },
        }
    }

    /// Why, as the decision keeps it.
    fn reason(&self) -> String {
        match self {
            Self::Goes(StepAnswer::Tell { note, .. }) => note.clone(),
            Self::Goes(StepAnswer::Retry(picked)) => {
                format!("Hand the step to {}", picked.agent_id)
            }
            Self::Goes(StepAnswer::Abandon) => "Abandon".to_owned(),
            Self::Waits => "Wait for the reset".to_owned(),
        }
    }
}

/// An answer to a stuck step's call, as it came.
#[derive(Clone, Debug)]
pub struct Answering {
    pub envelope: Envelope,
    pub attention_id: String,
    pub said: StuckSaid,
    /// Whose words a note is, to the agent that reads it; none where Althar answers.
    pub sender: Option<Sender>,
    /// What kind of client gave it, for the decision.
    pub from: DecidedFrom,
    /// Given again by a launch after the one it was given to, which may have stopped before its step went on: it goes on now.
    pub again: bool,
}

/// A call that waits on the person.
#[derive(Clone)]
struct Call {
    project: String,
    task: String,
    attempt: Option<String>,
    info: StuckInfo,
    state: String,
}

fn call_of(connection: &Connection, id: &str) -> Result<Option<Call>, ReadError> {
    let call = "SELECT project_id, task_id, node_attempt_id, payload, state FROM attention_requests WHERE id = ?1 AND kind = 'stuck'";
    type Row = (String, String, Option<String>, String, String);
    let row: Option<Row> = first(connection, call, [id], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
        ))
    })?;
    let Some((project, task, attempt, payload, state)) = row else {
        return Ok(None);
    };
    let payload = Json::parse(&payload)
        .map_err(|error| ReadError::unreadable("what a step needs the person for", error))?;
    Ok(Some(Call {
        project,
        task,
        attempt,
        info: StuckInfo::read(payload),
        state,
    }))
}

/// What a task's lead waits on the person for (`wait_for_person`): the call, and what it asked; none where it doesn't.
pub fn waits_on_person(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<(String, String)>, ReadError> {
    let call = "SELECT id, payload FROM attention_requests WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open'";
    let call: Option<(String, String)> = first(connection, call, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let Some((id, payload)) = call else {
        return Ok(None);
    };
    let payload = Json::parse(&payload)
        .map_err(|error| ReadError::unreadable("what a step needs the person for", error))?;
    let info = StuckInfo::read(payload);
    let waits = info.why() == "waiting_on_person";
    Ok(waits.then(|| (id, info.detail().unwrap_or_default().to_owned())))
}

/// Whether a call was answered by a command whose step still waits to go on.
fn cut_short(
    connection: &Connection,
    call: &Call,
    (attention_id, command_id): (&str, &str),
) -> Result<bool, ReadError> {
    let cut = "SELECT 1 FROM node_attempts a JOIN record_events e ON e.aggregate_type = 'attention_request'
          AND e.aggregate_id = ?1 AND e.type = 'attention_request.answered' AND e.command_id = ?2
        WHERE a.id = ?3 AND a.state = 'waiting_attention' LIMIT 1";
    let of = [
        Some(attention_id),
        Some(command_id),
        call.attempt.as_deref(),
    ];
    Ok(first(connection, cut, of, |_| Ok(()))?.is_some())
}

/// Closes the call with the answer, and the decision it is.
fn answers(
    writing: &Writing<'_>,
    Answering {
        envelope,
        attention_id,
        said,
        from,
        again,
        ..
    }: &Answering,
    unfit: Option<&str>,
) -> Result<(Call, Option<Run>), ActError> {
    let call =
        writing.read(|connection| call_of(connection, attention_id).map_err(ActError::from))?;
    let call = call.ok_or_else(|| ActError::not_found("attention_request", attention_id))?;
    if call.state != "open" {
        // Answered by this very command as Althar stopped, before its step went on.
        let command = &envelope.command_id;
        let cut = *again
            && writing.read(|connection| {
                cut_short(connection, &call, (attention_id, command)).map_err(ActError::from)
            })?;
        if cut {
            let run = writing
                .read(|connection| current_run(connection, &call.task).map_err(ActError::from))?;
            return Ok((call, run));
        }
        return Err(ErrorCode::AttentionClosed.into());
    }
    let run =
        writing.read(|connection| current_run(connection, &call.task).map_err(ActError::from))?;
    // Only a reset that is known can be waited for.
    if *said == StuckSaid::Waits && resets_at(&call.info).is_none() {
        return Err(ErrorCode::NothingToWaitFor.into());
    }
    // An account picked is one of the agent's own, still there; otherwise the call stays open.
    if let StuckSaid::Goes(StepAnswer::Retry(Picked {
        agent_id,
        account_id: Some(account),
        ..
    })) = said
    {
        let owner: Option<String> = writing.read(|connection| {
            let owner = "SELECT agent_id FROM agent_accounts WHERE id = ?1 AND removed_at IS NULL";
            first(connection, owner, [account], |row| row.get(0)).map_err(ActError::from)
        })?;
        if owner.as_deref() != Some(agent_id) {
            return Err(ActError::not_found("account", account));
        }
    }
    // Nor does it close for an agent its worker can't start.
    if let Some(why) = unfit {
        return Err(refuses(why));
    }
    let at = writing.timestamp()?;
    let answered = Move {
        to: AttentionState::Answered,
        set: set!("attention_requests"; "answered_at" => at.clone()),
        by: BY,
    };
    let revision = move_attention(writing, attention_id, answered)?;
    let record = |aggregate_type, aggregate_id: &str, revision, kind| {
        writing.record(&Fact {
            project_id: Some(&call.project),
            aggregate_type,
            aggregate_id,
            revision,
            kind,
            payload: said.json(),
            actor_id: &envelope.actor_id,
            command_id: Some(&envelope.command_id),
        })
    };
    let of = AggregateType::AttentionRequest;
    record(of, attention_id, revision, "attention_request.answered")?;
    let decision = writing.id::<kinds::Decision>()?;
    writing.insert(&set!("decisions";
        "id" => decision.clone(),
        "project_id" => call.project.clone(),
        "attention_request_id" => attention_id.clone(),
        "outcome" => "answer".to_owned(),
        "reason" => said.reason(),
        "decided_by_actor_id" => envelope.actor_id.clone(),
        "sender_kind" => from.sender_kind.to_owned(),
        "sender_device_id" => from.sender_device_id.clone(),
        "decided_at" => at,
    ))?;
    record(AggregateType::Decision, &decision, 1, "decision.made")?;
    Ok((call, run))
}

fn resets_at(info: &StuckInfo) -> Option<&str> {
    info.limit()?.text_of("resetsAt")
}

/// Whether a step the person answered for still waits to go on: stopped since, it is theirs to resume.
fn still_waits(writing: &Writing<'_>, run: &Run, attempt: &str) -> Result<bool, ActError> {
    let state = run.state_of(writing, attempt)?;
    Ok(state.as_deref() == Some("waiting_attention") && run.reads_going(writing)?)
}

impl Runs {
    /// Whether a call is a Ship's that couldn't go up, which the Ship is told of.
    pub async fn asks_of_a_ship(&self, attention_id: &str) -> Result<bool, ActError> {
        let id = attention_id.to_owned();
        let ships = self.0.read(move |connection| {
            let ships = "SELECT 1 FROM attention_requests x JOIN node_attempts a ON a.id = x.node_attempt_id
              JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
              WHERE x.id = ?1 AND x.kind = 'stuck' AND n.node_key = 'publish'
                AND json_extract(r.parameters, '$.ships') IS NOT NULL";
            first(connection, ships, [&id], |_| Ok(()))
        });
        Ok(ships.await?.is_some())
    }

    /// The person's answer to a step that needs them: told what to do, handed on, given up, or held until the reset.
    pub async fn answer_stuck(&self, answering: Answering) -> Result<(), SessionError> {
        let inner = &self.0;
        let cause = Cause::answered().unwrap_or_else(|| Cause {
            actor_id: answering.envelope.actor_id.clone(),
            command_id: Some(answering.envelope.command_id.clone()),
        });
        let mut unfit = None;
        if let StuckSaid::Goes(answer) = &answering.said {
            let id = answering.attention_id.clone();
            let call = inner.read(move |connection| call_of(connection, &id));
            if let Some(call) = call.await?.filter(|call| call.state == "open") {
                if call.info.step() == StepKind::Publish {
                    inner.while_lead_rests(&call.task, answer).await?;
                }
                let of = (call.project.as_str(), call.task.as_str());
                unfit = inner.unfit_there(of, call.info.step(), answer).await?;
            }
        }
        let given = answering.clone();
        let answered = move |writing: &Writing<'_>| answers(writing, &given, unfit.as_deref());
        let (call, run) = inner.ledger.write(Some(cause), answered).await?;
        let Some(run) = run else {
            return Ok(());
        };
        let attempt = call.attempt.as_deref();
        let answer = match answering.said.clone() {
            StuckSaid::Waits => {
                let waits = inner.waits_for_reset(&run, attempt, &call.info, answering.envelope);
                return waits.await;
            }
            StuckSaid::Goes(answer) => answer,
        };
        let carried = match call.info.step() {
            StepKind::Publish => {
                let answered = self.publishing_answered(&run, attempt, &answering, &answer);
                answered.await.map_err(SessionError::from)
            }
            _ => {
                let carrying = Carrying::of(answer, answering.envelope, answering.sender);
                let carried = inner.carries_on_placed(&run, attempt, &call.info, carrying);
                carried.await
            }
        };
        let Err(error) = carried else {
            return Ok(());
        };
        // Cut off by Althar closing, the step goes on as it was answered at the next launch.
        if !error.is_quit() {
            let reopened = inner.reopens(&run, attempt, (&answering.attention_id, &call.info));
            if let Err(error) = reopened.await {
                tracing::warn!(%error, "Could not reopen a stuck call whose answer failed");
            }
        }
        Err(error)
    }
}

impl Inner {
    /// Why the worker a task's lead runs on can't start who a step of its is handed to; none where it can, or it runs here
    /// (`checkWorkerRetry`, packages/runtime/src/workflow/runs/recovery.ts).
    pub(super) async fn unfit_there(
        &self,
        (project_id, task_id): (&str, &str),
        step: StepKind,
        answer: &StepAnswer,
    ) -> Result<Option<String>, ActError> {
        let leads = matches!(step, StepKind::Implement | StepKind::Settle);
        let (Some(picked), Some(choices)) = (answer.picked().filter(|_| leads), &self.workers)
        else {
            return Ok(None);
        };
        let worker = choices.of(project_id, task_id).await?;
        Ok(worker.and_then(|worker| {
            worker.refuses(Choice {
                agent_id: &picked.agent_id,
                model: picked.model.as_deref(),
            })
        }))
    }

    /// A stuck call whose answer failed to carry on, open again with its step waiting on it: a review the hand-over had ended is
    /// waiting again. Left alone where the step is under way, or its run stopped.
    async fn reopens(
        &self,
        run: &Run,
        attempt_id: Option<&str>,
        (attention_id, info): (&str, &StuckInfo),
    ) -> Result<(), ActError> {
        let (of, attempt) = (run.clone(), attempt_id.map(str::to_owned));
        let (call, said) = (attention_id.to_owned(), info.json().clone());
        let system = self.instance.system_id.clone();
        let reopened = self.write(move |writing| {
            if !of.reads_going(writing)? {
                return Ok(false);
            }
            let state: Option<String> = writing.read(|connection| {
                let state = "SELECT state FROM attention_requests WHERE id = ?1";
                first(connection, state, [&call], |row| row.get(0)).map_err(ActError::from)
            })?;
            if state.as_deref() != Some("answered") {
                return Ok(false);
            }
            if let Some(attempt) = &attempt {
                match of.state_of(writing, attempt)?.as_deref() {
                    Some("failed") => {
                        // Ended by the hand-over: open again, unless another attempt of its step took its place.
                        let revision = reopen_attempt(writing, attempt, "runRecovery.reopenStuck")?;
                        let Some(revision) = revision else {
                            return Ok(false);
                        };
                        let of_it = (AggregateType::NodeAttempt, attempt.as_str(), revision);
                        let waits = ("node_attempt.waiting_attention", said.clone());
                        of.record(writing, &system, of_it, waits)?;
                    }
                    Some("waiting_attention") => {}
                    _ => return Ok(false),
                }
            }
            let open = Move {
                to: AttentionState::Open,
                set: set!("attention_requests"; "answered_at" => None::<String>),
                by: "runRecovery.reopenStuck",
            };
            let revision = move_attention(writing, &call, open)?;
            let of_it = (AggregateType::AttentionRequest, call.as_str(), revision);
            of.record(writing, &system, of_it, ("attention_request.opened", said))?;
            touch_card(writing, &of.task)?;
            Ok(true)
        });
        if reopened.await? && info.why() == "local_cause" {
            self.holds_changed.offer(());
        }
        Ok(())
    }

    /// Carries on a lead's step that needed the person, as they answered, once its lead has a place among the agents at work on
    /// this computer: without one, the step is held with the answer, and carries on as answered once one frees, after a
    /// restart too. Giving it up takes none.
    pub(super) async fn carries_on_placed(
        self: &Arc<Self>,
        run: &Run,
        attempt_id: Option<&str>,
        info: &StuckInfo,
        carrying: Carrying,
    ) -> Result<(), SessionError> {
        // As the person answered: at once.
        let carrying = Carrying {
            by: Order::Person,
            ..carrying
        };
        let leads = matches!(info.step(), StepKind::Implement | StepKind::Settle);
        let Some(attempt) = attempt_id.filter(|_| leads && carrying.answer != StepAnswer::Abandon)
        else {
            return self.carries_on(run, attempt_id, info, carrying).await;
        };
        let place = fields! {
            "how" => "answered",
            "info" => info.json().clone(),
            "answer" => carrying.answer.json(),
            "sender" if carrying.sender.as_ref().map(Sender::json),
        };
        let (of, waits, admits) = (run.clone(), attempt.to_owned(), self.own());
        let placed = self.write(move |writing| {
            let asked = Entering {
                order: Order::Person,
                ..Entering::first(&of.task)
            };
            let room = admits.enter(writing, &asked)?;
            // Stopped since the answer, the step is the person's to resume, not to carry on.
            if room.is_none() && still_waits(writing, &of, &waits)? {
                (admits.admitting()).wait_for_place(writing, &of, &waits, place, None)?;
            }
            Ok(room)
        });
        if let Some(_place) = placed.await? {
            self.carries_on(run, attempt_id, info, carrying).await?;
        } else {
            self.busy.wake();
        }
        Ok(self.touched(run).await?)
    }

    /// A step a usage limit stopped, held until the reset as the person said: at it, the same agent carries it on, as for a
    /// project that waits. A reset already past by the answer carries it on now.
    async fn waits_for_reset(
        self: &Arc<Self>,
        run: &Run,
        attempt_id: Option<&str>,
        info: &StuckInfo,
        envelope: Envelope,
    ) -> Result<(), SessionError> {
        let (Some(attempt), Some(agent), Some(until)) =
            (attempt_id, info.agent_id(), resets_at(info))
        else {
            return Ok(());
        };
        if date_parse(until).is_some_and(|until| until <= self.now_millis()) {
            let again = StepAnswer::Retry(Picked {
                agent_id: agent.to_owned(),
                ..Picked::default()
            });
            let carrying = Carrying::of(again, envelope, None);
            let carried = self.carries_on_placed(run, attempt_id, info, carrying);
            return carried.await;
        }
        let model = self.model_on_step(run, info.step(), agent).await?;
        let limit = info.limit();
        let hold = fields! {
            "heldFor" => agent,
            "until" => until,
            "account" => limit.and_then(|limit| limit.text_of("accountId")).map(str::to_owned),
            "model" => model,
            "why" => "asked",
            // Who could take it over still, so the person can change their mind before the reset.
            "choices" if limit.and_then(|limit| limit.get("choices")).cloned(),
        };
        let step = out_step(info.step());
        let (work, waits) = step.map_or(("the step", "waits"), |step| (step.work(), step.waits()));
        let until_when = self.at_this_time(|now| when_words(until, now));
        // The person's doing, so not one the workspace lists as the loop's.
        let said = content! { Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => format!("{} until {until_when}.", capitalized(&format!("{work} {waits}"))),
        };
        let payload = fields! { "reason" => "usage_limit", "agentId" => agent, "until" => until };
        let (of, attempt) = (run.clone(), attempt.to_owned());
        let held = self.write(move |writing| {
            if !still_waits(writing, &of, &attempt)? {
                return Ok(false);
            }
            let held = Move {
                to: NodeAttemptState::Held,
                set: set!("node_attempts";
                    "hold_reason" => "usage_limit".to_owned(),
                    "output" => hold.text(),
                ),
                by: "runRecovery.waitForReset",
            };
            let revision = move_attempt(writing, &attempt, held)?;
            let of_it = (AggregateType::NodeAttempt, attempt.as_str(), revision);
            let kind = ("node_attempt.held", payload);
            of.record(writing, &envelope.actor_id, of_it, kind)?;
            of.say(writing, &said)?;
            touch_card(writing, &of.task)?;
            Ok(true)
        });
        if held.await? {
            self.holds_changed.offer(());
        }
        Ok(())
    }
}
