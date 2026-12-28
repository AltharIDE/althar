//! What an agent wrote to its own log of a session, where its stream said less: Codex's, in its home. Its stream said only
//! "stream disconnected - retrying sampling request" and then "Codex encountered an internal error", while its log said
//! `sampling_error=failed to load workspace requirements: not a directory` on every try.

use std::path::Path;
use std::time::Duration;

use althar_kit::js;
use rusqlite::{Connection, OpenFlags, params};

use super::local_cause::own_part;

/// How many of a turn's log lines are read: its tries, and the error it ended on.
const LINES: usize = 40;

/// Codex's lines that say why a turn's request failed: its retries, and the turn's own end. Its log grows to hundreds of
/// megabytes, so what is asked is bounded by the thread and the turn's time.
const ASKED: &str = "SELECT feedback_log_body FROM logs
    WHERE thread_id = ?1 AND (ts > ?2 OR (ts = ?2 AND ts_nanos >= ?3))
        AND target IN ('codex_core::responses_retry', 'codex_core::session::turn', 'codex_core::codex')
        AND level IN ('WARN', 'ERROR', 'INFO')
    ORDER BY ts DESC, ts_nanos DESC, id DESC LIMIT ?4";

fn bodies(path: &Path, thread: &str, since: i64) -> rusqlite::Result<Vec<String>> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let log = Connection::open_with_flags(path, flags)?;
    log.busy_timeout(Duration::ZERO)?;
    let mut asked = log.prepare(ASKED)?;
    // Codex keeps a line's time as whole seconds and the nanoseconds past them.
    let (seconds, past) = (since.div_euclid(1000), since.rem_euclid(1000) * 1_000_000);
    let rows = asked.query_map(params![thread, seconds, past, LINES as i64], |row| {
        row.get::<_, Option<String>>(0)
    })?;
    rows.map(|row| Ok(row?.unwrap_or_default())).collect()
}

/// What Codex wrote to its log of a thread since a turn began (in ms): the retries' and the turn's warnings and errors,
/// newest first. An earlier turn's, or another part of Codex's, is no reason this one failed. Empty where there is no log,
/// or it can't be read; never written to. It reads the disk, off any thread that answers a person.
pub(crate) fn codex_log_said(home: &Path, thread: &str, since: i64) -> String {
    let path = home.join("logs_2.sqlite");
    if !path.symlink_metadata().is_ok_and(|found| !found.is_dir()) {
        return String::new();
    }
    let said = bodies(&path, thread, since).unwrap_or_default();
    let lines: Vec<String> = said
        .iter()
        .map(|body| body.split('\n').map(own_part).collect::<Vec<_>>().join(" "))
        .map(|line| js::trim(&line).to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}
