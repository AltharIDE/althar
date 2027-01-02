//! The person's answer to a question whose agent has gone, on its way to the one on its thread next
//! (packages/runtime/src/policy/permissions/questions.ts): owed from the moment it is given until it is told, once, and
//! named on its question, so a brief that says the thread leaves it to what waits.

use std::future::Future;

use althar_agents::connection::answer_words;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Writing, fields, set};
use althar_rt_store::follow_ups::{Decision, SetAside};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::questions::{Questions, ToTell, answers_in, fields_of};

/// Where a store that had messages before keeps that its answers queued before `toldAs` have been given their questions.
const LINKED: &str = "questions.queued_answers_linked";

/// What an agent that didn't ask is told of a question and its answer.
pub fn earlier_words(payload: &Json) -> Result<String, ActError> {
    let mut body = vec![EARLIER.to_owned()];
    body.extend(answer_words(&fields_of(payload)?, &answers_in(payload)));
    Ok(body.join("\n"))
}

/// What an answered question's call keeps, for its telling later (`earlier_words`); none where there is no such one.
pub fn answered_question(
    connection: &Connection,
    attention_id: &str,
) -> Result<Option<Json>, ReadError> {
    let payload: Option<String> = first(
        connection,
        "SELECT payload FROM attention_requests WHERE id = ?1 AND kind = 'question' AND state = 'answered'",
        [attention_id],
        |row| row.get(0),
    )?;
    Ok(payload.map(|payload| Json::parse(&payload).unwrap_or(Json::Null)))
}

/// How an answer is told to an agent that didn't ask.
const EARLIER: &str = "Earlier in this thread, the agent then on it asked the person a question. The person answered:";

/// The command an answer is told by, once however often it is tried: its id is made of its question, which its payload names,
/// and it is the person's word (`actor_id`), whichever launch passes it on.
pub fn answer_envelope(
    actor_id: &str,
    device_id: &str,
    thread_id: &str,
    attention_id: &str,
) -> Envelope {
    Envelope {
        command_id: format!(
            "cmd_{}",
            &sha256_hex(&format!("answered\0{attention_id}"))[..32]
        ),
        command_type: "thread.send",
        actor_id: actor_id.to_owned(),
        on_behalf_of: None,
        device_id: device_id.to_owned(),
        aggregate_id: None,
        payload: fields! { "threadId" => thread_id, "answered" => attention_id },
    }
}

/// What an agent that went on without the answer to a call is told, once the person gave it.
pub fn aside_words(aside: &SetAside) -> String {
    let title = &aside.title;
    match aside.decision {
        Decision::Allow => {
            format!(
                "The person allowed what you set aside: {title}. Make the call again; it goes through."
            )
        }
        Decision::Reject => format!(
            "The person declined what you set aside: {title}. Don't make it again; do it another way, or say in your report what it needed."
        ),
    }
}

/// The command it is told by, Althar's own word: its id is made of the call, so told again it is the same message.
pub fn aside_envelope(
    (system_id, device_id): (&str, &str),
    (thread_id, attention_id): (&str, &str),
    body: &str,
) -> Envelope {
    Envelope {
        actor_id: system_id.to_owned(),
        payload: fields! { "threadId" => thread_id, "body" => body },
        ..answer_envelope(system_id, device_id, thread_id, attention_id)
    }
}

/// A question's call as it is kept, to keep something more on it.
fn payload_of(writing: &Writing<'_>, attention_id: &str) -> Result<Option<Json>, ActError> {
    let payload: Option<String> = writing.read(|connection| {
        let sql = "SELECT payload FROM attention_requests WHERE id = ?1 AND kind = 'question'";
        first(connection, sql, [attention_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    Ok(payload.map(|payload| Json::parse(&payload).unwrap_or(Json::Null)))
}

/// Keeps a field on a question's call; nothing where there is no such question.
fn keeps(
    writing: &Writing<'_>,
    attention_id: &str,
    (name, value): (&str, &str),
) -> Result<(), ActError> {
    if let Some(mut payload) = payload_of(writing, attention_id)? {
        payload.set_before(name, value, &[]);
        let set = set!("attention_requests"; "payload" => payload.text());
        writing.change(attention_id, &set)?;
    }
    Ok(())
}

/// Keeps which message of the thread's queue tells an answer (`toldAs`), in the transaction that puts it there.
pub fn answer_queued(
    writing: &Writing<'_>,
    attention_id: &str,
    input_id: &str,
) -> Result<(), ActError> {
    keeps(writing, attention_id, ("toldAs", input_id))
}

/// Which message of its thread's queue tells an answer; none where it wasn't put there.
pub fn told_as(payload: &Json) -> Option<&str> {
    payload.text_of("toldAs")
}

/// Gives each answer an earlier release left in a thread's queue its question (`toldAs`), which that release didn't keep: once
/// for a store, before any session starts; a new one, with no message yet, has none to give and keeps nothing. The command
/// that queued it named the question, and its receipt keeps the digest of what it carried, so each question answered on the
/// thread is tried against that, and only its own matches, whatever words others were answered in, and when. One still owed
/// its telling is given what is owed (`telling`), which one release owed without keeping so.
fn link_queued(writing: &Writing<'_>) -> Result<(), ActError> {
    let looks: bool = writing.read(|connection| {
        let looks = "SELECT EXISTS (SELECT 1 FROM user_inputs) AND NOT EXISTS (SELECT 1 FROM settings WHERE key = ?1)";
        let looks = first(connection, looks, [LINKED], |row| row.get(0));
        looks.map(Option::unwrap_or_default).map_err(ActError::from)
    })?;
    if !looks {
        return Ok(());
    }
    let waiting: Vec<(String, String, String)> = writing.read(|connection| {
        rows(
            connection,
            "SELECT u.id, u.thread_id, r.payload_digest FROM user_inputs u CROSS JOIN actors a
        JOIN command_receipts r ON r.actor_id = a.id AND r.command_id = u.command_id
        WHERE u.state IN ('queued', 'noted') AND u.sender_kind = 'internal' AND r.command_type = 'thread.send'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(ActError::from)
    })?;
    let mut threads: Vec<&str> = waiting
        .iter()
        .map(|(_, thread, _)| thread.as_str())
        .collect();
    threads.sort_unstable();
    threads.dedup();
    for thread_id in threads {
        let asked: Vec<String> = writing.read(|connection| {
            let asked = "SELECT id FROM attention_requests WHERE thread_id = ?1 AND kind = 'question' AND state = 'answered'";
            rows(connection, asked, [thread_id], |row| row.get(0)).map_err(ActError::from)
        })?;
        for attention_id in asked {
            // Its digest is of what it carried alone: whose it was isn't in it.
            let digest = answer_envelope("", "", thread_id, &attention_id).digest();
            let told = (waiting.iter()).find(|(_, on, kept)| on == thread_id && *kept == digest);
            if let Some((input_id, ..)) = told {
                answer_queued(writing, &attention_id, input_id)?;
            }
        }
    }
    let owed: Vec<(String, String)> = writing.read(|connection| {
        rows(
            connection,
            "SELECT q.id, w.id FROM work_items w JOIN attention_requests q ON q.id = w.subject_id
        WHERE w.kind = 'call_closed' AND w.state = 'claimed' AND q.kind = 'question' AND q.state = 'answered'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    for (attention_id, work_id) in owed {
        keeps(writing, &attention_id, ("telling", &work_id))?;
    }
    writing.insert(&set!("settings";
        "key" => LINKED.to_owned(),
        "value" => "true".to_owned(),
        "updated_at" => writing.timestamp()?,
    ))?;
    Ok(())
}

impl Questions {
    /// Gives the answers an earlier release left in the threads' queues their questions, once for a store ([`link_queued`]).
    /// One that can't is only logged: what waits is still told.
    pub async fn link_queued(&self) {
        if let Err(error) = self.shared.ledger.write(None, link_queued).await {
            tracing::warn!(error = %error, "Could not give the answers queued before their questions");
        }
    }

    /// Tells an answer to the agent on its thread next, as `telling` does, ending what was owed of it once that is over. One
    /// that couldn't be put in the thread's queue is told again as what follows from the answer (`Situations.answered`).
    /// Queued, with its agent not started, it stays owed for the next launch to start one, unless there is none to start
    /// (`none_to_start`); and so does one let go of as the runtime closes.
    pub async fn tells<E>(
        &self,
        attention_id: &str,
        told: ToTell,
        telling: impl Future<Output = Result<(), E>>,
        none_to_start: impl Fn(&E) -> bool,
    ) -> Result<(), E> {
        let ended = telling.await;
        let Some(owed) = told.owed else {
            return ended;
        };
        let follow_ups = &self.shared.follow_ups;
        if ended.as_ref().err().is_none_or(none_to_start) {
            follow_ups.forgo(owed);
            return ended;
        }
        let id = attention_id.to_owned();
        let queued = (self.shared.ledger).write(None, move |writing| {
            let payload = payload_of(writing, &id)?;
            Ok::<_, ActError>(
                payload
                    .as_ref()
                    .is_some_and(|payload| told_as(payload).is_some()),
            )
        });
        if !queued.await.unwrap_or(false) {
            follow_ups.release(owed);
        }
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_that_went_on_without_an_answer_is_told_what_it_was() {
        let words = |decision| {
            aside_words(&SetAside {
                title: "Run npm publish".to_owned(),
                decision,
            })
        };
        assert_eq!(
            words(Decision::Allow),
            "The person allowed what you set aside: Run npm publish. Make the call again; it goes through."
        );
        assert_eq!(
            words(Decision::Reject),
            "The person declined what you set aside: Run npm publish. Don't make it again; do it another way, or say in your report what it needed."
        );
    }
}
