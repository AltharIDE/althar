//! A place somebody may look at, as the feed shows it (`lookedAt`, packages/runtime/src/read/queries/thread.ts): a project
//! not archived, or a thread in one.

use althar_rt_store::ReadError;
use althar_rt_store::presence::Place;
use althar_rt_store::reads::first;
use rusqlite::Connection;

/// A place there is, and whose it is, where it is one person's alone: a coordinator's thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookedAt {
    pub place: Place,
    pub owner: Option<String>,
}

impl LookedAt {
    /// Whether this person sees it.
    pub fn seen_by(&self, actor_id: &str) -> bool {
        self.owner.as_deref().is_none_or(|owner| owner == actor_id)
    }
}

/// A thread, with its project and its task; none where it isn't there, or its project is archived.
pub fn thread(connection: &Connection, thread_id: &str) -> Result<Option<LookedAt>, ReadError> {
    first(
        connection,
        "SELECT t.project_id, t.task_id, t.owner_actor_id AS owner
          FROM threads t JOIN projects p ON p.id = t.project_id AND p.archived_at IS NULL WHERE t.id = ?1",
        [thread_id],
        |row| {
            Ok(LookedAt {
                place: Place {
                    project_id: Some(row.get(0)?),
                    thread_id: Some(thread_id.to_owned()),
                    task_id: row.get(1)?,
                },
                owner: row.get(2)?,
            })
        },
    )
}

/// A project; none where it isn't there, or is archived.
pub fn project(connection: &Connection, project_id: &str) -> Result<Option<LookedAt>, ReadError> {
    first(
        connection,
        "SELECT id FROM projects WHERE id = ?1 AND archived_at IS NULL",
        [project_id],
        |row| {
            Ok(LookedAt {
                place: Place {
                    project_id: Some(row.get(0)?),
                    ..Place::default()
                },
                owner: None,
            })
        },
    )
}
