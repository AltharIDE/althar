//! The change feed as clients follow it (packages/runtime/src/read/queries/feed.ts): the changes after a cursor, each in
//! its log, and where the logs stand.

use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Instance, ReadError};
use althar_wire::generated::{FeedPosition, FeedPositions};
use rusqlite::Connection;

/// A change from the store's feed, with its place in the log it is on, its project's or the workspace's own, and the
/// thread it belongs to, when it belongs to one.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadChange {
    pub cursor: i64,
    /// The log: a project's id, or '' for the workspace's own.
    pub log: String,
    pub sequence: i64,
    pub checkpoint: String,
    pub aggregate_type: String,
    pub aggregate_id: String,
    pub project_id: Option<String>,
    pub thread_id: Option<String>,
    /// A task's rename this change is, by its recorded event: the title, and whether an agent gave it or the person.
    pub renamed_to: Option<String>,
    pub renamed_by_agent: Option<bool>,
    /// Who made it and the command that caused it, where anyone did (0124); none for Althar's own work.
    pub actor_id: Option<String>,
    pub command_id: Option<String>,
}

/// One of the workspace's logs as it stands: its last place, the cursor of its first change, and the oldest place it
/// keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct LogHead {
    /// A project's id, or '' for the workspace's own.
    pub log: String,
    /// Its project is archived: no client is told to hold it.
    pub archived: bool,
    /// Its last place, and that change's cursor and checkpoint: 0 and none where it has none yet.
    pub head: i64,
    pub head_cursor: Option<i64>,
    pub head_checkpoint: Option<String>,
    pub first_cursor: Option<i64>,
    pub oldest: Option<i64>,
}

/// A place in one of the workspace's logs: the change there, by its cursor and checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct LogPlace {
    pub log: String,
    pub sequence: i64,
    pub checkpoint: Option<String>,
}

/// A log as the wire names it: a project's by its id, the workspace's own ('' in the store) by the workspace's.
pub fn wire_log(workspace_id: &str, log: &str) -> String {
    if log.is_empty() { workspace_id } else { log }.to_owned()
}

/// A place in a log as the wire says it: the start of one has no checkpoint.
pub fn wire_position(
    workspace_id: &str,
    log: &str,
    sequence: i64,
    checkpoint: Option<&str>,
) -> FeedPosition {
    FeedPosition {
        log: wire_log(workspace_id, log),
        sequence,
        checkpoint: checkpoint.filter(|_| sequence != 0).map(ToOwned::to_owned),
        ..FeedPosition::default()
    }
}

/// Places in the workspace's logs as the wire says them (`wirePositions`).
pub fn wire_positions(workspace_id: &str, places: &[LogPlace]) -> FeedPositions {
    FeedPositions {
        workspace_id: workspace_id.to_owned(),
        logs: places
            .iter()
            .map(|place| {
                wire_position(
                    workspace_id,
                    &place.log,
                    place.sequence,
                    place.checkpoint.as_deref(),
                )
            })
            .collect(),
        ..FeedPositions::default()
    }
}

/// Where the feed stands: its last change's cursor.
pub fn cursor(connection: &Connection) -> Result<i64, ReadError> {
    let latest = first(
        connection,
        "SELECT coalesce(max(cursor), 0) AS cursor FROM change_log",
        [],
        |row| row.get(0),
    )?;
    Ok(latest.unwrap_or(0))
}

/// The changes after a cursor, in order, `limit` at most.
pub fn changes_since(
    connection: &Connection,
    instance: &Instance,
    after: i64,
    limit: i64,
) -> Result<Vec<ThreadChange>, ReadError> {
    rows(
        connection,
        concat!(
            "SELECT c.cursor, p.log, p.sequence, c.checkpoint, c.aggregate_type, c.aggregate_id, c.project_id,
          -- As the ledger wrote it, or worked out where the feed's history isn't filled yet.
          ",
            include_str!("sql/threadOfChange.sql"),
            " AS thread_id,
          -- A rename is told with who made it: the task's event of that revision, by the person, an agent, or Althar itself.
          (SELECT json_extract(e.payload, '$.title') FROM record_events e WHERE c.aggregate_type = 'task' AND e.aggregate_type = 'task'
            AND e.aggregate_id = c.aggregate_id AND e.aggregate_revision = c.aggregate_revision AND e.type = 'task.renamed' LIMIT 1) AS renamed_to,
          (SELECT e.actor_id NOT IN (?1, ?2) FROM record_events e WHERE c.aggregate_type = 'task'
            AND e.aggregate_type = 'task' AND e.aggregate_id = c.aggregate_id AND e.aggregate_revision = c.aggregate_revision
            AND e.type = 'task.renamed' LIMIT 1) AS renamed_by_agent,
          k.actor_id, k.command_id
        FROM (SELECT * FROM change_log WHERE cursor > ?3 ORDER BY cursor LIMIT ?4) c
        JOIN change_log_places p ON p.cursor = c.cursor
        LEFT JOIN change_log_causes k ON k.cursor = c.cursor
        ORDER BY c.cursor"
        ),
        (&instance.person_id, &instance.system_id, after, limit),
        |row| {
            Ok(ThreadChange {
                cursor: row.get(0)?,
                log: row.get(1)?,
                sequence: row.get(2)?,
                checkpoint: row.get(3)?,
                aggregate_type: row.get(4)?,
                aggregate_id: row.get(5)?,
                project_id: row.get(6)?,
                thread_id: row.get(7)?,
                renamed_to: row.get(8)?,
                renamed_by_agent: row.get(9)?,
                actor_id: row.get(10)?,
                command_id: row.get(11)?,
            })
        },
    )
}

/// Every log, the workspace's and each project's, archived or not, each found by its key: as many lookups as there are
/// projects.
pub fn logs(connection: &Connection) -> Result<Vec<LogHead>, ReadError> {
    rows(
        connection,
        "SELECT l.log, l.archived, coalesce(h.sequence, 0) AS head, h.cursor AS head_cursor, c.checkpoint AS head_checkpoint,
        (SELECT f.cursor FROM change_log_places f WHERE f.log = l.log ORDER BY f.sequence LIMIT 1) AS first_cursor,
        (SELECT min(f.sequence) FROM change_log_places f WHERE f.log = l.log) AS oldest
      FROM (SELECT '' AS log, 0 AS archived UNION ALL SELECT id, archived_at IS NOT NULL FROM projects) l
      LEFT JOIN change_log_places h ON h.log = l.log AND h.sequence = (SELECT max(sequence) FROM change_log_places WHERE log = l.log)
      LEFT JOIN change_log c ON c.cursor = h.cursor",
        [],
        |row| {
            Ok(LogHead {
                log: row.get(0)?,
                archived: row.get(1)?,
                head: row.get(2)?,
                head_cursor: row.get(3)?,
                head_checkpoint: row.get(4)?,
                first_cursor: row.get(5)?,
                oldest: row.get(6)?,
            })
        },
    )
}

/// The change at a place in a log, by its cursor and checkpoint; none where the log keeps none there.
pub fn place(
    connection: &Connection,
    log: &str,
    sequence: i64,
) -> Result<Option<(i64, String)>, ReadError> {
    first(
        connection,
        "SELECT p.cursor, c.checkpoint FROM change_log_places p JOIN change_log c ON c.cursor = p.cursor
          WHERE p.log = ?1 AND p.sequence = ?2",
        (log, sequence),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// Where each log a client may see stood at a cursor: the workspace's own and each project's not archived, and each
/// archived by a change after the cursor, so a client that listed it hears it go; the last place of each at or before
/// the cursor; none where the log had none then.
pub fn positions_at(connection: &Connection, at: i64) -> Result<Vec<LogPlace>, ReadError> {
    rows(
        connection,
        "SELECT l.log, coalesce(p.sequence, 0) AS sequence, c.checkpoint
        FROM (SELECT '' AS log UNION ALL SELECT id FROM projects WHERE archived_at IS NULL
          -- Archived after the cursor: the project itself changed since, and an archived project's last change of its own
          -- is its archive. A card or a fact on its log since doesn't count, so one archived long before isn't listed.
          OR EXISTS (SELECT 1 FROM change_log q WHERE q.project_id = projects.id AND q.cursor > ?1
            AND q.aggregate_type = 'project' AND q.aggregate_id = projects.id)) l
        LEFT JOIN change_log_places p ON p.log = l.log AND p.sequence = (
          SELECT q.sequence FROM change_log_places q WHERE q.log = l.log AND q.cursor <= ?1 ORDER BY q.sequence DESC LIMIT 1)
        LEFT JOIN change_log c ON c.cursor = p.cursor",
        [at],
        |row| {
            Ok(LogPlace {
                log: row.get(0)?,
                sequence: row.get(1)?,
                checkpoint: row.get(2)?,
            })
        },
    )
}

/// Where the feed stands now and each log with it, as the wire says it: what a snapshot read in the same transaction is
/// watched from. The TypeScript reads a snapshot's cursor first and its positions after, and refuses one whose change a
/// history that moved meanwhile no longer holds (`SnapshotRequired`, `moved`); of one moment, it is always there.
pub fn standing_now(
    connection: &Connection,
    instance: &Instance,
) -> Result<(i64, FeedPositions), ReadError> {
    let at = cursor(connection)?;
    let places = positions_at(connection, at)?;
    Ok((at, wire_positions(&instance.workspace_id, &places)))
}
