//! What Althar hears on a task's change (packages/runtime/src/workflow/changes/listening.ts, `heard`, `arrive`, `sayOn`):
//! each thing kept once, by the id that says which it is, with what its thread shows of it, in one transaction. So a look
//! that ends part-way, or two at once, neither shows a thing twice nor keeps it with nothing shown.

use althar_domain::{AggregateType, kinds};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, set};
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::records::Link;

/// The kinds that are news of the project's too, beside the task's: its feed says them.
const NEWS: [&str; 6] = [
    "checks",
    "checks_handed",
    "review",
    "queue_left",
    "merged",
    "closed",
];

/// Something heard, by the id that says which it is.
#[derive(Clone, Debug)]
pub struct Heard {
    pub kind: &'static str,
    pub id: String,
    pub payload: Json,
}

impl Heard {
    pub fn new(kind: &'static str, id: impl Into<String>, payload: Json) -> Self {
        let id = id.into();
        Self { kind, id, payload }
    }
}

/// When something was first heard on a change; none where it hasn't been.
pub fn heard_at(
    connection: &Connection,
    link_id: &str,
    kind: &str,
    id: &str,
) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT observed_at FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1 AND kind = ?2
          AND json_extract(payload, '$.id') = ?3 LIMIT 1",
        [link_id, kind, id],
        |row| row.get(0),
    )
}

/// Whether something heard is new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    New,
    /// An earlier look kept it, and a stop or a failure ended that look before it had told the lead and done what follows
    /// (`external_links.polled_at` is when the last to end did): nothing more is kept or shown of it, but the rest is owed.
    Unfinished,
    Old,
}

/// As [`hear`], saying of what isn't new whether the look that heard it ever ended.
pub fn hear_anew(
    writing: &Writing<'_>,
    system_id: &str,
    link: &Link,
    heard: &Heard,
    shown: Option<Content>,
) -> Result<News, ActError> {
    if hear(writing, system_id, link, heard, shown)? {
        return Ok(News::New);
    }
    let left = writing.read(|connection| {
        Ok::<_, ActError>(unfinished(connection, &link.id, heard.kind, &heard.id)?)
    })?;
    Ok(if left { News::Unfinished } else { News::Old })
}

/// Whether something was heard by a look that never ended.
pub fn unfinished(
    connection: &Connection,
    link_id: &str,
    kind: &str,
    id: &str,
) -> Result<bool, ReadError> {
    let Some(at) = heard_at(connection, link_id, kind, id)? else {
        return Ok(false);
    };
    let ended: Option<Option<String>> = first(
        connection,
        "SELECT polled_at FROM external_links WHERE id = ?1",
        [link_id],
        |row| row.get(0),
    )?;
    Ok(ended.flatten().is_none_or(|ended| at > ended))
}

/// Records something heard once, and shows `shown` in the task's thread as it is new; whether it was.
pub fn hear(
    writing: &Writing<'_>,
    system_id: &str,
    link: &Link,
    heard: &Heard,
    shown: Option<Content>,
) -> Result<bool, ActError> {
    let Heard { kind, id, payload } = heard;
    let before =
        writing.read(|connection| Ok::<_, ActError>(heard_at(connection, &link.id, kind, id)?))?;
    if before.is_some() {
        return Ok(false);
    }
    let at = writing.timestamp()?;
    let mut kept = payload.clone();
    kept.set_before("id", id.as_str(), &[]);
    writing.insert(&set!("observations";
        "id" => writing.id::<kinds::Observation>()?,
        "project_id" => link.project_id.clone(),
        "subject_type" => "external_link".to_owned(),
        "subject_id" => link.id.clone(),
        "kind" => (*kind).to_owned(),
        "payload" => kept.text(),
        "source" => link.product.clone(),
        "observed_at" => at.clone(),
    ))?;
    if NEWS.contains(kind) {
        let revision = writing.change(&link.id, &set!("external_links"; "updated_at" => at))?;
        let mut said = vec![("kind".to_owned(), Json::from(*kind))];
        // As an object spread over the kind has it: a payload that has one of its own says that.
        said.extend(payload.fields().unwrap_or_default().iter().cloned());
        writing.record(&Fact {
            project_id: Some(&link.project_id),
            aggregate_type: AggregateType::ExternalLink,
            aggregate_id: &link.id,
            revision,
            kind: "external_link.news",
            payload: Json::Fields(said),
            actor_id: system_id,
            command_id: None,
        })?;
    }
    if let Some(shown) = shown {
        show(writing, link, &shown)?;
    }
    Ok(true)
}

/// Shows something in the task's thread, where it has one.
pub fn show(writing: &Writing<'_>, link: &Link, content: &Content) -> Result<(), ActError> {
    let thread =
        writing.read(|connection| Ok::<_, ActError>(thread_of(connection, &link.task_id)?))?;
    if let Some(thread_id) = thread {
        add_item(writing, &At::of(&link.project_id, &thread_id), content)?;
    }
    Ok(())
}

/// A task's own thread.
pub fn thread_of(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    let of_task = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'";
    first(connection, of_task, [task_id], |row| row.get(0))
}

/// A quiet line in the task's thread, in the person's words.
pub fn line(title: impl Into<String>) -> Content {
    content!(Notice; "source" => "runtime", "severity" => "info", "title" => title.into())
}
