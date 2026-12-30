//! What follows the person's words to a task's lead (`heardPerson`, packages/runtime/src/workflow/runs/runs.ts): the call
//! it waited on them with is closed as they send, its step goes on with the turn that carries their words, and its wait on
//! something outside is taken back, before its next turn uses the step's tools. Each is safe twice: only a call still open is
//! answered, and only a step still waiting goes on.

use althar_domain::{AggregateType, AttentionState, NodeAttemptState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::rusqlite::types::Null;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::external_waits::external_wait_of;
use althar_rt_store::follow_ups::End;
use althar_rt_store::reads::{ReadError, first, rows};

use super::admission::Admitting;
use super::record::{Run, current_run};
use super::service::Inner;

/// What the person wrote is heard by.
#[derive(Clone)]
enum By {
    /// Their words, as they send them.
    Words(String),
    /// The turn that carries them.
    Turn {
        id: String,
        /// An earlier launch's, given again.
        after_restart: bool,
    },
}

/// A step that waited on the person, and since when it was admitted.
type Waited = (String, String);

/// What the person answered as they wrote.
struct Answered {
    task_id: String,
    /// The calls they answer: each with its project.
    open: Vec<(String, String)>,
    /// The steps that go on.
    waiting: Vec<Waited>,
    /// The run to carry a step on in, where Althar stopped as their words were being read.
    again: Option<Run>,
}

impl Inner {
    /// The person wrote in the thread: a lead waiting on their answer has its card closed as they send, and goes on with the
    /// turn that carries their words. Either takes back the lead's wait on something outside.
    pub(super) async fn heard_person(
        &self,
        end: &End,
        after_restart: bool,
    ) -> Result<(), ActError> {
        let (thread_id, by) = match end {
            End::PersonSaid(said) => (&said.thread_id, By::Words(said.input_id.clone())),
            End::TurnStarted(turn) if turn.persons_word == Some(true) => {
                let id = turn.turn_id.clone();
                (&turn.thread_id, By::Turn { id, after_restart })
            }
            _ => return Ok(()),
        };
        let (own, thread) = (self.own(), thread_id.clone());
        let answered =
            self.write(move |writing| answer_waiting(writing, own.admitting(), &thread, &by));
        // The wait outside is taken back all the same.
        match answered.await {
            Ok(true) => self.busy.wake(),
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "Could not answer a lead waiting on the person"),
        }
        self.release_external(thread_id, "person").await
    }

    /// Takes back the wait on something outside of the thread's step (`releaseExternalOn`), and why.
    pub(super) async fn release_external(
        &self,
        thread_id: &str,
        why: &'static str,
    ) -> Result<(), ActError> {
        let (thread, person) = (thread_id.to_owned(), self.instance.person_id.clone());
        self.write(move |writing| release_external(writing, &thread, &person, why))
            .await
    }
}

/// What the person's words, or the turn that carries them, answer.
fn answers(
    connection: &Connection,
    thread_id: &str,
    by: &By,
) -> Result<Option<Answered>, ReadError> {
    let Some(task_id) = task_of(connection, thread_id)? else {
        return Ok(None);
    };
    // Words answer the calls that were open as they were sent; a turn, those open when the person's words it carries were
    // sent: not one the lead asked after them, while it ran on, which is still theirs to answer. What the coordinator or
    // Althar sent beside their words doesn't move that point.
    let (sent, of) = match by {
        By::Words(input) => ("SELECT accepted_at FROM user_inputs WHERE id = ?1", input),
        By::Turn { id, .. } => (
            "SELECT max(u.accepted_at) FROM turn_delivery_inputs d JOIN user_inputs u ON u.id = d.user_input_id
            WHERE d.delivery_id = ?1 AND u.sender_kind IN ('window', 'paired_device')",
            id,
        ),
    };
    let sent: Option<Option<String>> = first(connection, sent, [of], |row| row.get(0))?;
    let open = rows(
        connection,
        "SELECT id, project_id FROM attention_requests
        WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open' AND created_at <= ?2
          AND json_extract(payload, '$.why') = 'waiting_on_person'",
        (&task_id, sent.flatten().as_deref().unwrap_or("9999")),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(Some(Answered {
        task_id,
        open,
        waiting: Vec::new(),
        again: None,
    }))
}

/// The steps whose calls the person answered, with none open: each goes on with the turn their words start, which may come
/// after its call closed.
fn waited(connection: &Connection, task_id: &str) -> Result<Vec<Waited>, ReadError> {
    let waited = "SELECT DISTINCT q.node_attempt_id AS attempt_id, a.admitted_at FROM attention_requests q
        JOIN node_attempts a ON a.id = q.node_attempt_id AND a.state = 'waiting_attention'
        WHERE q.task_id = ?1 AND q.kind = 'stuck' AND q.state = 'answered'
          AND json_extract(q.payload, '$.why') = 'waiting_on_person'
          AND NOT EXISTS (SELECT 1 FROM attention_requests o WHERE o.node_attempt_id = a.id AND o.state = 'open')";
    rows(connection, waited, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })
}

/// Whether a turn's session ended as Althar stopped, or crashed (`cutShort`): not one the person, or anything else, stopped.
fn cut_short(connection: &Connection, thread_id: &str, turn_id: &str) -> Result<bool, ReadError> {
    let end = "SELECT f.payload FROM record_events f
        WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = coalesce(
            (SELECT provider_session_id FROM turn_deliveries WHERE id = ?1),
            (SELECT id FROM provider_sessions WHERE thread_id = ?2 ORDER BY started_at DESC, rowid DESC LIMIT 1))
          AND f.type IN ('provider_session.completed', 'provider_session.lost', 'provider_session.failed', 'provider_session.uncertain')
        ORDER BY f.sequence DESC LIMIT 1";
    let payload: Option<String> = first(connection, end, [turn_id, thread_id], |row| row.get(0))?;
    let ended = payload.and_then(|payload| Json::parse(&payload).ok());
    let reason = ended.as_ref().and_then(|ended| ended.text_of("reason"));
    Ok(matches!(reason, Some("shutdown" | "runtime_restarted")))
}

/// Closes the calls the lead waits on the person with (`answerWaiting`), and has the step of each go on with the turn that
/// carries their words, not before: the lead's own turn may still be ending, and a step running with no turn of its own to
/// report in is read as one that went quiet. Given again after a restart, that turn was cut short as Althar stopped: its step
/// waits for a place, as a restart carries on one at work. Whether one waits now.
fn answer_waiting(
    writing: &Writing<'_>,
    admitting: Admitting<'_>,
    thread_id: &str,
    by: &By,
) -> Result<bool, ActError> {
    let person_id = &admitting.instance.person_id;
    let found =
        writing.read(|connection| answers(connection, thread_id, by).map_err(ActError::from))?;
    let Some(mut answered) = found else {
        return Ok(false);
    };
    for (id, project_id) in &answered.open {
        let at = writing.timestamp()?;
        let to = Move {
            to: AttentionState::Answered,
            set: set!("attention_requests"; "answered_at" => at),
            by: "Runs.answerWaiting",
        };
        let revision = move_attention(writing, id, to)?;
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
    let mut again = false;
    if let By::Turn { id, after_restart } = by {
        again = *after_restart;
        writing.read(|connection| {
            answered.waiting = waited(connection, &answered.task_id)?;
            // Only where Althar's own stop cut the turn short: a lead the person, or anything, stopped stays waiting, its call
            // answered, until they start it again.
            if again && !answered.waiting.is_empty() && cut_short(connection, thread_id, id)? {
                answered.again = current_run(connection, &answered.task_id)?;
            }
            Ok::<_, ActError>(())
        })?;
    }
    for (attempt_id, admitted_at) in &answered.waiting {
        if !again {
            let runs = Move {
                to: NodeAttemptState::Running,
                set: set!("node_attempts";),
                by: "Runs.answerWaiting",
            };
            move_attempt(writing, attempt_id, runs)?;
        } else if let Some(run) = &answered.again {
            let how = fields! { "how" => "restart" };
            admitting.wait_for_place(writing, run, attempt_id, how, Some(admitted_at))?;
        }
    }
    if !(answered.open.is_empty() && answered.waiting.is_empty()) {
        touch_card(writing, &answered.task_id)?;
    }
    Ok(answered.again.is_some())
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

/// Takes back the thread's step's wait on something outside, with its fact: for the person's words, only where the lead hadn't
/// read all of them as it began to wait, as words it had don't cancel a wait it set after them.
fn release_external(
    writing: &Writing<'_>,
    thread_id: &str,
    person_id: &str,
    why: &'static str,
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
        if why == "person" && read.is_some_and(|read| read >= said) {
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
            payload: fields! { "why" => why },
            actor_id: person_id,
            command_id: None,
        })?;
        touch_card(writing, &one.task_id)?;
    }
    Ok(())
}
