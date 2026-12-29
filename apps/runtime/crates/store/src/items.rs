//! What a thread keeps (packages/runtime/src/store/threads/threads.ts): an item is added at its end, with what its kind
//! keeps, the record it stands for beside it, and the feed told.

use althar_domain::{AggregateType, ThreadItemKind, kinds};
use althar_record::json::Json;
use althar_record::{Change, Writing, fields, sql};

use crate::acts::ActError;
use crate::reads::first;
use crate::search_rows::index_task;

/// Where an item goes, and the agent's session and turn it came of.
#[derive(Clone, Copy, Debug, Default)]
pub struct ItemPlace<'a> {
    pub project_id: &'a str,
    pub thread_id: &'a str,
    pub session_id: Option<&'a str>,
    pub delivery_id: Option<&'a str>,
}

impl<'a> ItemPlace<'a> {
    /// In a thread, of no agent's.
    pub fn of(project_id: &'a str, thread_id: &'a str) -> Self {
        Self {
            project_id,
            thread_id,
            ..Self::default()
        }
    }
}

/// What an item answers, and its id where the caller made it first, to keep what belongs to it before it is added.
#[derive(Clone, Copy, Debug, Default)]
pub struct ItemLinks<'a> {
    pub id: Option<&'a str>,
    pub tool_call_id: Option<&'a str>,
    pub user_input_id: Option<&'a str>,
}

/// The record an item stands for (`SUBJECTS`), which finds it by its column; none for a kind that stands for none.
fn subject_of(kind: ThreadItemKind, content: &Json) -> Option<String> {
    let key = match kind {
        ThreadItemKind::Task | ThreadItemKind::Artifact => "taskId",
        ThreadItemKind::IssueDraft | ThreadItemKind::ReviewDraft => "draftId",
        ThreadItemKind::IssueChanges => "changesId",
        ThreadItemKind::Automation => "automationId",
        ThreadItemKind::Question => "attentionId",
        _ => return None,
    };
    let subject = content.text_of(key).filter(|subject| !subject.is_empty());
    subject.map(str::to_owned)
}

/// A step result's step, which finds a step's latest report by its column.
fn step_of(kind: ThreadItemKind, content: &Json) -> Option<String> {
    let step = content.text_of("step").filter(|step| !step.is_empty());
    step.filter(|_| kind == ThreadItemKind::StepResult)
        .map(str::to_owned)
}

/// Adds an item at the end of the thread: its id.
pub fn add_item(
    writing: &Writing<'_>,
    place: &ItemPlace<'_>,
    kind: ThreadItemKind,
    content: &Json,
    links: &ItemLinks<'_>,
) -> Result<String, ActError> {
    let id = match links.id {
        Some(id) => id.to_owned(),
        None => writing.id::<kinds::ThreadItem>()?,
    };
    writing.run(
        sql!(
            "INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, user_input_id, delivery_id, provider_session_id, tool_call_id, content, subject_id, step, created_at)
          VALUES (?1, ?2, ?3, (SELECT coalesce(max(sequence), 0) + 1 FROM thread_items WHERE thread_id = ?3),
            ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
        ),
        (
            &id,
            place.project_id,
            place.thread_id,
            kind.as_str(),
            links.user_input_id,
            place.delivery_id,
            place.session_id,
            links.tool_call_id,
            content.text(),
            subject_of(kind, content),
            step_of(kind, content),
            writing.timestamp()?,
        ),
    )?;
    writing.notify(&Change {
        project_id: Some(place.project_id),
        aggregate_type: AggregateType::ThreadItem,
        aggregate_id: &id,
        revision: 1,
    })?;
    // What the person asks of a task, and what its lead reports, are what it is found by.
    if matches!(
        kind,
        ThreadItemKind::UserMessage | ThreadItemKind::StepResult
    ) {
        let task: Option<Option<String>> = writing.read(|connection| {
            first(
                connection,
                "SELECT task_id FROM threads WHERE id = ?1",
                [place.thread_id],
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        if let Some(task_id) = task.flatten() {
            index_task(writing, &task_id)?;
        }
    }
    Ok(id)
}

/// A line of Althar's own in a thread, of no weight: what it says, and how the thread draws it.
pub fn add_note(
    writing: &Writing<'_>,
    place: &ItemPlace<'_>,
    title: &str,
    role: Option<&str>,
) -> Result<(), ActError> {
    let content = fields! {
        "source" => "runtime", "severity" => "info", "title" => title, "role" if role
    };
    add_item(
        writing,
        place,
        ThreadItemKind::Notice,
        &content,
        &ItemLinks::default(),
    )?;
    Ok(())
}
