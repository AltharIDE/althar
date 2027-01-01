//! Each task's row of text in the store's full-text index (packages/runtime/src/store/threads/searchRows.ts; ADR-035),
//! which search finds tasks by: its title; what the person asked of it; what its lead reported; its pull requests' numbers
//! and its issue's key; its branches; and the files its lead changed, as its tool calls name them. Written in the
//! transaction of what changes one of those, from what the store holds then: nothing reads git or a worktree.

use althar_kit::background::{AfterOpen, Background, Scope};
use althar_kit::js;
use althar_record::{Ledger, Writing, sql};
use althar_rules::paths::Paths;

use crate::acts::ActError;
use crate::reads::{Lane, ReadError, Reads, first, rows};
use crate::system::paths;
use rusqlite::Connection;

/// How much of each kind of text a row keeps: enough to be found by, never a whole log pasted in.
const KEPT: usize = 20_000;
/// How many files a row names, most recently changed first.
const FILES_KEPT: usize = 400;

/// How many tasks are written in one transaction as the index is filled.
const BATCH: i64 = 50;

/// What a row says of its task.
#[derive(Debug, PartialEq)]
struct SearchRow {
    title: String,
    asked: String,
    summaries: String,
    refs: String,
    files: String,
    /// The latest of what it is found by: kept, so the same row written again later is no newer.
    changed_at: String,
}

/// Parts on lines of their own, but for those that say nothing, as far as a row keeps them.
fn keep<S: AsRef<str>>(parts: &[S]) -> String {
    let parts: Vec<&str> = parts.iter().map(AsRef::as_ref).collect();
    js::slice_to(&parts.join("\n"), KEPT)
}

/// A file a tool call names, as the task knows it (`fileOf`): inside one of its worktrees, from there; with several, under
/// its folder's name; none for one outside them.
fn file_of(paths: &Paths, path: &str, worktrees: &[String]) -> Option<String> {
    if !paths.is_absolute(path) {
        return Some(path.to_owned());
    }
    // A worktree's own folder ends at `/`, or at this system's separator; what follows is written with `/`.
    let within = worktrees.iter().find_map(|worktree| {
        let rest = path.strip_prefix(worktree.trim_end_matches(['\\', '/']))?;
        let from = ["/", paths.separator()]
            .iter()
            .find_map(|end| rest.strip_prefix(end))?;
        Some((worktree, from))
    });
    let (worktree, from) = within?;
    let relative = from.replace(paths.separator(), "/");
    Some(if worktrees.len() > 1 {
        format!("{}/{relative}", paths.basename(worktree))
    } else {
        relative
    })
}

/// Writes a task's row from what the store holds of it now (`indexTask`): one upsert, or nothing where it holds the same
/// already, or where there is no such task.
pub fn index_task(writing: &Writing<'_>, task_id: &str) -> Result<(), ActError> {
    let found = writing.read(|connection| {
        let Some((project_id, row)) = row_of(connection, task_id)? else {
            return Ok(None);
        };
        let was = first(
            connection,
            "SELECT title, asked, summaries, refs, files, changed_at FROM task_search_rows WHERE task_id = ?1",
            [task_id],
            |row| {
                Ok(SearchRow {
                    title: row.get(0)?,
                    asked: row.get(1)?,
                    summaries: row.get(2)?,
                    refs: row.get(3)?,
                    files: row.get(4)?,
                    changed_at: row.get(5)?,
                })
            },
        )?;
        Ok::<_, ActError>((was.as_ref() != Some(&row)).then_some((project_id, row)))
    })?;
    let Some((project_id, row)) = found else {
        return Ok(());
    };
    writing.run(
        sql!(
            "INSERT INTO task_search_rows (task_id, project_id, title, asked, summaries, refs, files, changed_at)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
    ON CONFLICT (task_id) DO UPDATE SET title = excluded.title, asked = excluded.asked, summaries = excluded.summaries,
      refs = excluded.refs, files = excluded.files, changed_at = excluded.changed_at"
        ),
        (
            task_id,
            project_id,
            row.title,
            row.asked,
            row.summaries,
            row.refs,
            row.files,
            row.changed_at,
        ),
    )?;
    Ok(())
}

/// The tasks that have no row, some of them: those made before the index.
fn unindexed(connection: &Connection) -> Result<Vec<String>, ReadError> {
    let missing = "SELECT k.id FROM tasks k WHERE NOT EXISTS (SELECT 1 FROM task_search_rows r WHERE r.task_id = k.id) LIMIT ?1";
    rows(connection, missing, [BATCH], |row| row.get(0))
}

/// Writes a row for every task that has none (`backfill`), a few in a transaction, so whatever else waits on the store goes
/// between. Where each has one already, it is one read.
pub async fn index_missing(ledger: &Ledger, reads: &Reads) -> Result<(), ActError> {
    let mut before = Vec::new();
    loop {
        let missing = reads.run(Lane::Background, unindexed).await?;
        // None left; or the same again, which would never end.
        if missing.is_empty() || missing == before {
            return Ok(());
        }
        before.clone_from(&missing);
        let indexing = ledger.write(None, move |writing| {
            missing
                .iter()
                .try_for_each(|task| index_task(writing, task))
        });
        indexing.await?;
        tokio::task::yield_now().await;
    }
}

/// Fills the index in the background once the first screen is there (`fillIndex`): an Althar before this one may have been
/// closed before it had, and a task search doesn't find is as good as gone.
pub fn fill_index(
    (ledger, reads): (Ledger, Reads),
    gate: AfterOpen,
    background: &Background,
    scope: &Scope,
) {
    background.after_open("Search.fill", scope, gate, async move {
        if let Err(error) = index_missing(&ledger, &reads).await {
            tracing::warn!(%error, "Could not index the tasks made before search");
        }
    });
}

/// Writes the row of the task a thread is of, its own or a step's; nothing for the coordinator's (`indexThread`).
pub fn index_thread(writing: &Writing<'_>, thread_id: &str) -> Result<(), ActError> {
    let task: Option<Option<String>> = writing.read(|connection| {
        first(
            connection,
            "SELECT task_id FROM threads WHERE id = ?1",
            [thread_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    match task.flatten() {
        Some(task_id) => index_task(writing, &task_id),
        None => Ok(()),
    }
}

/// A task as its row starts from it.
struct Asked {
    project_id: String,
    title: String,
    description: String,
    request: Option<String>,
    created_at: String,
}

/// What a task's row says, with its project.
fn row_of(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<(String, SearchRow)>, ReadError> {
    let task = first(
        connection,
        "SELECT project_id, title, description, request, created_at FROM tasks WHERE id = ?1",
        [task_id],
        |row| {
            Ok(Asked {
                project_id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                request: row.get(3)?,
                created_at: row.get(4)?,
            })
        },
    )?;
    let Some(task) = task else {
        return Ok(None);
    };
    // What the person said to its lead: never what Althar or the coordinator passed on, nor what they took back.
    let asked: Vec<(String, String)> = rows(
        connection,
        "SELECT u.body, u.accepted_at AS at FROM user_inputs u
    JOIN threads t ON t.id = u.thread_id AND t.kind = 'task'
    JOIN actors a ON a.id = u.author_actor_id AND a.kind = 'person'
    WHERE t.task_id = ?1 AND u.state IN ('queued', 'delivered')
      AND NOT EXISTS (SELECT 1 FROM thread_items i WHERE i.user_input_id = u.id AND i.undone_at IS NOT NULL)
    ORDER BY u.sequence",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let reports: Vec<(Option<String>, Option<String>, String)> = rows(
        connection,
        "SELECT json_extract(i.content, '$.summary') AS summary, json_extract(i.content, '$.built') AS built, i.created_at AS at
    FROM thread_items i JOIN threads t ON t.id = i.thread_id
    WHERE t.task_id = ?1 AND i.undone_at IS NULL AND i.kind = 'step_result' AND i.step IN ('implement', 'settle')
    ORDER BY i.created_at, i.sequence",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let links: Vec<(String, String, String)> = rows(
        connection,
        "SELECT key, ref, created_at AS at FROM external_links WHERE task_id = ?1 ORDER BY created_at",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    // Its branches once made: a plain task's has none until its lead changes the repository.
    let branches: Vec<String> = rows(
        connection,
        "SELECT branch FROM folders WHERE task_id = ?1 AND branched_at IS NOT NULL
    UNION SELECT c.branch FROM repository_changes c JOIN change_sets s ON s.id = c.change_set_id WHERE s.task_id = ?1",
        [task_id],
        |row| row.get(0),
    )?;
    let files = files_of(connection, task_id)?;
    // What they asked for, its description where that says more, then what they wrote after.
    let request = task.request.unwrap_or_default();
    let says_more = !request.contains(&task.description);
    let mut said = vec![request];
    said.extend(says_more.then_some(task.description));
    said.extend(asked.iter().map(|(body, _)| body.clone()));
    said.retain(|text| !js::trim(text).is_empty());
    let mut summaries: Vec<&str> = (reports.iter())
        .flat_map(|(summary, built, _)| [summary.as_deref(), built.as_deref()])
        .flatten()
        .collect();
    summaries.retain(|text| !js::trim(text).is_empty());
    let mut refs: Vec<&str> = Vec::new();
    let named = links.iter().flat_map(|(key, of, _)| [key, of]);
    for one in named.chain(&branches) {
        if !refs.contains(&one.as_str()) {
            refs.push(one);
        }
    }
    let times = [&task.created_at]
        .into_iter()
        .chain(asked.iter().map(|(_, at)| at))
        .chain(reports.iter().map(|(_, _, at)| at))
        .chain(links.iter().map(|(_, _, at)| at));
    let changed_at = times.max().cloned().unwrap_or_default();
    let row = SearchRow {
        title: task.title,
        asked: keep(&said),
        summaries: keep(&summaries),
        refs: keep(&refs),
        files: keep(&files),
        changed_at,
    };
    Ok(Some((task.project_id, row)))
}

/// What its agents changed, as their tool calls name the files, the latest first: not one refused as it asked.
fn files_of(connection: &Connection, task_id: &str) -> Result<Vec<String>, ReadError> {
    let worktrees: Vec<String> = rows(
        connection,
        "SELECT path FROM folders WHERE task_id = ?1",
        [task_id],
        |row| row.get(0),
    )?;
    let touched: Vec<String> = rows(
        connection,
        "SELECT json_extract(l.value, '$.path') AS path FROM threads t
    JOIN thread_items i ON i.thread_id = t.id AND i.kind = 'tool_call', json_each(i.content, '$.locations') l
    WHERE t.task_id = ?1 AND i.undone_at IS NULL AND json_extract(i.content, '$.kind') IN ('edit', 'delete', 'move')
      AND (SELECT d.outcome FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
        WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
        ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) IS NOT 'reject'
      AND json_type(l.value, '$.path') = 'text'
    GROUP BY 1 ORDER BY max(i.created_at) DESC",
        [task_id],
        |row| row.get(0),
    )?;
    let paths = paths();
    let mut files: Vec<String> = Vec::new();
    for path in &touched {
        if files.len() == FILES_KEPT {
            break;
        }
        if let Some(file) = file_of(&paths, path, &worktrees)
            && !files.contains(&file)
        {
            files.push(file);
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(paths: &Paths, path: &str, worktrees: &[&str]) -> Option<String> {
        let worktrees: Vec<String> = worktrees.iter().map(|one| (*one).to_owned()).collect();
        file_of(paths, path, &worktrees)
    }

    #[test]
    fn a_file_is_named_from_its_worktree() {
        let posix = Paths::posix("/");
        let one = ["/w/task"];
        assert_eq!(named(&posix, "src/a.ts", &one).as_deref(), Some("src/a.ts"));
        assert_eq!(
            named(&posix, "/w/task/src/a.ts", &one).as_deref(),
            Some("src/a.ts")
        );
        assert_eq!(named(&posix, "/w/task-two/a.ts", &one), None);
        assert_eq!(
            named(&posix, "/w/task/a.ts", &["/w/task/"]).as_deref(),
            Some("a.ts")
        );
        let two = ["/w/task/web", "/w/task/api"];
        assert_eq!(
            named(&posix, "/w/task/api/a.ts", &two).as_deref(),
            Some("api/a.ts")
        );
        let windows = Paths::windows("C:\\", Vec::new());
        assert_eq!(
            named(&windows, "C:\\w\\task\\src\\a.ts", &["C:\\w\\task"]).as_deref(),
            Some("src/a.ts")
        );
    }
}
