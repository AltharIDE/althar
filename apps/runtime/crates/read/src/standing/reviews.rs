//! A task's reviews for its card: someone else's pull request it reviews (`reviewBriefOf`, packages/runtime/src/workflow/
//! reviews/reviews.ts), the review it was offered (`reviewOfferOf`, offer.ts there), and the one after a merge
//! (`afterMergeOf`, packages/runtime/src/read/queries/standing.ts).

use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use crate::json::{is_true, parse, text, text_or_none};

fn is_there(connection: &Connection, sql: &str, task_id: &str) -> Result<bool, ReadError> {
    Ok(first(connection, sql, [task_id], |_| Ok(()))?.is_some())
}

/// A pull request as a review task keeps it, read: none where it isn't of that shape.
fn reviewed(snapshot: &str) -> Option<Value> {
    let kept = parse(snapshot);
    let texts = ["url", "title", "author", "head", "base", "baseCommit"];
    let numbers = ["additions", "deletions", "changedFiles"];
    let list = |value: &Value| {
        value
            .as_array()
            .is_some_and(|list| list.iter().all(Value::is_string))
    };
    let words = kept.get("words")?;
    let whole = texts.iter().all(|key| text_or_none(&kept, key).is_some())
        && ["noun", "short", "prefix"]
            .iter()
            .all(|key| text_or_none(words, key).is_some())
        && ["member", "outside"]
            .iter()
            .all(|key| kept.get(key).is_some_and(Value::is_boolean))
        && (numbers.iter()).all(|key| kept.get(key).is_some_and(|n| n.is_null() || n.is_number()))
        && kept.get("number").is_some_and(Value::is_number)
        && kept.get("repository").is_some_and(list)
        && kept
            .get("fork")
            .is_some_and(|fork| fork.is_null() || list(fork));
    whole.then_some(kept)
}

/// The pull request's facts a review task's card shows; null for a task that isn't a review, or has work of its own.
pub fn brief(connection: &Connection, task_id: &str) -> Result<Value, ReadError> {
    let link: Option<(String, String)> = first(
        connection,
        "SELECT product, snapshot FROM external_links WHERE task_id = ?1 AND kind = 'review' AND connection_id IS NOT NULL
      ORDER BY created_at LIMIT 1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((product, review)) =
        link.and_then(|(product, kept)| Some((product, reviewed(&kept)?)))
    else {
        return Ok(Value::Null);
    };
    if is_there(
        connection,
        "SELECT 1 FROM folders WHERE task_id = ?1 AND access = 'write' AND state <> 'cleaned' LIMIT 1",
        task_id,
    )? {
        return Ok(Value::Null);
    }
    let latest: Option<(Option<String>, String)> = first(
        connection,
        "SELECT verdict, comments FROM review_drafts WHERE task_id = ?1 AND state <> 'discarded'
      ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let posted: Option<Value> = first(
        connection,
        "SELECT review_url, decided_at FROM review_drafts WHERE task_id = ?1 AND state = 'posted'
      ORDER BY decided_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| {
            let (url, at): (Option<String>, Option<String>) = (row.get(0)?, row.get(1)?);
            Ok(json!({ "url": url, "at": at }))
        },
    )?;
    let trust: Option<Option<String>> = first(
        connection,
        "SELECT trust FROM folders WHERE task_id = ?1 AND access = 'read' ORDER BY created_at LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let comments = latest
        .as_ref()
        .map_or(Value::Null, |(_, comments)| parse(comments));
    let kept: Vec<&Value> = (comments.as_array().into_iter().flatten())
        .filter(|comment| is_true(comment, "kept"))
        .collect();
    let repository: Vec<&str> = (review["repository"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect();
    let mut brief = json!({
        "product": product,
        "repository": repository.join("/"),
        "number": review["number"],
        "url": review["url"],
        "title": review["title"],
        "author": review["author"],
        "outside": review["outside"],
        "additions": review["additions"],
        "deletions": review["deletions"],
        "findings": kept.len(),
        "blocking": kept.iter().filter(|comment| text(comment, "severity") == "blocking").count(),
        "verdict": latest.and_then(|(verdict, _)| verdict),
        "posted": posted,
        "waiting": is_there(connection, "SELECT id FROM review_drafts WHERE task_id = ?1 AND state IN ('pending', 'posting', 'failed', 'uncertain') LIMIT 1", task_id)?,
        "drafted": is_there(connection, "SELECT id FROM review_drafts WHERE task_id = ?1 LIMIT 1", task_id)?,
    });
    if let Some(trust) = trust.flatten() {
        brief["trust"] = trust.into();
    }
    Ok(brief)
}

/// Whether a draft of its review waits for the person.
pub fn draft_waits(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    is_there(
        connection,
        "SELECT id FROM review_drafts WHERE task_id = ?1 AND state IN ('pending', 'failed', 'uncertain') LIMIT 1",
        task_id,
    )
}

/// The review offered this task, while the offer stands: one was offered, it could still be added, and nobody turned it
/// down or added it. `shown` is where its change stands, `steps` its plan's.
pub fn offer(
    connection: &Connection,
    task_id: &str,
    steps: &[Value],
    shown: Option<&str>,
) -> Result<Option<Value>, ReadError> {
    let reviewed =
        (steps.iter()).any(|step| text(step, "key") == "review" && !is_true(step, "skipped"));
    let implements = steps.iter().any(|step| text(step, "key") == "implement");
    if reviewed || shown == Some("merged") || !implements {
        return Ok(None);
    }
    let offered: Option<(String, i64)> = first(
        connection,
        "SELECT payload, sequence FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ?1
        AND type = 'task.review_offered' ORDER BY sequence DESC LIMIT 1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((payload, sequence)) = offered else {
        return Ok(None);
    };
    let answered = first(
        connection,
        "SELECT 1 AS one FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ?1
        AND (type = 'task.review_offer_declined' OR (type = 'task.review_offer_accepted' AND sequence > ?2)) LIMIT 1",
        (task_id, sequence),
        |_| Ok(()),
    )?;
    let offered = parse(&payload);
    let Some(agent) = text_or_none(&offered, "agentId").filter(|_| answered.is_none()) else {
        return Ok(None);
    };
    let Some(model) = offered
        .get("model")
        .filter(|one| one.is_null() || one.is_string())
    else {
        return Ok(None);
    };
    let mut step = Map::new();
    step.insert("key".to_owned(), "review".into());
    step.insert("agentId".to_owned(), agent.into());
    step.insert("model".to_owned(), model.clone());
    match offered.get("effort") {
        None | Some(Value::Null) => {}
        Some(Value::String(effort)) => {
            step.insert("effort".to_owned(), effort.as_str().into());
        }
        Some(_) => return Ok(None),
    }
    step.insert("skipped".to_owned(), false.into());
    Ok(Some(step.into()))
}

/// A task's review after a merge that the card says: one whose findings wait on the person first, else one under way or owed.
pub fn after_merge(connection: &Connection, task_id: &str) -> Result<Option<Value>, ReadError> {
    first(
        connection,
        "SELECT r.url, r.number, r.state, json_array_length(r.findings) AS findings,
          (SELECT json_extract(l.snapshot, '$.words.prefix') FROM external_links l WHERE l.url = r.url AND l.task_id = r.task_id LIMIT 1) AS prefix
        FROM merge_reviews r WHERE r.task_id = ?1 AND r.state IN ('owed', 'running', 'found')
        ORDER BY r.state = 'found' DESC, r.updated_at DESC LIMIT 1",
        [task_id],
        |row| {
            let number: Option<i64> = row.get(1)?;
            let found = row.get::<_, String>(2)? == "found";
            let findings: Option<i64> = row.get(3)?;
            let prefix = row.get::<_, Option<String>>(4)?.unwrap_or_else(|| "#".to_owned());
            Ok(json!({
                "url": row.get::<_, String>(0)?,
                "words": number.map_or_else(|| "the pull request".to_owned(), |number| format!("{prefix}{number}")),
                "state": if found { "found" } else { "running" },
                "findings": if found { findings.unwrap_or(0) } else { 0 },
            }))
        },
    )
}
