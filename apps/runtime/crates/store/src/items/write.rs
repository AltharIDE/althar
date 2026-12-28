//! The thread's items as they are written (packages/runtime/src/store/threads/threads.ts): what the person reads
//! (docs/architecture/01). Each is added at the end of its thread and changed where it stands, with the record it stands
//! for, its task's search row and its change on the feed in the same transaction.

use althar_domain::{AggregateType, ThreadItemKind, kinds};
use althar_kit::js;
use althar_record::json::Json;
use althar_record::rusqlite::types::Value;
use althar_record::{Change, Writing, fields, set};

use super::Content;
use crate::acts::ActError;
use crate::content;
use crate::reads::{first, rows};
use crate::search_rows::index_thread;
use crate::tools::moves::tool_call_moved;

/// Where an item is added: the thread, and the session and the turn it is of, where it is one's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct At {
    pub project_id: String,
    pub thread_id: String,
    pub session_id: Option<String>,
    pub delivery_id: Option<String>,
}

impl At {
    /// In a thread, of no agent's.
    pub fn thread(project_id: &str, thread_id: &str) -> Self {
        Self {
            project_id: project_id.to_owned(),
            thread_id: thread_id.to_owned(),
            ..Self::default()
        }
    }
}

/// What an item answers, and its id where the caller made it first, to keep what belongs to it before it is added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Links {
    pub tool_call_id: Option<String>,
    pub user_input_id: Option<String>,
    pub id: Option<String>,
}

/// An item, and where the thread places it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub id: String,
    pub sequence: i64,
}

/// Adds an item at the end of the thread, with what its kind keeps.
pub fn add_item(writing: &Writing<'_>, at: &At, content: &Content) -> Result<Added, ActError> {
    add_linked(writing, at, content, Links::default())
}

/// Adds an item as [`add_item`] does, with what it answers.
pub fn add_linked(
    writing: &Writing<'_>,
    at: &At,
    content: &Content,
    links: Links,
) -> Result<Added, ActError> {
    let id = match links.id {
        Some(id) => id,
        None => writing.id::<kinds::ThreadItem>()?,
    };
    let last: Option<i64> = writing.read(|connection| {
        first(
            connection,
            "SELECT coalesce(max(sequence), 0) FROM thread_items WHERE thread_id = ?1",
            [&at.thread_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    let sequence = last.unwrap_or_default() + 1;
    let kind = content.kind();
    writing.insert(&set!("thread_items";
        "id" => id.clone(),
        "project_id" => at.project_id.clone(),
        "thread_id" => at.thread_id.clone(),
        "sequence" => sequence,
        "kind" => kind.as_str().to_owned(),
        "user_input_id" => or_null(links.user_input_id),
        "delivery_id" => or_null(at.delivery_id.clone()),
        "provider_session_id" => or_null(at.session_id.clone()),
        "tool_call_id" => or_null(links.tool_call_id),
        "content" => content.stored(),
        "subject_id" => or_null(content.subject().map(str::to_owned)),
        "step" => or_null(content.step().map(str::to_owned)),
        "created_at" => writing.timestamp()?,
    ))?;
    said(writing, &at.project_id, &id, 1)?;
    // What the person asks of a task, and what its lead reports, are what it is found by.
    if matches!(
        kind,
        ThreadItemKind::UserMessage | ThreadItemKind::StepResult
    ) {
        index_thread(writing, &at.thread_id)?;
    }
    // A tool call started: what the lead's edits left is read again.
    if kind == ThreadItemKind::ToolCall {
        moved(writing, &at.thread_id);
    }
    Ok(Added { id, sequence })
}

/// A line of Althar's own in a thread, of no weight: what it says, and how the thread draws it.
pub fn add_note(
    writing: &Writing<'_>,
    at: &At,
    title: &str,
    role: Option<&str>,
) -> Result<(), ActError> {
    let content = content!(Notice;
        "source" => "runtime", "severity" => "info", "title" => title, "role" if role
    );
    add_item(writing, at, &content)?;
    Ok(())
}

fn or_null(text: Option<String>) -> Value {
    text.map_or(Value::Null, Value::Text)
}

/// Says on the feed that an item is at this revision.
pub(super) fn said(
    writing: &Writing<'_>,
    project_id: &str,
    id: &str,
    revision: i64,
) -> Result<(), ActError> {
    writing.notify(&Change {
        project_id: Some(project_id),
        aggregate_type: AggregateType::ThreadItem,
        aggregate_id: id,
        revision,
    })?;
    Ok(())
}

pub(super) fn moved(writing: &Writing<'_>, thread_id: &str) {
    let thread_id = thread_id.to_owned();
    writing.once_kept(move || tool_call_moved(&thread_id));
}

/// Moves an item to the end of its thread, unless nothing but `after` follows it already. It keeps when it was made; windows
/// read it again, and place it by its new sequence.
pub fn move_to_end(
    writing: &Writing<'_>,
    project_id: &str,
    thread_id: &str,
    id: &str,
    after: &[&str],
) -> Result<(), ActError> {
    let (behind, last) = writing.read(|connection| {
        let behind: Vec<String> = rows(
            connection,
            "SELECT id FROM thread_items
          WHERE thread_id = ?1 AND sequence > (SELECT sequence FROM thread_items WHERE id = ?2)",
            [thread_id, id],
            |row| row.get(0),
        )?;
        let last: Option<Option<i64>> = first(
            connection,
            "SELECT max(sequence) FROM thread_items WHERE thread_id = ?1",
            [thread_id],
            |row| row.get(0),
        )?;
        Ok::<_, ActError>((behind, last.flatten().unwrap_or_default()))
    })?;
    if behind.iter().all(|other| after.contains(&other.as_str())) {
        return Ok(());
    }
    let revision = writing.change(id, &set!("thread_items"; "sequence" => last + 1))?;
    said(writing, project_id, id, revision)
}

/// Replaces an item's content, with what its kind keeps, and says so.
pub fn update_item(
    writing: &Writing<'_>,
    project_id: &str,
    id: &str,
    content: &Content,
) -> Result<i64, ActError> {
    let revision = update_quietly(writing, id, content)?;
    said(writing, project_id, id, revision)?;
    Ok(revision)
}

/// Replaces an item's content with nothing on its project's log, as for a message saved while it streams, which watching
/// clients have from the live lane.
pub fn update_quietly(writing: &Writing<'_>, id: &str, content: &Content) -> Result<i64, ActError> {
    // A tool call's status, as it stood: one that changes moves what the lead's edits left.
    if let Some(status) = content.get("status") {
        let was: Option<(String, String, String)> = writing.read(|connection| {
            first(
                connection,
                "SELECT thread_id, kind, content FROM thread_items WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(ActError::from)
        })?;
        if let Some((thread_id, kind, was)) = was
            && kind == ThreadItemKind::ToolCall.as_str()
            && Json::parse(&was)
                .ok()
                .as_ref()
                .and_then(|was| was.get("status"))
                != Some(status)
        {
            moved(writing, &thread_id);
        }
    }
    let columns = set!("thread_items";
        "content" => content.stored(),
        "subject_id" => or_null(content.subject().map(str::to_owned)),
        "step" => or_null(content.step().map(str::to_owned)),
    );
    Ok(writing.change(id, &columns)?)
}

/// A session's tool call, as the thread keeps it, and the revision it is at.
#[derive(Clone, Debug)]
pub struct ToolItem {
    pub id: String,
    pub content: Content,
    pub revision: i64,
}

/// A session's tool call, by the agent's id for it (`toolItem`).
pub fn tool_item(
    writing: &Writing<'_>,
    session_id: &str,
    tool_call_id: &str,
) -> Result<Option<ToolItem>, ActError> {
    writing.read(|connection| {
        let found = first(
            connection,
            "SELECT id, content, revision FROM thread_items WHERE provider_session_id = ?1 AND tool_call_id = ?2",
            [session_id, tool_call_id],
            |row| Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?)),
        )?;
        Ok(found.map(|(id, content, revision)| ToolItem {
            id,
            content: read_call(&content),
            revision,
        }))
    })
}

/// A tool call's content as the store has it.
pub(super) fn read_call(json: &str) -> Content {
    Content::read(ThreadItemKind::ToolCall, json)
        .unwrap_or_else(|| Content::made(ThreadItemKind::ToolCall, Json::Fields(Vec::new())))
}

/// How much of an Althar tool's input, and of its error, a thread keeps of a call made inside another tool.
const CALL_KEPT: usize = 300;

/// A tool of Althar's own that an agent's code called: what it was given, and why it failed, where it did.
#[derive(Clone, Copy, Debug)]
pub struct AltharCall<'a> {
    pub tool: &'a str,
    pub input: &'a Json,
    pub error: Option<&'a str>,
}

/// Keeps on an agent's code tool, which runs the model's code and names nothing it calls, the Althar tool that code called,
/// what it was given, shortened, and why it failed where it did (`keepAltharCall`). Without it the thread shows a bare
/// `execute`, and a refusal or a malformed argument is lost with it. The latest such call still open takes it; none, or a
/// call that already says its command, takes nothing.
pub fn keep_althar_call(
    writing: &Writing<'_>,
    project_id: &str,
    thread_id: &str,
    session_id: &str,
    call: AltharCall<'_>,
) -> Result<(), ActError> {
    let open: Vec<(String, String)> = writing.read(|connection| {
        rows(
            connection,
            "SELECT id, content FROM thread_items
      WHERE thread_id = ?1 AND provider_session_id = ?2 AND kind = 'tool_call'
      ORDER BY sequence DESC LIMIT 8",
            [thread_id, session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    let bare = |content: &Content| match content.get("rawInput") {
        None | Some(Json::Null) => true,
        Some(Json::Fields(input)) => input.is_empty(),
        Some(Json::List(input)) => input.is_empty(),
        Some(_) => false,
    };
    let running =
        |content: &Content| matches!(content.text_of("status"), Some("pending" | "in_progress"));
    let mut calls = open.iter().map(|(id, json)| (id, read_call(json)));
    let takes = |content: &Content| {
        content.text_of("kind") == Some("execute") && running(content) && bare(content)
    };
    let Some((id, mut content)) = calls.find(|(_, content)| takes(content)) else {
        return Ok(());
    };
    let input = match call.input {
        Json::Fields(input) => input
            .iter()
            .map(|(key, value)| (key.clone(), Json::from(shown(value))))
            .collect(),
        _ => Vec::new(),
    };
    let error = call.error.map(|error| shown(&error.into()));
    let kept = fields! { "tool" => call.tool, "input" => Json::Fields(input), "error" if error };
    // The calls it kept as it kept them, those of another shape too.
    let mut althar = match content.as_kept("althar") {
        Some(Json::List(had)) => had.clone(),
        _ => Vec::new(),
    };
    althar.push(kept);
    content.set("althar", Json::List(althar));
    update_item(writing, project_id, id, &content)?;
    Ok(())
}

fn shown(value: &Json) -> String {
    let text = match value {
        Json::Text(text) => text.clone(),
        other => other.text(),
    };
    if js::length(&text) > CALL_KEPT {
        format!("{}…", js::slice_to(&text, CALL_KEPT))
    } else {
        text
    }
}
