//! What a step's agent last did before it ended without its report (packages/runtime/src/store/threads/lastDone.ts;
//! DEV-311), in words for the person: the card and the task's thread said only that it stopped, and its own thread, a
//! review's, is out of sight. A call Althar refused comes first, with Althar's reason, as it is what most often stops one;
//! then how its turn ended, where it failed, and its last words.

use althar_kit::js::{self, patterns};
use althar_record::json::Json;
use rusqlite::Connection;

use crate::reads::{ReadError, first};

/// How a turn ended, as the agent said: an error's class and words, or why it stopped.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ended<'a> {
    pub error_class: Option<&'a str>,
    pub failure: Option<&'a str>,
    pub stop_reason: Option<&'a str>,
}

/// Which work it is about: the step's attempt that failed, and the turn that just ended in it.
#[derive(Clone, Copy, Debug)]
pub struct Failed<'a> {
    pub attempt_id: &'a str,
    pub turn_id: &'a str,
}

/// How much of its last words is said: about two lines of the card.
const SAID_AT_MOST: usize = 240;

fn ended_words(error_class: &str) -> Option<&'static str> {
    Some(match error_class {
        "usage_limit" => "Its turn ended on a usage limit.",
        "context_full" => "Its context filled up.",
        "session_lost" => "Its session was lost.",
        "auth_required" => "It was signed out.",
        "invalid_request" => "Its service refused the request.",
        "transient" => "Its service kept failing.",
        _ => return None,
    })
}

patterns! {
    SPACE = new(r"\s+");
    TRAILING = new(r"[\s,;:.]+$");
}

/// A text cut to `most` characters at a word, on one line.
pub fn clipped(text: &str, most: usize) -> String {
    let line = SPACE.replace_all(text, " ");
    let line = js::trim(&line);
    if js::length(line) <= most {
        return line.to_owned();
    }
    let cut = js::slice_to(line, most);
    let at_word = cut.rsplit_once(' ').map(|(before, _)| before);
    let cut = at_word
        .filter(|before| js::length(before) * 2 > most)
        .unwrap_or(&cut);
    format!("{}…", TRAILING.without_first(cut))
}

/// A sentence's end, where it has none.
fn sentence(words: String) -> String {
    if words.ends_with(['.', '!', '?', '…', '”']) {
        words
    } else {
        format!("{words}.")
    }
}

/// Text an item keeps, where it says anything.
fn text_of(content: &str, key: &str) -> Option<String> {
    let kept = Json::parse(content).ok()?;
    let text = kept.text_of(key)?;
    (!js::trim(text).is_empty()).then(|| text.to_owned())
}

/// What the step's agent last did in the attempt that failed, in a sentence or three; none where it did nothing to say. Only
/// what the session of the turn that ended did since the attempt began, its reminder's turn included: a step's thread spans
/// the agents it was handed to and the rounds before, whose calls and words aren't this one's.
pub fn last_done(
    connection: &Connection,
    thread_id: &str,
    failed: Failed<'_>,
    turn: Ended<'_>,
) -> Result<Option<String>, ReadError> {
    let scope: Option<(Option<String>, Option<String>)> = first(
        connection,
        "SELECT d.provider_session_id,
        (SELECT coalesce(a.started_at, a.admitted_at) FROM node_attempts a WHERE a.id = ?1)
      FROM turn_deliveries d WHERE d.id = ?2",
        [failed.attempt_id, failed.turn_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((session_id, since)) = scope else {
        return Ok(None);
    };
    let since = since.unwrap_or_default();
    let latest = |kind: &str| {
        first(
            connection,
            "SELECT content FROM thread_items
      WHERE thread_id = ?1 AND kind = ?4 AND provider_session_id = ?2 AND created_at >= ?3
        AND undone_at IS NULL
      ORDER BY sequence DESC LIMIT 1",
            (thread_id, &session_id, &since, kind),
            |row| row.get::<_, String>(0),
        )
    };
    // Each refusal matched to its own call: the same session, and that call in it.
    let refused: Option<(String, Option<String>)> = first(
        connection,
        "SELECT i.content, d.reason FROM thread_items i
      JOIN permission_requests r ON r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
      JOIN decisions d ON d.permission_request_id = r.id AND d.outcome = 'reject'
      WHERE i.thread_id = ?1 AND i.kind = 'tool_call' AND i.provider_session_id = ?2
        AND i.created_at >= ?3 AND i.undone_at IS NULL
      ORDER BY i.sequence DESC, d.decided_at DESC, d.id DESC LIMIT 1",
        (thread_id, &session_id, &since),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut words = Vec::new();
    if let Some((call, reason)) = refused {
        let title = text_of(&call, "title");
        let call = title.map_or("a call of its".to_owned(), |title| {
            format!("its call {}", clipped(&title, 80))
        });
        let reason = reason.filter(|reason| !js::trim(reason).is_empty());
        words.push(match reason {
            Some(reason) => {
                let reason = sentence(clipped(&reason, SAID_AT_MOST));
                format!("Althar refused {call}: {reason}")
            }
            None => format!("Althar refused {call}."),
        });
    } else if let Some(last) = latest("tool_call")?
        && let Some(title) = text_of(&last, "title")
    {
        let title = clipped(&title, 80);
        words.push(if text_of(&last, "status").as_deref() == Some("failed") {
            format!("Its last call, {title}, failed.")
        } else {
            format!("Its last call was {title}.")
        });
    }
    if let Some(failure) = turn.failure.filter(|failure| !js::trim(failure).is_empty()) {
        let failure = sentence(clipped(failure, SAID_AT_MOST));
        words.push(format!("It ended on: {failure}"));
    } else if let Some(ended) = turn.error_class.and_then(ended_words) {
        words.push(ended.to_owned());
    } else if turn.stop_reason == Some("max_tokens") {
        words.push("Its output ran out.".to_owned());
    }
    let said = latest("agent_message")?.and_then(|said| text_of(&said, "text"));
    if let Some(said) = said {
        words.push(format!("It last said: “{}”", clipped(&said, SAID_AT_MOST)));
    }
    Ok((!words.is_empty()).then(|| words.join(" ")))
}
