//! What follows the person's words to a task's lead (`heardPerson`, packages/runtime/src/workflow/runs/runs.ts): the call
//! it waited on them with is closed as they send, and its step's wait on something outside is taken back, before its next
//! turn uses the step's tools. Both are safe twice, so an earlier launch's words are heard as this one's are.

use althar_domain::{AggregateType, AttentionState, NodeAttemptState};
use althar_kit::background::Scope;
use althar_record::rusqlite::Connection;
use althar_record::rusqlite::types::Null;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::follow_ups::{End, EndKind, FollowUps, PersonSaid};
use althar_rt_store::reads::{ReadError, first, rows};

use althar_rt_store::external_waits::external_wait_of;

/// Listens for what the person says, for as long as `scope` lasts. The turn that carries their words, and what ends one,
/// come with the runs themselves.
pub fn follow_person(follow_ups: &FollowUps, ledger: &Ledger, scope: &Scope, person_id: &str) {
    let (ledger, person_id) = (ledger.clone(), person_id.to_owned());
    follow_ups.after(
        "Runs.followUp",
        &[EndKind::PersonSaid],
        scope,
        move |end, _| {
            let (ledger, person_id) = (ledger.clone(), person_id.clone());
            async move {
                let End::PersonSaid(said) = end else {
                    return Ok(());
                };
                let (words, person) = (said.clone(), person_id.clone());
                let answered: Result<(), ActError> = ledger
                    .write(None, move |writing| {
                        answer_waiting(writing, &words, &person)
                    })
                    .await;
                // The wait outside is taken back all the same.
                if let Err(error) = answered {
                    tracing::warn!(error = %error, "Could not answer a lead waiting on the person");
                }
                ledger
                    .write(None, move |writing| {
                        release_external(writing, &said.thread_id, &person_id)
                    })
                    .await
            }
        },
    );
}

/// Closes the calls the lead waits on the person with that were open as they sent these words (`answerWaiting`): not one
/// it asked after them, which is still theirs to answer.
fn answer_waiting(
    writing: &Writing<'_>,
    said: &PersonSaid,
    person_id: &str,
) -> Result<(), ActError> {
    let found = writing.read(|connection| {
        let Some(task_id) = task_of(connection, &said.thread_id)? else {
            return Ok(None);
        };
        let sent: Option<String> = first(
            connection,
            "SELECT accepted_at AS at FROM user_inputs WHERE id = ?1",
            [&said.input_id],
            |row| row.get(0),
        )?;
        let open: Vec<(String, String)> = rows(
            connection,
            "SELECT id, project_id FROM attention_requests
            WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open' AND created_at <= ?2
              AND json_extract(payload, '$.why') = 'waiting_on_person'",
            (&task_id, sent.as_deref().unwrap_or("9999")),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok::<_, ActError>(Some((task_id, open)))
    })?;
    let Some((task_id, open)) = found else {
        return Ok(());
    };
    for (id, project_id) in &open {
        let at = writing.timestamp()?;
        let revision = move_attention(
            writing,
            id,
            Move {
                to: AttentionState::Answered,
                set: set!("attention_requests"; "answered_at" => at),
                by: "Runs.answerWaiting",
            },
        )?;
        writing.record(&Fact {
            project_id: Some(project_id),
            aggregate_type: AggregateType::AttentionRequest,
            aggregate_id: id,
            revision,
            kind: "attention_request.answered",
            payload: fields! { "kind" => "tell" },
            actor_id: person_id,
            command_id: None,
        })?;
    }
    if !open.is_empty() {
        touch_card(writing, &task_id)?;
    }
    Ok(())
}

/// The task a thread's lead is on; none for any other thread.
fn task_of(connection: &Connection, thread_id: &str) -> Result<Option<String>, ReadError> {
    let task: Option<Option<String>> = first(
        connection,
        "SELECT task_id AS taskId FROM threads WHERE id = ?1 AND kind = 'task'",
        [thread_id],
        |row| row.get(0),
    )?;
    Ok(task.flatten())
}

/// A step waiting on something outside.
struct Waiting {
    id: String,
    task_id: String,
    project_id: String,
    output: Option<String>,
}

/// Takes back the wait on something outside of the thread's step (`releaseExternalOn`), with its fact, where the lead
/// hadn't read all the person has said as it began to wait: words it had don't cancel a wait it set after them.
fn release_external(
    writing: &Writing<'_>,
    thread_id: &str,
    person_id: &str,
) -> Result<(), ActError> {
    let (waiting, said) = writing.read(|connection| {
        let waiting = rows(
            connection,
            "SELECT a.id, r.task_id, r.project_id, a.output FROM threads t JOIN runs r ON r.task_id = t.task_id AND r.state = 'running'
            JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
            JOIN node_attempts a ON a.node_id = n.id AND a.state = 'held' AND a.hold_reason = 'external'
            WHERE t.id = ?1",
            [thread_id],
            |row| {
                Ok(Waiting {
                    id: row.get(0)?,
                    task_id: row.get(1)?,
                    project_id: row.get(2)?,
                    output: row.get(3)?,
                })
            },
        )?;
        let said: Option<i64> = first(
            connection,
            "SELECT count(*) AS total FROM user_inputs u JOIN actors a ON a.id = u.author_actor_id
            WHERE u.thread_id = ?1 AND a.kind = 'person'",
            [thread_id],
            |row| row.get(0),
        )?;
        Ok::<_, ActError>((waiting, said.unwrap_or(0)))
    })?;
    for one in waiting {
        let read = external_wait_of(one.output.as_deref()).and_then(|wait| wait.instruction_count);
        if read.is_some_and(|read| read >= said) {
            continue;
        }
        let revision = move_attempt(
            writing,
            &one.id,
            Move {
                to: NodeAttemptState::Running,
                set: set!("node_attempts"; "hold_reason" => Null, "output" => Null),
                by: "Runs.releaseExternalOn",
            },
        )?;
        writing.record(&Fact {
            project_id: Some(&one.project_id),
            aggregate_type: AggregateType::NodeAttempt,
            aggregate_id: &one.id,
            revision,
            kind: "node_attempt.external_cancelled",
            payload: fields! { "why" => "person" },
            actor_id: person_id,
            command_id: None,
        })?;
        touch_card(writing, &one.task_id)?;
    }
    Ok(())
}
