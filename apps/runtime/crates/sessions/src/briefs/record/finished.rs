//! The project's tasks finished last.

use althar_kit::js::slice_to;
use althar_record::rusqlite::{Connection, params};
use althar_rt_place::task_kinds::aside_in;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

use super::cut;
use super::open_tasks::last_report;

/// How many of the project's tasks finished last a brief names, and how much of each one's last report it carries.
const FINISHED_SHOWN: i64 = 10;
const FINISHED_REPORT: usize = 240;

struct Task {
    slug: String,
    title: String,
    discarded: bool,
    settled_at: String,
    thread_id: String,
    merged: Option<String>,
}

/// The project's tasks finished last, newest first: done, merged or discarded, with its pull request where one merged and
/// what its lead last said. So a session knows what shipped lately, and doesn't propose again what was just done or set
/// aside.
pub fn recently_finished(connection: &Connection, project_id: &str) -> Result<String, ReadError> {
    let tasks = rows(
        connection,
        &format!(
            "SELECT k.slug, k.title, k.state, k.settled_at, t.id AS thread_id,
        (SELECT l.url FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change'
          AND l.state = 'merged' ORDER BY l.created_at DESC LIMIT 1) AS merged
      FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE k.project_id = ?1 AND k.state IN ('done', 'abandoned') AND k.settled_at IS NOT NULL
        AND NOT {}
      ORDER BY k.settled_at DESC, k.rowid DESC LIMIT ?2",
            aside_in("k")
        ),
        params![project_id, FINISHED_SHOWN],
        |row| {
            Ok(Task {
                slug: row.get(0)?,
                title: row.get(1)?,
                discarded: row.get::<_, String>(2)? == "abandoned",
                settled_at: row.get(3)?,
                thread_id: row.get(4)?,
                merged: row.get(5)?,
            })
        },
    )?;
    let mut lines = Vec::with_capacity(tasks.len());
    for task in tasks {
        let how = match (task.discarded, &task.merged) {
            (true, _) => "Discarded".to_owned(),
            (false, None) => "Done".to_owned(),
            (false, Some(merged)) => format!("Merged, {merged}"),
        };
        let report = if task.discarded {
            String::new()
        } else {
            last_report(connection, &task.thread_id)?
        };
        let report = if report.is_empty() {
            report
        } else {
            format!(" {}", cut(&report, FINISHED_REPORT).replace('\n', " "))
        };
        let day = slice_to(&task.settled_at, 10);
        lines.push(format!(
            "- {}: {}. {how}, {day}.{report}",
            task.slug, task.title
        ));
    }
    Ok(if lines.is_empty() {
        "No task of the project has finished yet.".to_owned()
    } else {
        format!(
            "The tasks finished last, newest first (find_tasks and read_task have the rest):\n{}",
            lines.join("\n")
        )
    })
}
