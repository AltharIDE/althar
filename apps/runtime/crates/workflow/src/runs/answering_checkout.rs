//! The person's answer about the checkout a task's first step waits for (`answerCheckout`,
//! packages/runtime/src/workflow/runs/runCheckouts.ts; ADR-091): it works in a worktree instead, or in the checkout as they
//! agreed, once it is as they saw it. Its step is placed again at once.

use althar_domain::{AggregateType, AttentionState};
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::ledger::Cause;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_place::worktrees::local::{Agreed, To};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::checkouts::works_in;
use super::service::Runs;
use super::waiting::Waiting;

fn word(agreed: Agreed) -> &'static str {
    match agreed {
        Agreed::Wait => "wait",
        Agreed::Switch => "switch",
        Agreed::FromBranch => "from_branch",
    }
}

/// What the person agreed, for the one checkout they were asked about, as it was then: another, or that one changed since,
/// is asked about again.
fn consent(ask: &Json, answer: &'static str) -> Option<Json> {
    let mut consent = ask.get("seen")?.clone();
    consent.set_before("holdup", ask.text_of("holdup")?, &[]);
    consent.set_before("answer", answer, &[]);
    Some(consent)
}

fn agrees(writing: &Writing<'_>, attempt: &str, consent: Json) -> Result<(), ActError> {
    let output: Option<Option<String>> = writing.read(|connection| {
        let output = "SELECT output FROM node_attempts WHERE id = ?1";
        first(connection, output, [attempt], |row| row.get(0)).map_err(ActError::from)
    })?;
    let output = output.flatten();
    let hold = Waiting::read(output.as_deref(), &writing.timestamp()?);
    let spot = consent.text_of("spotId").map(str::to_owned);
    let mut consents = match hold.consents {
        Some(Json::List(consents)) => consents,
        _ => Vec::new(),
    };
    consents.retain(|one| one.text_of("spotId") != spot.as_deref());
    consents.push(consent);
    let kept = output.and_then(|output| Json::parse(&output).ok());
    let mut kept = kept
        .filter(|kept| kept.get("place").is_some())
        .unwrap_or_else(|| fields! { "place" => hold.place, "since" => hold.since });
    kept.set_before("consents", Json::List(consents), &[]);
    let columns = set!("node_attempts"; "output" => kept.text());
    writing.change(attempt, &columns)?;
    Ok(())
}

/// Closes the call with the answer, and has its step go by it: the task it is of.
fn answers(
    writing: &Writing<'_>,
    said: &Envelope,
    attention_id: &str,
    agreed: Option<Agreed>,
) -> Result<(), ActError> {
    type Row = (String, String, Option<String>, String, String);
    let call: Option<Row> = writing.read(|connection| {
        let call =
            "SELECT project_id, task_id, node_attempt_id, payload, state FROM attention_requests
          WHERE id = ?1 AND kind = 'checkout'";
        let row = first(connection, call, [attention_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        });
        row.map_err(ActError::from)
    })?;
    let Some((project, task, attempt, payload, state)) = call else {
        return Err(ActError::not_found("attention_request", attention_id));
    };
    if state != "open" {
        return Err(ErrorCode::AttentionClosed.into());
    }
    let ask = Json::parse(&payload)
        .map_err(|error| ReadError::unreadable("what a task asks about its checkout", error))?;
    // Only what fits what was asked: waiting is for changes not committed, the branch's two answers for a branch.
    let holdup = ask.text_of("holdup");
    let fits = match agreed {
        None => true,
        Some(Agreed::Wait) => holdup == Some("changes"),
        Some(_) => holdup == Some("branch"),
    };
    if !fits {
        return Err(ErrorCode::NothingToWaitFor.into());
    }
    let answer = agreed.map_or("worktree", word);
    let mut kept = ask.clone();
    kept.set_before("answer", answer, &[]);
    let answered = Move {
        to: AttentionState::Answered,
        set: set!("attention_requests"; "answered_at" => writing.timestamp()?, "payload" => kept.text()),
        by: "runCheckouts.answerCheckout",
    };
    let revision = move_attention(writing, attention_id, answered)?;
    writing.record(&Fact {
        project_id: Some(&project),
        aggregate_type: AggregateType::AttentionRequest,
        aggregate_id: attention_id,
        revision,
        kind: "attention_request.answered",
        payload: fields! { "answer" => answer },
        actor_id: &said.actor_id,
        command_id: Some(&said.command_id),
    })?;
    if agreed.is_none() {
        works_in(writing, &task, To::Worktree, &said.actor_id)?;
    } else if let Some((attempt, consent)) = attempt.as_deref().zip(consent(&ask, answer)) {
        agrees(writing, attempt, consent)?;
    }
    touch_card(writing, &task)
}

impl Runs {
    /// The person's answer about a checkout: as they agreed, or, none, in a worktree instead.
    pub async fn answer_checkout(
        &self,
        said: &Envelope,
        attention_id: &str,
        agreed: Option<Agreed>,
    ) -> Result<(), ActError> {
        let cause = Cause {
            actor_id: said.actor_id.clone(),
            command_id: Some(said.command_id.clone()),
        };
        let (said, id) = (said.clone(), attention_id.to_owned());
        let answered = move |writing: &Writing<'_>| answers(writing, &said, &id, agreed);
        self.0.ledger.write(Some(cause), answered).await?;
        // Placed again now, as answered.
        self.0.checkouts.moved();
        Ok(())
    }
}
