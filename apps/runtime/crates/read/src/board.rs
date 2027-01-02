//! A project's board (packages/runtime/src/read/queries/board.ts): its tasks, each as its card, and the calls that wait
//! on the person; and its settled tasks, a page at a time.

use std::collections::HashSet;

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{BoardSnapshot, BoardTask, HeardBoardCall};
use rusqlite::Connection;

use crate::Reading;
use crate::calls::{board_call, call_rows};
use crate::cards::{BoardRow, Cards, SETTLED_SHOWN};
use crate::feed;
use crate::standing::keeping::Owner;

fn cards(
    connection: &Connection,
    reading: &Reading,
    rows: &[BoardRow],
) -> Result<Vec<BoardTask>, ReadError> {
    let cards = Cards::new(connection, reading)?;
    let mut shown = Vec::with_capacity(rows.len());
    for row in rows {
        shown.extend(cards.read(row)?);
    }
    Ok(shown)
}

/// A project's board: its tasks, each as its card, and every call that waits on the person.
pub fn board(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
) -> Result<BoardSnapshot, ReadError> {
    let at = feed::cursor(connection)?;
    let shown = rows(
        connection,
        "SELECT k.id, k.state, k.created_at, k.settled_at, k.kept_at, v.view FROM tasks k LEFT JOIN board_card_views v ON v.task_id = k.id
      WHERE k.project_id = ?1
        -- An artifact's own chat is on the board only while it is open: the window shows it while it draws or asks (ADR-104).
        AND (k.artifact_chat = 0 OR k.state = 'open')
        AND (k.state NOT IN ('done', 'abandoned') OR k.id IN (
        SELECT id FROM tasks WHERE project_id = ?1 AND state IN ('done', 'abandoned') AND artifact_chat = 0
        ORDER BY settled_at DESC, id DESC LIMIT ?2))
      ORDER BY k.created_at, k.id",
        (project_id, SETTLED_SHOWN),
        BoardRow::read,
    )?;
    // Only what the board still shows is kept.
    let on_it: HashSet<&str> = shown.iter().map(|row| row.id.as_str()).collect();
    let gone =
        |owner: &Owner| owner.project_id == project_id && !on_it.contains(owner.task_id.as_str());
    reading.keeping.forget(gone);
    let settled: Option<i64> = first(
        connection,
        "SELECT COUNT(*) AS total FROM tasks WHERE project_id = ?1 AND state IN ('done', 'abandoned')",
        [project_id],
        |row| row.get(0),
    )?;
    let calls = call_rows(connection, Some(project_id))?;
    Ok(BoardSnapshot {
        cursor: at,
        tasks: cards(connection, reading, &shown)?,
        calls: calls
            .iter()
            .map(|call| HeardBoardCall::BoardCall(board_call(call)))
            .collect(),
        settled_total: (settled.unwrap_or(0) as f64).into(),
        extra: Default::default(),
    })
}

/// The next page of a project's settled tasks, older than the one settled at `before` (`task_id` breaking a tie), most
/// recent first.
pub fn older_settled(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
    before: &str,
    task_id: &str,
) -> Result<Vec<BoardTask>, ReadError> {
    let older = rows(
        connection,
        "SELECT k.id, k.state, k.created_at, k.settled_at, k.kept_at, v.view FROM tasks k LEFT JOIN board_card_views v ON v.task_id = k.id
        WHERE k.project_id = ?1 AND k.state IN ('done', 'abandoned')
          AND (k.settled_at < ?2 OR (k.settled_at = ?2 AND k.id < ?3))
        ORDER BY k.settled_at DESC, k.id DESC LIMIT ?4",
        (project_id, before, task_id, SETTLED_SHOWN),
        BoardRow::read,
    )?;
    cards(connection, reading, &older)
}
