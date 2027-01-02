//! What search finds, kept current as it is written (packages/runtime/src/read/finder/finderIndex.ts): the store's triggers
//! mark what changed of a task, a link, a note, a conversation or what was said (`finder_dirty`), and a loop reads each
//! marked source again into the index, a batch at a time; and fills it for what an older profile held before there was one.

use std::convert::Infallible;
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_record::ledger::Statement;
use althar_record::{Ledger, WriteError, Writing, sql};
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError, Reads};

/// How many sources are read again at once.
const BATCH: i64 = 32;
/// How long after a look that found nothing the index is looked at again.
const EVERY: Duration = Duration::from_millis(300);
/// The same, after one that did some of what waits.
const MORE: Duration = Duration::from_millis(20);

/// What the index is made of: a source, the page of ids after one, and the writes that read its rows again. The ids are
/// one JSON list, where the TypeScript writes each as a parameter.
struct Source {
    name: &'static str,
    page: &'static str,
    clear: Statement,
    fill: Statement,
    acknowledge: Statement,
}

macro_rules! source {
    ($name:literal, $table:literal, $kind:literal, $public:literal) => {
        Source {
            name: $name,
            page: concat!(
                "SELECT id FROM ",
                $table,
                " WHERE id > ?1 ",
                $public,
                " ORDER BY id LIMIT ?2"
            ),
            clear: sql!(concat!(
                "DELETE FROM finder_rows WHERE source = '",
                $name,
                "' AND source_id IN (SELECT value FROM json_each(?1))"
            )),
            fill: sql!(concat!(
                "INSERT INTO finder_rows (source, source_id, kind, project_id, thread_id, task_id, item_id, title, body, ref, url, changed_at, state)
      SELECT '",
                $name,
                "', source_id, ",
                $kind,
                ", project_id, thread_id, task_id, item_id,
        substr(title, 1, 16000), substr(body, 1, 16000), ref, url, changed_at, state
      FROM finder_",
                $name,
                "_source WHERE source_id IN (SELECT value FROM json_each(?1)) AND title != ''"
            )),
            acknowledge: sql!(concat!(
                "DELETE FROM finder_dirty WHERE source = '",
                $name,
                "' AND source_id IN (SELECT value FROM json_each(?1))"
            )),
        }
    };
}

/// In the order an older profile's are read.
static SOURCES: [Source; 5] = [
    source!("task", "tasks", "'task'", ""),
    source!("link", "external_links", "kind", ""),
    source!("note", "project_notes", "'note'", ""),
    source!("conversation", "threads", "'conversation'", ""),
    source!(
        "said",
        "thread_items",
        "'said'",
        "AND kind IN ('user_message', 'agent_message', 'step_result', 'arrival')"
    ),
];

/// Why the index couldn't be brought up to date.
#[derive(Debug, thiserror::Error)]
pub enum FinderError {
    /// What changed couldn't be read.
    #[error(transparent)]
    Read(#[from] ReadError),
    /// What was read couldn't be written.
    #[error(transparent)]
    Write(#[from] WriteError),
}

/// Reads a source's rows again for these ids. The source is read in the transaction that acknowledges what was marked: a
/// change made meanwhile is in this batch, or leaves its mark behind.
fn replace(writing: &Writing<'_>, source: &Source, ids: &str) -> Result<(), WriteError> {
    writing.run(source.clear, [ids])?;
    writing.run(source.fill, [ids])?;
    Ok(())
}

fn list(ids: Vec<String>) -> String {
    serde_json::Value::from(ids).to_string()
}

/// Reads again what is marked, a batch of it, and a batch of what an older profile held (`updateFinder`): whether there
/// may be more.
pub async fn update(reads: &Reads, ledger: &Ledger) -> Result<bool, FinderError> {
    let dirty: Vec<(String, String)> = reads
        .run(Lane::Background, |connection| {
            rows(
                connection,
                "SELECT source, source_id FROM finder_dirty ORDER BY rowid LIMIT ?1",
                [BATCH],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await?;
    let found = !dirty.is_empty();
    if found {
        ledger
            .write(None, move |writing| {
                // Each source once, in the order the first of it was marked.
                let mut groups: Vec<(&Source, Vec<String>)> = Vec::new();
                for (name, id) in dirty {
                    if let Some((_, ids)) = groups.iter_mut().find(|(of, _)| of.name == name) {
                        ids.push(id);
                    } else if let Some(source) = SOURCES.iter().find(|source| source.name == name) {
                        groups.push((source, vec![id]));
                    }
                }
                for (source, ids) in groups {
                    let ids = list(ids);
                    replace(writing, source, &ids)?;
                    writing.run(source.acknowledge, [&ids])?;
                }
                Ok::<_, WriteError>(())
            })
            .await?;
    }
    // What an older profile held fills even while agents keep changing more.
    let progress: Vec<(String, String, i64)> = reads
        .run(Lane::Background, |connection| {
            rows(
                connection,
                "SELECT source, after_id, done FROM finder_progress",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await?;
    let at = |source: &Source| progress.iter().find(|(name, ..)| name == source.name);
    let next = (SOURCES.iter()).find(|source| at(source).is_none_or(|(_, _, done)| *done != 1));
    let Some(source) = next else {
        return Ok(found);
    };
    let after = at(source).map_or(String::new(), |(_, after, _)| after.clone());
    let from = after.clone();
    let ids: Vec<String> = reads
        .run(Lane::Background, move |connection| {
            rows(connection, source.page, (from, BATCH), |row| row.get(0))
        })
        .await?;
    ledger
        .write(None, move |writing| {
            let done = (ids.len() as i64) < BATCH;
            let last = ids.last().cloned().unwrap_or(after);
            if !ids.is_empty() {
                replace(writing, source, &list(ids))?;
            }
            writing.run(
                sql!(
                    "INSERT INTO finder_progress (source, after_id, done)
      VALUES (?1, ?2, ?3)
      ON CONFLICT (source) DO UPDATE SET after_id = excluded.after_id, done = excluded.done"
                ),
                (source.name, last, done),
            )?;
            Ok::<_, WriteError>(())
        })
        .await?;
    Ok(true)
}

/// Keeps the index current while `scope` is open.
pub fn index(background: &Background, scope: &Scope, reads: Reads, ledger: Ledger) {
    background.run("Finder.index", scope, move |looks| async move {
        looks.sleep(EVERY).await;
        loop {
            let updated = looks.round(async {
                // One that fails is said here, and its round goes on: the marks it left are read at the next.
                let more = update(&reads, &ledger).await.unwrap_or_else(|error| {
                    tracing::warn!(error = %error, "Could not update search");
                    false
                });
                Ok::<_, Infallible>(more)
            });
            let Ok(more) = updated.await;
            looks.sleep(if more { MORE } else { EVERY }).await;
        }
    });
}
