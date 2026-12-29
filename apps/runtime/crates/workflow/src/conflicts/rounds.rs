//! A round of its lead resolving a task's conflict, as the record keeps it (packages/runtime/src/workflow/conflicts/
//! changeConflicts.ts).

use althar_domain::{AggregateType, kinds};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Set, Writing, fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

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
    pub conflicts: String,
    pub state: String,
}

impl Round {
    /// The repositories it is on, by their slugs.
    pub fn repositories(&self) -> Result<Vec<String>, ReadError> {
        let unread =
            |why: &str| ReadError::unreadable(format!("the conflicts of {}", self.id), why);
        let conflicts = Json::parse(&self.conflicts).map_err(|error| unread(&error.to_string()))?;
        let Json::List(conflicts) = conflicts else {
            return Err(unread("they aren’t a list"));
        };
        let slug = |one: &Json| one.text_of("repository").map(ToOwned::to_owned);
        let slugs = conflicts
            .iter()
            .map(|one| slug(one).ok_or_else(|| unread("one names no repository")));
        slugs.collect()
    }
}

/// The rounds of a task on the change at `url` that its lead resolves, or whose checks are waited for.
pub fn under_way(
    connection: &Connection,
    task_id: &str,
    url: &str,
) -> Result<Vec<Round>, ReadError> {
    rows(
        connection,
        "SELECT c.id, c.project_id, c.task_id, t.id AS thread_id, c.pull_request_url AS url, c.conflicts, c.state
            FROM conflict_resolutions c JOIN threads t ON t.task_id = c.task_id AND t.kind = 'task'
            WHERE c.task_id = ?1 AND c.pull_request_url = ?2 AND c.state IN ('resolving', 'checking')",
        [task_id, url],
        |row| {
            Ok(Round {
                id: row.get(0)?,
                project_id: row.get(1)?,
                task_id: row.get(2)?,
                thread_id: row.get(3)?,
                url: row.get(4)?,
                conflicts: row.get(5)?,
                state: row.get(6)?,
            })
        },
    )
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

/// Changes a round, with what it says of it, and its task's card.
fn revise(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    kind: &'static str,
    set: Set,
    payload: Json,
) -> Result<(), ActError> {
    let set = set.with("updated_at", writing.timestamp()?);
    let revision = writing.change(&round.id, &set)?;
    writing.record(&Fact {
        project_id: Some(&round.project_id),
        aggregate_type: AggregateType::ConflictResolution,
        aggregate_id: &round.id,
        revision,
        kind,
        payload,
        actor_id: system_id,
        command_id: None,
    })?;
    touch_card(writing, &round.task_id)
}

/// The person stopped following the change a round is on: it ends, as nobody hears it any more, and its thread says so.
/// `ended` is where each of its repositories' branches is.
pub fn unfollowed(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    ended: Vec<(String, String)>,
) -> Result<(), ActError> {
    let url = round.url.as_deref();
    let seen =
        writing.read(|connection| Ok::<_, ActError>(seen_of(connection, &round.task_id)?))?;
    let seen = seen.iter().find(|one| Some(one.url()) == url);
    let place = seen.map_or_else(|| "the pull request".to_owned(), |one| one.name());
    let at = writing.timestamp()?;
    let title = if round.state == "checking" {
        let set =
            set!("conflict_resolutions"; "state" => "resolved".to_owned(), "settled_at" => at);
        revise(
            writing,
            system_id,
            round,
            "conflict_resolution.resolved",
            set,
            fields! {},
        )?;
        format!("No longer following the checks on {place}.")
    } else {
        let failure = format!("Althar stopped listening to {place}.");
        let left = |(repository, head): (String, String)| fields! { "repository" => repository, "head" => head };
        let ended = Json::List(ended.into_iter().map(left).collect());
        let set = set!("conflict_resolutions";
            "state" => "failed".to_owned(), "failure" => failure.clone(), "ended" => ended.text(), "settled_at" => at);
        let payload = fields! { "failure" => failure };
        revise(
            writing,
            system_id,
            round,
            "conflict_resolution.failed",
            set,
            payload,
        )?;
        format!("No longer following the conflict on {place}.")
    };
    let notice = content!(Notice; "source" => "runtime", "severity" => "info", "title" => title);
    add_item(
        writing,
        &At::of(&round.project_id, &round.thread_id),
        &notice,
    )?;
    Ok(())
}
