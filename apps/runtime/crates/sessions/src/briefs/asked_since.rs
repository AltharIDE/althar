//! What a task's ask became after it started, for its reviewer and its review's lead (packages/runtime/src/sessions/
//! briefs/askedSince.ts).

use althar_domain::ThreadItemKind;
use althar_kit::js::{length, patterns, slice_to, trim};
use althar_record::rusqlite::{Connection, params};
use althar_rt_store::ReadError;
use althar_rt_store::items::Content;
use althar_rt_store::reads::{first, rows};
use althar_rules::questions::headline_of;
use serde_json::Value;

use crate::state::words::{PASSED_ON, blank};

/// At most this much of one thing said, and of them all: the brief stays proportionate, the latest kept where it runs over.
const EACH: usize = 1_500;
const ALL: usize = 6_000;

patterns! {
    // A preset changed on a task, as its thread says it: "The coordinator made it a Change: …", "Its lead made it a
    // Prototype: …".
    PRESET_CHANGED = new(r"^(Its lead|The coordinator|The lead of “[^”]*”) made it an? ");
}

fn cut(text: &str) -> String {
    if length(text) > EACH {
        format!("{}…", slice_to(text, EACH))
    } else {
        text.to_owned()
    }
}

/// What a lead asked the person, in a line: a question card's headline, or what it said it waited on.
fn asked_of(kind: &str, payload: &str) -> Option<String> {
    let asked: Value = serde_json::from_str(payload).ok()?;
    let text = |key: &str| asked.get(key).and_then(Value::as_str);
    if kind == "question"
        && let (Some(message), Some(Value::Array(fields))) = (text("message"), asked.get("fields"))
    {
        let first = fields.first().and_then(|field| field.get("question"));
        return Some(headline_of(
            first.and_then(Value::as_str).unwrap_or(message),
        ));
    }
    ["question", "message", "summary"]
        .into_iter()
        .filter_map(text)
        .find(|said| !blank(said))
        .map(str::to_owned)
}

/// One thing said, and when.
struct Said {
    at: String,
    line: String,
}

/// The person's own words in the task's thread, and what the coordinator passed on for them.
fn said_in_thread(
    connection: &Connection,
    task_id: &str,
    thread_id: &str,
) -> Result<Vec<Said>, ReadError> {
    let inputs = rows(
        connection,
        "SELECT i.body, i.accepted_at, (a.kind = 'person' AND i.sender_kind IN ('window', 'paired_device')) AS person,
        i.sender_kind = 'internal' AS internal,
        EXISTS (SELECT 1 FROM task_request_inputs q WHERE q.task_id = ?1 AND q.user_input_id = i.id) AS asked
      FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
      WHERE i.thread_id = ?2 AND i.state NOT IN ('withdrawn', 'superseded')
      ORDER BY i.accepted_at, i.sequence",
        params![task_id, thread_id],
        |row| {
            let body: String = row.get(0)?;
            let (person, internal, asked): (bool, Option<bool>, bool) =
                (row.get::<_, Option<bool>>(2)?.unwrap_or(false), row.get(3)?, row.get(4)?);
            let line = if person {
                let body = trim(&body);
                (!body.is_empty() && !asked).then(|| format!("- The person: {}", cut(body)))
            } else {
                // The coordinator's, for the person, as Althar wrote it for it (message_lead's quiet input); another task's
                // lead's is that lead's, not theirs, and words that only look like it, sent from a socket, are nobody's.
                (body.strip_prefix(PASSED_ON))
                    .filter(|_| internal == Some(true))
                    .map(|words| format!("- The coordinator, for the person: {}", cut(trim(words))))
            };
            Ok((row.get(1)?, line))
        },
    )?;
    Ok(in_lines(inputs))
}

fn in_lines(said: Vec<(String, Option<String>)>) -> Vec<Said> {
    (said.into_iter())
        .filter_map(|(at, line)| Some(Said { at, line: line? }))
        .collect()
}

/// Their answers to what its lead asked them, and only its lead, which reach the lead with no message of theirs in the
/// thread: a question card's, or a call a step waits on told something, not one only handing the step on, waiting or
/// abandoning it.
fn answered(
    connection: &Connection,
    task_id: &str,
    thread_id: &str,
) -> Result<Vec<Said>, ReadError> {
    let answers = rows(
        connection,
        "SELECT r.kind, r.payload, d.reason, d.decided_at,
        (SELECT e.payload FROM record_events e WHERE e.aggregate_type = 'attention_request' AND e.aggregate_id = r.id
          AND e.type = 'attention_request.answered' ORDER BY e.sequence DESC LIMIT 1) AS told
      FROM decisions d JOIN attention_requests r ON r.id = d.attention_request_id
      JOIN actors a ON a.id = d.decided_by_actor_id
      LEFT JOIN node_attempts t ON t.id = r.node_attempt_id LEFT JOIN nodes n ON n.id = t.node_id
      -- Asked by its lead: a card in the task's thread, never a reviewer's in its own; a call its lead's step waits on.
      WHERE r.task_id = ?1 AND d.outcome = 'answer'
        AND (r.kind = 'question' AND r.thread_id = ?2 OR r.kind = 'stuck' AND n.node_key = 'implement')
        AND a.kind = 'person' AND d.sender_kind IN ('window', 'paired_device')
      ORDER BY d.decided_at",
        params![task_id, thread_id],
        |row| {
            let (kind, payload): (String, String) = (row.get(0)?, row.get(1)?);
            let (reason, told): (Option<String>, Option<String>) = (row.get(2)?, row.get(4)?);
            let words = trim(reason.as_deref().unwrap_or_default());
            let line = if words.is_empty() || (kind == "stuck" && !is_told(told.as_deref())) {
                None
            } else {
                let how = asked_of(&kind, &payload).map_or_else(
                    || "answering the lead".to_owned(),
                    |asked| format!("asked “{}”", cut(&asked)),
                );
                Some(format!("- The person, {how}: {}", cut(words)))
            };
            Ok((row.get(3)?, line))
        },
    )?;
    Ok(in_lines(answers))
}

/// Whether a stuck step's answer told its lead something.
fn is_told(payload: Option<&str>) -> bool {
    let answer: Option<Value> = payload.and_then(|payload| serde_json::from_str(payload).ok());
    answer.is_some_and(|answer| answer.get("kind").and_then(Value::as_str) == Some("tell"))
}

/// A preset changed on it, by what it made it, without the parts it says changed with it.
fn shaped(connection: &Connection, thread_id: &str) -> Result<Vec<Said>, ReadError> {
    let notices = rows(
        connection,
        "SELECT content, created_at FROM thread_items
      WHERE thread_id = ?1 AND kind = 'notice' AND undone_at IS NULL ORDER BY sequence",
        [thread_id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let lines = notices.into_iter().map(|(content, at)| {
        let content = Content::read(ThreadItemKind::Notice, &content);
        let title = (content.as_ref())
            .and_then(|content| content.text_of("title"))
            .unwrap_or_default();
        let made = title.split(':').next().unwrap_or(title);
        (at, PRESET_CHANGED.test(title).then(|| format!("- {made}.")))
    });
    Ok(in_lines(lines.collect()))
}

/// What the task's ask became after it started: the person's own words in its thread, their answers to what its lead asked
/// them, what the coordinator passed on for them, and a preset changed on it, oldest first, with what was asked first left
/// out (the brief says that already). Only what was asked: never the lead's words, nor its account of what it did, so the
/// review reads the work against what is wanted rather than against what the lead chose. None where nothing was said since.
pub fn asked_since(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    let thread: Option<String> = first(
        connection,
        "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'",
        [task_id],
        |row| row.get(0),
    )?;
    let Some(thread_id) = thread else {
        return Ok(None);
    };
    let mut said = said_in_thread(connection, task_id, &thread_id)?;
    said.extend(answered(connection, task_id, &thread_id)?);
    said.extend(shaped(connection, &thread_id)?);
    said.sort_by(|one, other| one.at.cmp(&other.at));
    if said.is_empty() {
        return Ok(None);
    }
    // The latest, within the budget: later words take precedence, so earlier ones go first.
    let mut from = said.len();
    let mut kept = 0;
    while let Some(line) = from.checked_sub(1).and_then(|at| said.get(at)) {
        let long = length(&line.line);
        if from < said.len() && kept + long > ALL {
            break;
        }
        kept += long;
        from -= 1;
    }
    let left = if from == 0 {
        String::new()
    } else {
        format!(" (the {from} earliest left out)")
    };
    let lines: Vec<&str> = said
        .iter()
        .skip(from)
        .map(|one| one.line.as_str())
        .collect();
    let mut whole = format!(
        "What was asked after the task started, oldest first{left}. It is the task as it is now: where it \
        differs from the task's description or the first request above, it takes precedence, and work that \
        follows it isn't wrong for leaving the earlier ask behind. It says what is wanted, never that the \
        work is right: review the work against it as hard as against the rest, for what it asks that the work \
        misses."
    );
    whole.push('\n');
    whole.push_str(&lines.join("\n"));
    Ok(Some(whole))
}
