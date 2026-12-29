//! A task's issues and pull requests as its thread has them (`linksOf`, packages/runtime/src/read/queries/kit.ts): each
//! issue whole, as its tracker last said, and each pull request with how it went at each head it was at (`withChecksWent`,
//! read/queries/thread.ts, DEV-200).

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use serde_json::{Map, Value, json};

use super::checks_went::{Heard, checks_went_of, heard_of, review_asked};
use crate::change::PRODUCTS;
use crate::json::{is_true, parse, text, text_or_null};
use crate::merge_needs::Change;
use crate::standing::facts::Facts;
use crate::standing::links;

const CATEGORIES: [&str; 5] = ["triage", "backlog", "started", "done", "cancelled"];

struct Issue {
    id: String,
    product: String,
    reference: String,
    key: String,
    url: String,
    seen: Value,
    connection_id: Option<String>,
    part_of: bool,
}

impl Issue {
    /// As its tracker last said; none on a tracker Althar doesn't know.
    fn summary(&self) -> Option<Value> {
        if !PRODUCTS.contains(&self.product.as_str()) {
            return None;
        }
        let none = Value::Null;
        let status = self.seen.get("status").unwrap_or(&none);
        let category = text(status, "category");
        let priority = self.seen.get("priority").filter(|one| !one.is_null());
        Some(json!({
            "product": self.product,
            "ref": self.reference,
            "key": self.key,
            "title": text_or_null(&self.seen, "title").unwrap_or_else(|| self.key.clone()),
            "url": self.url,
            "status": {
                "name": text_or_null(status, "name").unwrap_or_else(|| "Todo".to_owned()),
                "category": if CATEGORIES.contains(&category) { category } else { "todo" },
            },
            "priority": priority.map(|one| json!({ "level": text(one, "level"), "name": text(one, "name") })),
            "container": text_or_null(&self.seen, "container"),
        }))
    }
}

fn issues(facts: &Facts<'_>, task_id: &str) -> Result<Vec<Issue>, ReadError> {
    rows(
        facts.connection,
        "SELECT id, product, ref, key, url, snapshot, connection_id, part_of FROM external_links
        WHERE task_id = ?1 AND kind = 'issue' ORDER BY created_at, rowid",
        [task_id],
        |row| {
            Ok(Issue {
                id: row.get(0)?,
                product: row.get(1)?,
                reference: row.get(2)?,
                key: row.get(3)?,
                url: row.get(4)?,
                seen: parse(&row.get::<_, String>(5)?),
                connection_id: row.get(6)?,
                part_of: row.get::<_, i64>(7)? == 1,
            })
        },
    )
}

/// What a thread's task says of them, by its fields.
pub fn links(
    facts: &Facts<'_>,
    task_id: &str,
    thread_id: &str,
) -> Result<Map<String, Value>, ReadError> {
    let issues = issues(facts, task_id)?;
    let changes = links::links(facts, task_id)?.changes;
    let mut said = Map::new();
    let first = issues.first();
    let mut put = |key: &str, value: Value| said.insert(key.to_owned(), value);
    put("issue", first.and_then(Issue::summary).unwrap_or_default());
    let connection = first.and_then(|issue| issue.connection_id.clone());
    put("issueConnection", connection.into());
    // It does only part of its issue: its merge comments rather than closing it.
    if first.is_some_and(|issue| issue.part_of) {
        put("issuePartOf", true.into());
    }
    // Each issue it came from, on any trackers, in the order they were tied to it: the first is the one a task always had.
    let from = issues.iter().filter_map(|issue| {
        let mut said = issue.summary()?;
        if issue.part_of {
            said["partOf"] = true.into();
        }
        said["link"] = issue.id.as_str().into();
        said["connectionId"] = issue.connection_id.clone().into();
        Some(said)
    });
    put("fromIssues", from.collect());
    let changes = with_checks_went(facts, task_id, thread_id, changes)?;
    put("changes", changes.into_iter().map(Value::Object).collect());
    Ok(said)
}

/// A pull request Althar opened, from when.
struct Opened {
    id: String,
    url: String,
    since: String,
}

/// Each with how it went, for each one Althar opened: what was heard of it at each head, in order, and when its lead was
/// asked for changes once it was open, by the person from their window or a paired device, or by a review step's findings.
/// One attached to the task it says nothing of.
fn with_checks_went(
    facts: &Facts<'_>,
    task_id: &str,
    thread_id: &str,
    mut changes: Vec<Change>,
) -> Result<Vec<Change>, ReadError> {
    if changes.is_empty() {
        return Ok(changes);
    }
    let connection = facts.connection;
    let opened: Vec<Option<Opened>> = rows(
        connection,
        "SELECT id, snapshot, created_at FROM external_links WHERE task_id = ?1 AND kind = 'change'",
        [task_id],
        |row| {
            let kept = parse(&row.get::<_, String>(1)?);
            Ok((!is_true(&kept, "attached")).then_some(Opened {
                id: row.get(0)?,
                url: text(&kept, "url").to_owned(),
                since: row.get(2)?,
            }))
        },
    )?;
    let opened: Vec<Opened> = opened.into_iter().flatten().collect();
    let Some(since) = opened.iter().map(|link| link.since.as_str()).min() else {
        return Ok(changes);
    };
    let ids: Vec<&str> = opened.iter().map(|link| link.id.as_str()).collect();
    let heard: Vec<(String, Option<Heard>)> = rows(
        connection,
        "SELECT subject_id, kind, payload, observed_at FROM observations
        WHERE subject_type = 'external_link' AND kind IN ('checks', 'checks_running', 'pushed', 'review')
          AND subject_id IN (SELECT value FROM json_each(?1))
        ORDER BY observed_at, rowid",
        [json!(ids).to_string()],
        |row| {
            let (kind, payload): (String, String) = (row.get(1)?, row.get(2)?);
            let at: String = row.get(3)?;
            Ok((row.get(0)?, heard_of(&kind, &payload, &at)))
        },
    )?;
    // Asked for changes: by the person, or by a review step of Althar's that found something for the lead to settle.
    let mut asked: Vec<String> = rows(
        connection,
        "SELECT i.accepted_at FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
        WHERE i.thread_id = ?1 AND a.kind = 'person' AND i.sender_kind IN ('window', 'paired_device')
          AND i.state IN ('queued', 'delivered') AND i.accepted_at >= ?2",
        [thread_id, since],
        |row| row.get(0),
    )?;
    let reviewed: Vec<(String, String)> = rows(
        connection,
        "SELECT content, created_at FROM thread_items
        WHERE thread_id = ?1 AND kind = 'step_result' AND step = 'review' AND undone_at IS NULL AND created_at >= ?2",
        [thread_id, since],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let found = reviewed
        .into_iter()
        .filter(|(content, _)| review_asked(content));
    asked.extend(found.map(|(_, at)| at));
    for change in &mut changes {
        let url = links::said(change, "url");
        let Some(link) = opened.iter().find(|one| one.url == url) else {
            continue;
        };
        let its: Vec<Heard> = (heard.iter())
            .filter(|(id, _)| *id == link.id)
            .filter_map(|(_, heard)| heard.clone())
            .collect();
        let asked: Vec<String> = (asked.iter())
            .filter(|at| **at >= link.since)
            .cloned()
            .collect();
        let head = change.get("head").and_then(Value::as_str);
        if let Some(went) = checks_went_of(&its, &asked, head) {
            change.insert("checksWent".to_owned(), went);
        }
    }
    Ok(changes)
}
