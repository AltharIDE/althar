//! What search finds beside tasks (packages/runtime/src/read/finder/{searchDocuments,finderIndex}.ts): the whole catalogue
//! of what may be found, a page at a time, read from the record and never from a provider; and what is typed, looked for in
//! the index [`crate::finder`] keeps. Only what was said in public is in either, never thoughts or a tool's input.

use std::collections::HashMap;
use std::sync::LazyLock;

use althar_kit::js::{length, trim};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Lane, ReadError};
use althar_wire::generated::{
    FinderQuery, FinderQueryKind, SearchDocument, SearchDocuments, TaskPhase,
};
use regex::Regex;
use rusqlite::types::Value;
use rusqlite::{Connection, Row, params_from_iter};
use serde::Deserialize;

use crate::search::{AsOf, PHASE_JOINS, Standing, match_of, pattern};
use crate::{Queries, Reading};

/// The latest passages the catalogue has, across the profile: a long history stays a bounded read, and a bounded copy in
/// the window.
pub const SAID_KEPT: i64 = 5000;
/// How many passages one statement opens.
const PASSAGE_BATCH: i64 = 128;
/// How many documents a page has.
const PAGE: usize = 200;
/// How many documents what is typed finds.
const RESULTS: usize = 48;
/// The most words that are looked for.
const WORDS: usize = 12;

static TYPED: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\p{L}\p{N}]+"));

/// A document as a statement here has it: from `at`, in the order every one of them says its columns.
fn document(row: &Row<'_>, at: usize) -> rusqlite::Result<SearchDocument> {
    let kind: String = row.get(at + 1)?;
    let kind = FinderQueryKind::deserialize(serde_json::Value::from(kind)).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(at + 1, rusqlite::types::Type::Text, error.into())
    })?;
    Ok(SearchDocument {
        id: row.get(at)?,
        kind,
        project_id: row.get(at + 2)?,
        thread_id: row.get(at + 3)?,
        task_id: row.get(at + 4)?,
        item_id: row.get(at + 5)?,
        title: row.get(at + 6)?,
        body: row.get(at + 7)?,
        r#ref: row.get(at + 8)?,
        url: row.get(at + 9)?,
        changed_at: row.get(at + 10)?,
        state: row.get(at + 11)?,
        extra: Default::default(),
    })
}

/// A kind of document as a page has it: what its ids start with, and those after one, in order.
struct Kind {
    prefix: &'static str,
    sql: &'static str,
}

/// The kinds before what was said, which is read in batches of its own, in the order of their ids.
static BEFORE_SAID: [Kind; 3] = [
    Kind {
        prefix: "conversation:",
        sql: "SELECT 'conversation:' || t.id AS id, 'conversation' AS kind, t.project_id, t.id AS thread_id, NULL AS task_id, NULL AS item_id,
        p.name || '\u{2019}s conversation' AS title, '' AS body, '' AS ref, NULL AS url, t.created_at AS changed_at, '' AS state
      FROM threads t JOIN projects p ON p.id = t.project_id
      WHERE t.kind = 'coordinator' AND p.archived_at IS NULL AND p.kind = 'repository' AND t.id > ?1
      ORDER BY t.id LIMIT ?2",
    },
    Kind {
        prefix: "link:",
        sql: "SELECT 'link:' || l.id AS id, CASE l.kind WHEN 'change' THEN 'pull' ELSE 'issue' END AS kind,
        l.project_id, t.id AS thread_id, l.task_id, NULL AS item_id, coalesce(json_extract(l.snapshot, '$.title'), k.title) AS title,
        coalesce(json_extract(l.snapshot, '$.body'), '') AS body, l.key AS ref, l.url, l.updated_at AS changed_at,
        CASE WHEN l.kind = 'issue' THEN coalesce(json_extract(l.snapshot, '$.status.name'), '')
          WHEN l.state = 'open' AND json_extract(l.snapshot, '$.draft') THEN 'draft'
          ELSE coalesce(l.state, '') END AS state
      FROM external_links l JOIN tasks k ON k.id = l.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        JOIN projects p ON p.id = l.project_id
      WHERE l.kind IN ('change', 'issue') AND p.archived_at IS NULL AND l.id > ?1
        AND coalesce(json_extract(l.snapshot, '$.title'), k.title) != ''
      ORDER BY l.id LIMIT ?2",
    },
    Kind {
        prefix: "note:",
        sql: "SELECT 'note:' || n.id AS id, 'note' AS kind, n.project_id, t.id AS thread_id, NULL AS task_id, NULL AS item_id,
        n.body AS title, n.body, '' AS ref, NULL AS url, n.created_at AS changed_at, '' AS state
      FROM project_notes n LEFT JOIN threads t ON t.project_id = n.project_id AND t.kind = 'coordinator'
        JOIN projects p ON p.id = n.project_id
      WHERE n.dropped_at IS NULL AND p.archived_at IS NULL AND n.body != '' AND n.id > ?1
      ORDER BY n.id LIMIT ?2",
    },
];

/// The last kind.
static TASKS: Kind = Kind {
    prefix: "task:",
    sql: "SELECT 'task:' || k.id AS id, 'task' AS kind, k.project_id, t.id AS thread_id, k.id AS task_id,
        NULL AS item_id, k.title, coalesce(k.request, k.description, '') AS body, k.slug AS ref, NULL AS url,
        coalesce((SELECT max(h.created_at) FROM thread_items h WHERE h.thread_id = t.id AND h.created_at > k.created_at), k.created_at) AS changed_at,
        k.state
      FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' JOIN projects p ON p.id = k.project_id
      WHERE p.archived_at IS NULL AND k.title != '' AND k.id > ?1
      ORDER BY k.id LIMIT ?2",
};

/// The ids of the first and the last of the passages the catalogue has.
const SAID_BETWEEN: &str = "SELECT
        (SELECT id FROM thread_items WHERE kind IN ('user_message', 'agent_message', 'step_result', 'arrival') ORDER BY id DESC LIMIT 1 OFFSET ?1) AS earliest,
        (SELECT id FROM thread_items WHERE kind IN ('user_message', 'agent_message', 'step_result', 'arrival') ORDER BY id DESC LIMIT 1) AS latest";

/// A batch of what was said: the narrow index is gone through first, so where most of the latest passages are hidden or
/// empty, a statement still opens and writes out at most one batch.
const SAID: &str = "WITH batch AS MATERIALIZED (
        SELECT id FROM thread_items WHERE kind IN ('user_message', 'agent_message', 'step_result', 'arrival')
          AND id > ?1 AND id >= ?2 AND id <= ?3
        ORDER BY id LIMIT ?4
      ), passages AS MATERIALIZED (
        SELECT 'said:' || i.id AS id, 'said' AS kind, i.project_id, t.id AS thread_id, t.task_id, i.id AS item_id,
          trim(coalesce(json_extract(i.content, '$.text'), json_extract(i.content, '$.summary'), '') || char(10) ||
            coalesce((SELECT group_concat(coalesce(json_extract(f.value, '$.title') || ' ', '') || json_extract(f.value, '$.claim'), char(10))
              FROM json_each(i.content, '$.findings') f WHERE f.type = 'object'), ''), char(10)) AS title,
          coalesce(json_extract(i.content, '$.built'), '') AS body, coalesce(k.title, 'Conversation') AS ref, NULL AS url,
          i.created_at AS changed_at, '' AS state
        FROM batch JOIN thread_items i ON i.id = batch.id
          JOIN threads t ON t.id = i.thread_id AND t.kind IN ('task', 'coordinator')
          LEFT JOIN tasks k ON k.id = t.task_id LEFT JOIN user_inputs u ON u.id = i.user_input_id
          JOIN projects p ON p.id = i.project_id
        WHERE p.archived_at IS NULL AND (i.kind != 'user_message' OR u.state IN ('queued', 'delivered'))
      )
      SELECT scan.*, passages.*
      FROM (SELECT max(id) AS scanned_through, count(*) AS scanned FROM batch) scan
        LEFT JOIN passages ON passages.title != ''
      ORDER BY passages.id LIMIT ?5";

/// Where a page goes on within a kind: from its first where the page hasn't come to it, past `after` where it stopped
/// there; none where the page is past it.
fn cursor<'a>(after: &'a str, prefix: &str) -> Option<&'a str> {
    if after < prefix {
        return Some("");
    }
    after.strip_prefix(prefix)
}

/// Those of a kind there is still room for.
async fn of_kind(
    queries: &Queries,
    kind: &'static Kind,
    after: &str,
    found: &mut Vec<SearchDocument>,
) -> Result<(), ReadError> {
    let room = (PAGE + 1).saturating_sub(found.len()) as i64;
    let Some(from) = cursor(after, kind.prefix).filter(|_| room > 0) else {
        return Ok(());
    };
    let from = from.to_owned();
    let read = queries.read(Lane::Background, move |connection, _| {
        rows(connection, kind.sql, (from, room), |row| document(row, 0))
    });
    found.extend(read.await?);
    Ok(())
}

/// What was said, of the latest `kept`, a batch at a time.
async fn what_was_said(
    queries: &Queries,
    after: &str,
    kept: i64,
    found: &mut Vec<SearchDocument>,
) -> Result<(), ReadError> {
    let room = |found: &Vec<SearchDocument>| (PAGE + 1).saturating_sub(found.len()) as i64;
    let Some(from) = cursor(after, "said:").filter(|_| kept > 0 && room(found) > 0) else {
        return Ok(());
    };
    type Bounds = (Option<String>, Option<String>);
    let bounds = queries.read(Lane::Background, move |connection, _| {
        first(connection, SAID_BETWEEN, [kept - 1], |row| {
            Ok::<Bounds, _>((row.get(0)?, row.get(1)?))
        })
    });
    let (earliest, latest) = bounds.await?.unwrap_or_default();
    let (earliest, latest) = (earliest.unwrap_or_default(), latest.unwrap_or_default());
    let (mut from, mut remaining) = (from.to_owned(), kept);
    while from < latest && room(found) > 0 && remaining > 0 {
        let most = remaining.min(PASSAGE_BATCH);
        let of = (
            from.clone(),
            earliest.clone(),
            latest.clone(),
            most,
            room(found),
        );
        let batch = queries.read(Lane::Background, move |connection, _| {
            rows(connection, SAID, of, |row| {
                let through: Option<String> = row.get(0)?;
                let scanned: i64 = row.get(1)?;
                let said = row.get::<_, Option<String>>(2)?.is_some();
                let said = said.then(|| document(row, 2)).transpose()?;
                Ok((through, scanned, said))
            })
        });
        let batch = batch.await?;
        let Some((Some(through), scanned, _)) = batch.first() else {
            break;
        };
        let scanned = *scanned;
        from.clone_from(through);
        remaining -= scanned;
        found.extend(batch.into_iter().filter_map(|(_, _, said)| said));
        if scanned < PASSAGE_BATCH {
            break;
        }
    }
    Ok(())
}

/// A task's state as a document says it: its own once it is settled, else where it stands.
fn state_of(phase: TaskPhase, state: String) -> String {
    match phase {
        TaskPhase::Settled => state,
        phase => phase.as_str().to_owned(),
    }
}

/// Where each of these tasks stands.
fn standings(
    connection: &Connection,
    ids: &[String],
) -> Result<HashMap<String, Standing>, ReadError> {
    let ids = serde_json::Value::from(ids).to_string();
    let sql = format!(
        "SELECT k.id AS task_id, {} FROM tasks k {PHASE_JOINS} WHERE k.id IN (SELECT value FROM json_each(?1))",
        include_str!("sql/foundTasks.sql"),
    );
    let read = rows(connection, &sql, [ids], |row| {
        Ok((row.get(0)?, Standing::read(row, 1)?))
    })?;
    Ok(read.into_iter().collect())
}

/// A page of all that may be found, after the document `after`, by the order of their ids: a kind after another. A fresh
/// catalogue read to its end takes the place of the last, so what is gone goes from it too.
pub async fn page(queries: &Queries, after: &str, kept: i64) -> Result<SearchDocuments, ReadError> {
    let mut documents = Vec::new();
    for kind in &BEFORE_SAID {
        of_kind(queries, kind, after, &mut documents).await?;
    }
    what_was_said(queries, after, kept, &mut documents).await?;
    of_kind(queries, &TASKS, after, &mut documents).await?;
    let more = documents.len() > PAGE;
    documents.truncate(PAGE);
    let tasks = documents
        .iter()
        .filter(|one| one.kind == FinderQueryKind::Task);
    let ids: Vec<String> = tasks.filter_map(|one| one.task_id.clone()).collect();
    if !ids.is_empty() {
        let read = queries.read(Lane::Background, move |connection, reading| {
            Ok((standings(connection, &ids)?, AsOf::read(reading)))
        });
        let (mut standing, at) = read.await?;
        let tasks = documents
            .iter_mut()
            .filter(|one| one.kind == FinderQueryKind::Task);
        for task in tasks {
            let of = (task.task_id.as_ref()).and_then(|id| standing.remove_entry(id));
            if let Some((id, standing)) = of {
                task.state = state_of(standing.phase(&id, &at), standing.state);
            }
        }
    }
    let next = documents
        .last()
        .filter(|_| more)
        .map(|last| last.id.clone());
    Ok(SearchDocuments {
        documents,
        next,
        indexed: None,
        indexing: None,
        extra: Default::default(),
    })
}

/// A word as the index looks for it: by how it starts, and by how what it was made from does, where that is a word still.
fn looked_for(word: &str) -> Option<String> {
    let whole = match_of(word)?;
    // The longest ending it has: the first place one is found at.
    let stem = ["ing", "es", "ed", "s"]
        .into_iter()
        .find_map(|ending| word.strip_suffix(ending))
        .filter(|stem| length(stem) >= 3)
        .and_then(match_of);
    Some(match stem {
        Some(stem) => format!("({whole} OR {stem})"),
        None => whole,
    })
}

/// The kinds looked for, as the statement names them; none for none.
fn kinds_of(kinds: Option<Vec<FinderQueryKind>>, typed: bool) -> Option<String> {
    use FinderQueryKind::{Conversation, Issue, Note, Pull, Said, Task};
    let kinds = kinds.unwrap_or_else(|| match typed {
        false => vec![Task],
        true => vec![Task, Pull, Issue, Said, Note, Conversation],
    });
    let named: Vec<String> = kinds
        .iter()
        .map(|kind| format!("'{}'", kind.as_str()))
        .collect();
    (!named.is_empty()).then(|| named.join(", "))
}

/// One look in the index: where it looks, what ranks what it finds, and what it holds it to.
struct Look<'a> {
    from: &'a str,
    score: &'a str,
    held: String,
    /// What `?2` and on are; `?1` is the project.
    given: Vec<Value>,
}

/// What a look finds, best first, and whether the index is still being filled.
fn look(
    connection: &Connection,
    kinds: &str,
    project_id: Option<&str>,
    look: Look<'_>,
    at: &AsOf,
) -> Result<(Vec<SearchDocument>, bool), ReadError> {
    let Look {
        from,
        score,
        held,
        given,
    } = look;
    let scoped = match project_id {
        None => "?1 IS NULL",
        Some(_) => "d.project_id = ?1",
    };
    let sql = format!(
        "WITH hits AS MATERIALIZED (
      SELECT d.source || ':' || d.source_id AS id, d.kind, d.project_id, d.thread_id, d.task_id, d.item_id,
        d.title, d.body, d.ref, d.url, d.changed_at, d.state AS document_state, {score} AS score
      FROM {from} JOIN projects p ON p.id = d.project_id
      WHERE {held} AND p.archived_at IS NULL AND {scoped} AND d.kind IN ({kinds})
        AND NOT EXISTS (SELECT 1 FROM finder_dirty dirty WHERE dirty.source = d.source AND dirty.source_id = d.source_id)
      ORDER BY score, d.changed_at DESC, d.id DESC LIMIT {RESULTS}
    )
    SELECT hits.*, progress.indexing, {}
    FROM (SELECT COUNT(*) < 5 AS indexing FROM finder_progress WHERE done = 1) progress
    LEFT JOIN hits ON 1
    LEFT JOIN tasks k ON hits.kind = 'task' AND k.id = hits.task_id
    {PHASE_JOINS}
    ORDER BY hits.score, hits.changed_at DESC, hits.id DESC",
        include_str!("sql/foundTasks.sql"),
    );
    let project = project_id.map_or(Value::Null, |id| Value::Text(id.to_owned()));
    let given = std::iter::once(project).chain(given);
    let mut indexing = false;
    let read = rows(connection, &sql, params_from_iter(given), |row| {
        let filling: bool = row.get(13)?;
        let found = row.get::<_, Option<String>>(0)?.is_some();
        let found = found.then(|| document(row, 0)).transpose()?;
        // A task's standing, where the document is one that is still there.
        let stands = row.get::<_, Option<String>>(14)?.is_some();
        let standing = stands.then(|| Standing::read(row, 14)).transpose()?;
        Ok((filling, found, standing))
    })?;
    let mut documents = Vec::with_capacity(read.len());
    for (filling, found, standing) in read {
        indexing = filling;
        let Some(mut document) = found else { continue };
        if let Some(standing) = standing {
            let task_id = document.task_id.as_deref().unwrap_or_default();
            document.state = state_of(standing.phase(task_id, at), document.state);
        }
        documents.push(document);
    }
    Ok((documents, indexing))
}

/// What is typed, looked for in the index: the documents that hold every word of it, or any where that is asked, each as
/// the start of a word, best first; with nothing typed, the latest. Where no document holds them, the headings that have a
/// word's letters in their order, as initials are typed; the window ranks these as it does the rest.
pub fn find(
    connection: &Connection,
    reading: &Reading,
    query: FinderQuery,
) -> Result<SearchDocuments, ReadError> {
    let answer = |documents, indexing| SearchDocuments {
        documents,
        next: None,
        indexed: Some(true),
        indexing,
        extra: Default::default(),
    };
    let typed = trim(&query.text);
    let words: Vec<&str> = TYPED
        .find_iter(typed)
        .take(WORDS)
        .map(|word| word.as_str())
        .collect();
    let any = query.match_any == Some(true);
    let kinds = kinds_of(query.kinds, !typed.is_empty());
    let Some(kinds) = kinds.filter(|_| typed.is_empty() || !words.is_empty()) else {
        return Ok(answer(Vec::new(), None));
    };
    let project_id = query.project_id.as_deref();
    let exact = if words.is_empty() {
        Look {
            from: "finder_rows d",
            score: "0.0",
            held: "1".to_owned(),
            given: Vec::new(),
        }
    } else {
        let words: Vec<String> = words.iter().filter_map(|word| looked_for(word)).collect();
        Look {
            from: "finder_match JOIN finder_rows d ON d.id = finder_match.rowid",
            score: "bm25(finder_match, 10, 3, 7)",
            held: "finder_match MATCH ?2".to_owned(),
            given: vec![words.join(if any { " OR " } else { " AND " }).into()],
        }
    };
    let at = AsOf::read(reading);
    let (mut documents, mut indexing) = look(connection, &kinds, project_id, exact, &at)?;
    let short = |word: &&str| (2..=12).contains(&length(word));
    if !any && documents.is_empty() && !words.is_empty() && words.iter().all(short) {
        let spread = |word: &&str| {
            let letters: Vec<String> = word.chars().map(String::from).collect();
            Value::Text(format!("%{}%", letters.join("%")))
        };
        let held =
            (0..words.len()).map(|at| format!("(d.title LIKE ?{0} OR d.ref LIKE ?{0})", at + 2));
        let held = held.collect::<Vec<_>>().join(" AND ");
        let loose = Look {
            from: "finder_rows d",
            score: "0.0",
            held: format!("d.kind IN ('task', 'pull', 'issue', 'conversation') AND ({held})"),
            given: words.iter().map(spread).collect(),
        };
        (documents, indexing) = look(connection, &kinds, project_id, loose, &at)?;
    }
    Ok(answer(documents, Some(indexing)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_looked_for_by_what_it_was_made_from_too() {
        assert_eq!(looked_for("fix").unwrap(), "\"fix\"*");
        assert_eq!(looked_for("boxes").unwrap(), "(\"boxes\"* OR \"box\"*)");
        assert_eq!(
            looked_for("failing").unwrap(),
            "(\"failing\"* OR \"fail\"*)"
        );
        assert_eq!(looked_for("tasks").unwrap(), "(\"tasks\"* OR \"task\"*)");
        assert_eq!(looked_for("used").unwrap(), "\"used\"*");
        assert_eq!(looked_for("ing").unwrap(), "\"ing\"*");
    }

    #[test]
    fn a_page_goes_on_where_the_last_one_stopped() {
        assert_eq!(cursor("", "note:"), Some(""));
        assert_eq!(cursor("link:9", "note:"), Some(""));
        assert_eq!(cursor("note:3", "note:"), Some("3"));
        assert_eq!(cursor("task:1", "note:"), None);
    }
}
