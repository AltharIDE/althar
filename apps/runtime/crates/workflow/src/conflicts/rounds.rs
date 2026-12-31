//! A round of its lead resolving a task's conflict, as the record keeps it (packages/runtime/src/workflow/conflicts/
//! changeConflicts.ts).

use althar_domain::kinds;
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Writing, fields, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::keeping::{Ended, Notice, Waited, end, fail};
use super::words::{Conflict, change_of, conflicts_in};
use crate::changes::heard::heard_at;
use crate::changes::records::seen_of;

/// One, with the thread its lead is on.
#[derive(Clone, Debug)]
pub struct Round {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    pub thread_id: String,
    pub url: Option<String>,
    /// What conflicts in each repository, as it was asked.
    conflicts: String,
    /// The try its lead was last asked for.
    pub attempt: i64,
    pub state: String,
    /// What Althar pushed for it, its lead asked to fix the checks there since where it resolves again.
    pub pushed_head: Option<String>,
    /// Which of the thread's messages asked it last.
    pub asked_sequence: Option<i64>,
    pub updated_at: String,
    /// What it asks its lead once that has a place, where it waits for one.
    waiting: Option<String>,
    pub revision: i64,
}

impl Round {
    const COLUMNS: &str = "c.id, c.project_id, c.task_id, t.id AS thread_id, c.pull_request_url AS url, c.conflicts, c.attempt,
        c.state, c.pushed_head, c.asked_sequence, c.updated_at, c.waiting, c.revision
        FROM conflict_resolutions c JOIN threads t ON t.task_id = c.task_id AND t.kind = 'task'";

    fn from(row: &Row<'_>) -> althar_record::rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            task_id: row.get(2)?,
            thread_id: row.get(3)?,
            url: row.get(4)?,
            conflicts: row.get(5)?,
            attempt: row.get(6)?,
            state: row.get(7)?,
            pushed_head: row.get(8)?,
            asked_sequence: row.get(9)?,
            updated_at: row.get(10)?,
            waiting: row.get(11)?,
            revision: row.get(12)?,
        })
    }

    /// What it is on, by repository.
    pub fn on(&self) -> Result<Vec<Conflict>, ReadError> {
        let of = || format!("the conflicts of {}", self.id);
        conflicts_in(&self.conflicts).ok_or_else(|| ReadError::unreadable(of(), "not as kept"))
    }

    pub fn repositories(&self) -> Result<Vec<String>, ReadError> {
        Ok(self.on()?.into_iter().map(|one| one.repository).collect())
    }

    /// What it asks its lead once that has a place; none where it waits for none.
    pub fn waits(&self) -> Result<Option<Waited>, ReadError> {
        let Some(kept) = &self.waiting else {
            return Ok(None);
        };
        let of = || format!("what {} waits to ask", self.id);
        let waits = Waited::read(kept);
        Ok(Some(waits.ok_or_else(|| {
            ReadError::unreadable(of(), "not as kept")
        })?))
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub fn is_resolving(&self) -> bool {
        self.state == "resolving"
    }

    pub fn is_under_way(&self) -> bool {
        self.is_resolving() || self.state == "checking"
    }

    /// Where its thread is.
    pub fn thread(&self) -> (&str, &str) {
        (&self.project_id, &self.thread_id)
    }
}

pub fn round_of(connection: &Connection, id: &str) -> Result<Option<Round>, ReadError> {
    let sql = format!("SELECT {} WHERE c.id = ?1", Round::COLUMNS);
    first(connection, &sql, [id], Round::from)
}

/// The round the lead on a thread was asked for, and is at.
pub fn asked_on(connection: &Connection, thread_id: &str) -> Result<Option<Round>, ReadError> {
    let on = "WHERE t.id = ?1 AND c.state = 'resolving' AND c.waiting IS NULL";
    let sql = format!("SELECT {} {on}", Round::COLUMNS);
    first(connection, &sql, [thread_id], Round::from)
}

/// The rounds of a task, or on the one of its pull requests at `url`, that its lead resolves, or whose checks are waited for:
/// one at most.
pub fn under_way(
    connection: &Connection,
    task_id: &str,
    url: Option<&str>,
) -> Result<Vec<Round>, ReadError> {
    let of = "WHERE c.task_id = ?1 AND (?2 IS NULL OR c.pull_request_url = ?2) AND c.state IN ('resolving', 'checking')";
    let sql = format!("SELECT {} {of}", Round::COLUMNS);
    rows(connection, &sql, (task_id, url), Round::from)
}

/// The one on the pull request at `url` that waits for the checks on what Althar pushed for it.
pub fn checking_on(
    connection: &Connection,
    task_id: &str,
    url: &str,
) -> Result<Option<Round>, ReadError> {
    let of = under_way(connection, task_id, Some(url))?.into_iter();
    Ok(of.into_iter().find(|round| round.state == "checking"))
}

/// Every round an earlier launch left with its lead at work, by its id and its task.
pub fn left_resolving(connection: &Connection) -> Result<Vec<(String, String)>, ReadError> {
    rows(
        connection,
        "SELECT id, task_id FROM conflict_resolutions WHERE state = 'resolving' AND waiting IS NULL",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// Every round that waits for checks on a pull request no longer listened to: nothing would end it.
pub fn unheard(connection: &Connection) -> Result<Vec<(String, String)>, ReadError> {
    rows(
        connection,
        "SELECT c.id, c.task_id FROM conflict_resolutions c WHERE c.state = 'checking' AND NOT EXISTS (
            SELECT 1 FROM external_links l WHERE l.task_id = c.task_id AND l.kind = 'change' AND l.listening = 1
              AND json_extract(l.snapshot, '$.url') = c.pull_request_url)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// Where a round is, in its words: its pull request (`PR #1`), or none for merging here.
pub fn place_of(
    connection: &Connection,
    task_id: &str,
    url: Option<&str>,
) -> Result<Option<String>, ReadError> {
    let Some(url) = url else {
        return Ok(None);
    };
    let seen = seen_of(connection, task_id)?;
    let named = seen.iter().find(|one| one.url() == url);
    Ok(Some(named.map_or_else(
        || change_of(None).to_owned(),
        |one| one.name(),
    )))
}

/// Whether a round is under way on a task, or on the one of its pull requests at `url`: resolving, or seeing the checks on
/// what it pushed through.
pub fn is_under_way(
    connection: &Connection,
    task_id: &str,
    url: Option<&str>,
) -> Result<bool, ReadError> {
    let round: Option<i64> = first(
        connection,
        "SELECT 1 FROM conflict_resolutions WHERE task_id = ?1 AND state IN ('resolving', 'checking')
            AND (?2 IS NULL OR pull_request_url = ?2) LIMIT 1",
        (task_id, url),
        |row| row.get(0),
    )?;
    Ok(round.is_some())
}

/// Whether a round that is over left the pull request's branch at `head` for the person to push: its merge or fix had more with
/// it than Althar sends, or its lead was stopped or couldn't resolve it. Only that head: what is committed on it since goes as any
/// commit does.
pub fn left_to_push(
    connection: &Connection,
    (task_id, url): (&str, &str),
    head: &str,
) -> Result<bool, ReadError> {
    let left: Option<i64> = first(
        connection,
        "SELECT 1 FROM conflict_resolutions c, json_each(c.ended) e
            WHERE c.task_id = ?1 AND c.settled_at IS NOT NULL AND (c.pull_request_url = ?2 OR c.state = 'failed')
              AND c.pushed_head IS NOT ?3 AND e.value ->> '$.head' = ?3 LIMIT 1",
        (task_id, url, head),
        |row| row.get(0),
    )?;
    Ok(left.is_some())
}

/// A task's change is the person's from now: they stopped its lead, or pushed to it, or Althar can't see its checks through.
/// It is no longer in Althar's hands (ADR-040): each of its pull requests says so, for the reads of them.
pub fn taken(writing: &Writing<'_>, task_id: &str, how: &'static str) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    let links: Vec<(String, String)> = writing.read(|connection| {
        let of_task =
            "SELECT id, project_id FROM external_links WHERE task_id = ?1 AND kind = 'change'";
        let links: Result<_, ReadError> = rows(connection, of_task, [task_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        });
        links.map_err(ActError::from)
    })?;
    for (link_id, project_id) in links {
        let id = format!("taken:{at}");
        let known = writing
            .read(|connection| Ok::<_, ActError>(heard_at(connection, &link_id, "taken", &id)?))?;
        if known.is_some() {
            continue;
        }
        writing.insert(&set!("observations";
            "id" => writing.id::<kinds::Observation>()?,
            "project_id" => project_id,
            "subject_type" => "external_link".to_owned(),
            "subject_id" => link_id,
            "kind" => "taken".to_owned(),
            "payload" => fields! { "id" => id, "how" => how }.text(),
            "source" => "althar".to_owned(),
            "observed_at" => at.clone(),
        ))?;
    }
    Ok(())
}

/// The task's worktree here of a repository, by its slug.
pub fn worktree_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
    slug: &str,
) -> Result<Option<String>, ReadError> {
    // The last, as a map made of the rows keeps it.
    first(
        connection,
        "SELECT w.path FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND b.slug = ?3 ORDER BY w.rowid DESC",
        [task_id, device_id, slug],
        |row| row.get(0),
    )
}

/// The person stopped following the change a round is on: it ends, as nobody hears it any more, and its thread says so.
/// `ended` is where each of its repositories' branches is.
pub fn unfollowed(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    ended: Ended,
) -> Result<(), ActError> {
    let place = writing.read(|connection| {
        Ok::<_, ActError>(place_of(connection, &round.task_id, round.url.as_deref())?)
    })?;
    let place = change_of(place.as_deref());
    if round.is_resolving() {
        let failure = format!("Althar stopped listening to {place}.");
        let said = Notice::info(format!("No longer following the conflict on {place}."));
        return fail(writing, system_id, round, (&failure, &ended), said);
    }
    let said = Notice::info(format!("No longer following the checks on {place}."));
    end(writing, system_id, round, None, (Some(said), fields! {}))
}
