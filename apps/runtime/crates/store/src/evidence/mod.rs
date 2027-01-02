//! What a lead shows of its work (packages/runtime/src/store/artifacts/evidence.ts), as far as it is read here: the
//! pictures it handed, by where they are, and what its reviewer is given of it ([`for_review`]).

pub mod for_review;
pub mod handing;

use std::path::Path;

use althar_kit::js::trim;
use rusqlite::Connection;
use serde_json::Value;

use crate::reads::{ReadError, rows};

/// A picture a lead handed as evidence: its path, and the worktree it is in where that is known.
pub type Handed = (String, Option<String>);

/// The pictures a task's lead handed as evidence, or showed in its thread, by their paths in their worktrees
/// (`evidencePaths`): not committed, they are left out of what the task changed and of what it left uncommitted. Each kind
/// by its own index (thread_items_gallery_reports, thread_items_pictures).
pub fn handed_pictures(connection: &Connection, task_id: &str) -> Result<Vec<Handed>, ReadError> {
    let all = handed(connection, task_id)?.into_iter();
    Ok(all.map(|(handed, _)| handed).collect())
}

/// Of those, the pictures Althar keeps its own copy of (`keptEvidencePaths`): a finished task's folder can go without them.
/// One with no copy, too large or of a kind it doesn't keep, is still only in its folder.
pub fn kept_pictures(connection: &Connection, task_id: &str) -> Result<Vec<Handed>, ReadError> {
    let all = handed(connection, task_id)?.into_iter();
    Ok(all
        .filter_map(|(handed, kept)| kept.then_some(handed))
        .collect())
}

/// Each, and whether Althar keeps a copy of it.
fn handed(connection: &Connection, task_id: &str) -> Result<Vec<(Handed, bool)>, ReadError> {
    let found: Vec<(Option<String>, Option<String>, bool)> = rows(
        connection,
        "SELECT DISTINCT json_extract(e.value, '$.path') AS path, json_extract(e.value, '$.worktree') AS worktree,
        json_extract(e.value, '$.picture.artifactId') IS NOT NULL AS kept
      FROM (
        SELECT i.content, '$.evidence' AS at FROM threads t JOIN thread_items i ON i.thread_id = t.id AND i.kind = 'step_result'
        WHERE t.task_id = ?1 AND t.kind = 'task'
        UNION ALL
        SELECT i.content, '$.pictures' FROM threads t JOIN thread_items i ON i.thread_id = t.id AND i.kind = 'pictures'
        WHERE t.task_id = ?1 AND t.kind = 'task'
      ) handed, json_each(handed.content, handed.at) e",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let named = found
        .into_iter()
        .filter_map(|(path, worktree, kept)| Some(((path?, worktree), kept)));
    Ok(named.collect())
}

/// Whether a file, by its path in a worktree, is one of the pictures handed.
pub fn handed_as(pictures: &[Handed], worktree: &Path, file: &str) -> bool {
    pictures
        .iter()
        .any(|(path, of)| path == file && of.as_deref().is_none_or(|of| Path::new(of) == worktree))
}

/// What a task's lead last said of its work, from its steps' reports (`taskShown`), but for its evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// What it built, as it stood then; none where no report says, as a round that changed nothing needn't.
    pub built: Option<String>,
    /// What it couldn't show working.
    pub unverified: Vec<String>,
}

/// Of the task whose lead's thread this is.
pub fn task_shown(connection: &Connection, thread_id: &str) -> Result<Shown, ReadError> {
    let reports: Vec<String> = rows(
        connection,
        "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
        AND step IN ('implement', 'settle') ORDER BY sequence",
        [thread_id],
        |row| row.get(0),
    )?;
    let mut shown = Shown::default();
    for report in reports {
        let report: Value = serde_json::from_str(&report).unwrap_or_default();
        let built = report.get("built").and_then(Value::as_str).map(trim);
        if let Some(built) = built.filter(|built| !built.is_empty()) {
            shown.built = Some(built.to_owned());
        }
        if let Some(lines) = report.get("unverified").and_then(Value::as_array) {
            let lines = lines.iter().filter_map(Value::as_str);
            shown.unverified = (lines.filter(|line| !line.is_empty()))
                .map(str::to_owned)
                .collect();
        }
    }
    Ok(shown)
}
