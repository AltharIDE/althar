//! What is kept of a change an agent made to a setting, or asked for: its row, its line or card in the agent's thread, and
//! its facts (`make`, `settle` and the rows of packages/runtime/src/coordinator/tools/settingsTools.ts).

use althar_domain::kinds;
use althar_domain::{AggregateType, ThreadItemKind};
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::items::{At, Content, add_item, update_item};
use althar_rt_store::reads::{ReadError, first, rows};
use althar_rt_store::{ActError, Instance, content};

use super::sections::{Section, Whose};
use super::words::shown;

/// A row of the changes agents made or asked for.
#[derive(Clone, Debug)]
pub struct Kept {
    pub id: String,
    /// None for one of Althar's own settings.
    pub project_id: Option<String>,
    pub section: String,
    /// What is set, as `change_settings` was given it, and each setting's value before and after.
    pub change: Json,
    pub before: Json,
    pub after: Json,
    pub by: Changer,
    pub thread_id: String,
    pub item_id: Option<String>,
    pub state: String,
    pub updated_at: String,
}

/// The agent a change is of: a project's coordinator, or the lead of a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changer {
    /// None for the coordinator.
    pub task: Option<String>,
    pub is_lead: bool,
}

impl Changer {
    pub fn kind(&self) -> &'static str {
        match self.is_lead {
            true => "lead",
            false => "coordinator",
        }
    }

    /// Its task's title, where it has one.
    pub fn title(&self, connection: &Connection) -> Result<Option<String>, ReadError> {
        let Some(task) = &self.task else {
            return Ok(None);
        };
        let title = "SELECT title FROM tasks WHERE id = ?1";
        first(connection, title, [task], |row| row.get(0))
    }
}

const COLUMNS: &str = "id, project_id, section, change, before, after, by_kind, by_task_id, thread_id, item_id, state, updated_at";

fn kept(row: &Row<'_>) -> althar_record::rusqlite::Result<[Option<String>; 12]> {
    let mut all: [Option<String>; 12] = Default::default();
    for (at, one) in all.iter_mut().enumerate() {
        *one = row.get(at)?;
    }
    Ok(all)
}

fn read(of: [Option<String>; 12]) -> Result<Kept, ReadError> {
    let [
        id,
        project_id,
        section,
        change,
        before,
        after,
        by_kind,
        task,
        thread_id,
        item_id,
        state,
        updated_at,
    ] = of;
    let json = |text: Option<String>| {
        Json::parse(&text.unwrap_or_default())
            .map_err(|error| ReadError::unreadable("a change to a setting", error))
    };
    let is_lead = by_kind.as_deref() == Some("lead");
    Ok(Kept {
        id: id.unwrap_or_default(),
        project_id,
        section: section.unwrap_or_default(),
        change: json(change)?,
        before: json(before)?,
        after: json(after)?,
        by: Changer {
            task: task.filter(|_| is_lead),
            is_lead,
        },
        thread_id: thread_id.unwrap_or_default(),
        item_id,
        state: state.unwrap_or_default(),
        updated_at: updated_at.unwrap_or_default(),
    })
}

/// The change an agent names, by its id or its line's: of its project, or of Althar's own.
pub fn named(
    connection: &Connection,
    project_id: &str,
    id: &str,
) -> Result<Option<Kept>, ReadError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM setting_changes WHERE (id = ?1 OR item_id = ?1) AND (project_id = ?2 OR project_id IS NULL)"
    );
    first(connection, &sql, [id, project_id], kept)?
        .map(read)
        .transpose()
}

/// The change a line or card of a thread stands for.
pub fn of_item(connection: &Connection, item_id: &str) -> Result<Option<Kept>, ReadError> {
    let sql = format!("SELECT {COLUMNS} FROM setting_changes WHERE item_id = ?1");
    first(connection, &sql, [item_id], kept)?
        .map(read)
        .transpose()
}

/// The changes made that weren't undone since, a project's or Althar's own, the newest first.
pub fn made(connection: &Connection, project_id: Option<&str>) -> Result<Vec<Kept>, ReadError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM setting_changes WHERE state = 'done' AND project_id IS ?1 ORDER BY updated_at DESC, rowid DESC"
    );
    let all = rows(connection, &sql, [project_id], kept)?;
    all.into_iter().map(read).collect()
}

/// The project a thread is of, where a change of Althar's own was made.
pub fn project_of(connection: &Connection, thread_id: &str) -> Result<String, ReadError> {
    let project = "SELECT project_id FROM threads WHERE id = ?1";
    let found = first(connection, project, [thread_id], |row| row.get(0))?;
    Ok(found.unwrap_or_default())
}

/// What a setting's change is said in, on its line.
#[derive(Clone, Debug)]
pub struct Move {
    pub key: &'static str,
    pub label: &'static str,
    pub before: String,
    pub after: String,
    pub changes: Vec<String>,
    /// It is what waits for the person, on a card, which shows it first and never folds it away.
    pub widens: bool,
}

/// A change decided on: made, or to be asked.
#[derive(Clone, Debug)]
pub struct Decided {
    /// What the agent asked to set, and what that moves: each setting as it was and as it is, by its key.
    pub change: Json,
    pub before: Json,
    pub after: Json,
    pub moves: Vec<Move>,
}

/// Where a change is made from, and by whom.
pub struct From<'a> {
    pub project_id: &'a str,
    pub thread_id: &'a str,
    pub by: &'a Changer,
    pub actor_id: &'a str,
}

/// What stands of a change as it is kept: made at once, or asked of the person, with what the agent says it is for.
pub enum Stands<'a> {
    Made,
    Asked { why: Option<&'a str> },
}

/// Keeps a change, with its line or its card in the agent's thread. Its row's id.
pub fn keep(
    writing: &Writing<'_>,
    from: &From<'_>,
    section: &Section,
    decided: Decided,
    stands: &Stands<'_>,
) -> Result<String, ActError> {
    let id = writing.id::<kinds::ThreadItem>()?.to_string();
    let project = (section.whose == Whose::Project).then_some(from.project_id);
    let (name, title) = writing.read(|connection| {
        let name = "SELECT name FROM projects WHERE id = ?1";
        let name: Option<String> = first(connection, name, [project], |row| row.get(0))?;
        Ok::<_, ActError>((name, from.by.title(connection)?))
    })?;
    let (state, why) = match stands {
        Stands::Made => ("done", None),
        Stands::Asked { why } => ("asked", *why),
    };
    let is_asked = state == "asked";
    let by = fields! {
        "kind" => from.by.kind(),
        "taskId" => from.by.task.clone(),
        "title" => title,
    };
    let Decided {
        change,
        before,
        after,
        moves,
    } = decided;
    let moves: Vec<Json> = moves
        .into_iter()
        .map(|one| {
            fields! {
                "key" => one.key,
                "label" => one.label,
                "before" => one.before,
                "after" => one.after,
                "changes" => one.changes,
                "widens" if one.widens.then_some(true),
            }
        })
        .collect();
    let card = content!(Setting;
        "changeId" => (!is_asked).then(|| id.clone()),
        "section" => section.id,
        "title" => section.title,
        "project" => name.as_deref().map(shown),
        "moves" => moves,
        "by" => by.clone(),
        "loosens" => is_asked,
        "words" => Json::Null,
        "why" => why.map(shown),
        "state" => state,
        "said" => Json::Null,
    );
    let item = add_item(writing, &At::of(from.project_id, from.thread_id), &card)?;
    let at = writing.timestamp()?;
    writing.insert(&set!("setting_changes";
        "id" => id.clone(),
        "project_id" => project.map(str::to_owned),
        "section" => section.id.to_owned(),
        "change" => super::values::stable(&change),
        "before" => super::values::stable(&before),
        "after" => super::values::stable(&after),
        "by_kind" => from.by.kind().to_owned(),
        "by_task_id" => from.by.task.clone(),
        "thread_id" => from.thread_id.to_owned(),
        "item_id" => item.id,
        "loosens" => i64::from(is_asked),
        "state" => state.to_owned(),
        "created_at" => at.clone(),
        "updated_at" => at,
    ))?;
    if !is_asked {
        writing.record(&Fact {
            project_id: project,
            aggregate_type: AggregateType::Setting,
            aggregate_id: &id,
            revision: 1,
            kind: "setting.changed",
            payload: fields! {
                "section" => section.id,
                "before" => before,
                "after" => after,
                "by" => by,
                "words" => Json::Null,
            },
            actor_id: from.actor_id,
            command_id: None,
        })?;
    }
    Ok(id)
}

/// How a change ends, or an asked one is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    /// The person's yes made it: made as their own change, its line the card's.
    Pressed,
    Undone,
    Declined,
    /// Nothing was done, for this.
    Moot(&'static str),
}

/// Sets a row's state, and its line's, and says so in the record.
pub fn settle(
    writing: &Writing<'_>,
    row: &Kept,
    ends: Ends,
    instance: &Instance,
) -> Result<(), ActError> {
    let (state, kind, said) = match ends {
        Ends::Pressed => ("done", "setting.changed", None),
        Ends::Undone => ("undone", "setting.undone", None),
        Ends::Declined => ("declined", "setting.declined", None),
        Ends::Moot(said) => ("moot", "setting.moot", Some(said)),
    };
    let revision = writing.change(
        &row.id,
        &set!("setting_changes"; "state" => state.to_owned(), "updated_at" => writing.timestamp()?),
    )?;
    let Some(item_id) = &row.item_id else {
        return Ok(());
    };
    let item: Option<(String, String)> = writing.read(|connection| {
        let item = "SELECT content, project_id FROM thread_items WHERE id = ?1";
        let read = first(connection, item, [item_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        });
        read.map_err(ActError::from)
    })?;
    let item = item.and_then(|(content, project)| {
        Some((Content::read(ThreadItemKind::Setting, &content)?, project))
    });
    let Some((mut content, project_id)) = item else {
        return Ok(());
    };
    content.set("state", state);
    content.set("said", said);
    if ends == Ends::Pressed {
        content.set("changeId", row.id.as_str());
    }
    update_item(writing, &project_id, item_id, &content)?;
    let is_pressed = ends == Ends::Pressed;
    writing.record(&Fact {
        project_id: row.project_id.as_deref(),
        aggregate_type: AggregateType::Setting,
        aggregate_id: &row.id,
        revision,
        kind,
        payload: match is_pressed {
            true => fields! {
                "section" => row.section.as_str(),
                "before" => row.before.clone(),
                "after" => row.after.clone(),
                "pressed" => true,
            },
            false => fields! { "said" => said },
        },
        actor_id: match is_pressed {
            true => &instance.person_id,
            false => &instance.system_id,
        },
        command_id: None,
    })?;
    Ok(())
}

/// What a change's line said of one setting: the same words Settings reads.
pub fn lines_of(connection: &Connection, row: &Kept, key: &str) -> Result<Vec<String>, ReadError> {
    let item = "SELECT content FROM thread_items WHERE id = ?1";
    let content: Option<String> = first(connection, item, [&row.item_id], |row| row.get(0))?;
    let content = content.and_then(|content| Json::parse(&content).ok());
    let moves = match content.as_ref().and_then(|content| content.get("moves")) {
        Some(Json::List(moves)) => moves.as_slice(),
        _ => &[],
    };
    let of_key = moves.iter().find(|one| one.text_of("key") == Some(key));
    let lines = match of_key.and_then(|one| one.get("changes")) {
        Some(Json::List(lines)) => lines.as_slice(),
        _ => &[],
    };
    let line = |one: &Json| match one {
        Json::Text(line) => Some(line.clone()),
        _ => None,
    };
    Ok(lines.iter().filter_map(line).collect())
}
