//! The home (packages/runtime/src/read/queries/home.ts): every project, and across them what waits on the person, what
//! runs, and what the loop did since they last left it.

use althar_kit::clock::iso_of_millis;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{
    HeardHomeCall, HomeEvent, HomeEventAnswered, HomeEventAnsweredBy, HomeSnapshot, HomeTask,
    ProjectList, ProjectSummary, ThreadItem,
};
use rusqlite::Connection;
use serde_json::json;

use crate::Reading;
use crate::calls::{CallRow, call_rows, home_call};
use crate::cards::Cards;
use crate::feed;
use crate::items::{ItemRow, item_of};
use crate::json::{parse, text};
use crate::projects::projects;

/// How far back the home reads what the loop did, before the person has ever left it here.
const FIRST_LOOK: i64 = 24 * 60 * 60 * 1000;
/// The most of what the loop did the home reads.
const EVENTS: i64 = 50;

/// What waits on the person across the projects (`waiting`): each task the home shows, as its card stands, and the calls.
pub(crate) fn waiting(
    connection: &Connection,
    reading: &Reading,
) -> Result<(Vec<HomeTask>, Vec<CallRow>), ReadError> {
    let tasks = Cards::new(connection, reading)?.home()?;
    Ok((tasks, call_rows(connection, None)?))
}

/// Every project, newest first, and how much waits on the person in each.
pub fn projects_listed(
    connection: &Connection,
    reading: &Reading,
) -> Result<Vec<ProjectSummary>, ReadError> {
    let (tasks, calls) = waiting(connection, reading)?;
    projects(connection, reading, &tasks, &calls)
}

/// [`projects_listed`], with where the feed stood.
pub fn project_list(connection: &Connection, reading: &Reading) -> Result<ProjectList, ReadError> {
    let (at, positions) = feed::standing_now(connection, &reading.instance)?;
    Ok(ProjectList {
        cursor: at,
        projects: projects_listed(connection, reading)?,
        positions: Some(positions),
        extra: Default::default(),
    })
}

/// The home, with what the loop did since `since`, or since the person last left the home on `device_id`, or, before
/// they ever did, over the last day.
pub fn home(
    connection: &Connection,
    reading: &Reading,
    since: Option<String>,
    device_id: &str,
) -> Result<HomeSnapshot, ReadError> {
    let (at, positions) = feed::standing_now(connection, &reading.instance)?;
    let looked: Option<String> = first(
        connection,
        "SELECT home_looked_at AS looked FROM devices WHERE id = ?1",
        [device_id],
        |row| row.get(0),
    )?
    .flatten();
    let from = since
        .or_else(|| looked.clone())
        .unwrap_or_else(|| iso_of_millis(reading.clock.now_millis() - FIRST_LOOK));
    let (tasks, calls) = waiting(connection, reading)?;
    let events = events_since(connection, reading, &from)?;
    let projects = projects(connection, reading, &tasks, &calls)?;
    Ok(HomeSnapshot {
        cursor: at,
        looked,
        since: from,
        tasks,
        calls: calls
            .iter()
            .map(|call| HeardHomeCall::HomeCall(home_call(call)))
            .collect(),
        events,
        projects,
        positions: Some(positions),
        extra: Default::default(),
    })
}

/// What the loop did since `from`, newest first, never what the person did (`eventsSince`): each step's result, each
/// usage limit and quiet step it dealt with, and the permission asks the projects' rules answered, counted.
fn events_since(
    connection: &Connection,
    reading: &Reading,
    from: &str,
) -> Result<Vec<HomeEvent>, ReadError> {
    let found = rows(
        connection,
        "SELECT i.id, i.sequence, i.kind, i.content, i.created_at, i.project_id, k.id AS task_id, t.id AS thread_id, k.slug, k.title
        FROM thread_items i JOIN threads t ON t.id = i.thread_id AND t.kind = 'task' JOIN tasks k ON k.id = t.task_id
        JOIN projects p ON p.id = i.project_id
        WHERE p.archived_at IS NULL AND i.created_at > ?1
          AND (i.kind = 'step_result' OR (i.kind = 'notice' AND json_extract(i.content, '$.about') = 'stall'))
        ORDER BY i.created_at DESC, i.sequence DESC LIMIT ?2",
        (from, EVENTS),
        |row| {
            let item = ItemRow {
                id: row.get(0)?,
                sequence: row.get(1)?,
                kind: row.get(2)?,
                content: row.get(3)?,
                created_at: row.get(4)?,
                ..ItemRow::default()
            };
            let task = json!({
                "id": row.get::<_, String>(6)?,
                "threadId": row.get::<_, String>(7)?,
                "slug": row.get::<_, String>(8)?,
                "title": row.get::<_, String>(9)?,
            });
            Ok((item, row.get::<_, String>(5)?, task))
        },
    )?;
    let mut events = Vec::new();
    for (row, project_id, task) in found {
        let base =
            json!({ "id": row.id, "at": row.created_at, "projectId": project_id, "task": task });
        let more = match item_of(&row)? {
            Some(ThreadItem::StepResultItem(item)) => {
                json!({ "kind": "step", "result": item.content })
            }
            Some(ThreadItem::NoticeItem(item)) => json!({
                "kind": "dealt",
                "about": if text(&parse(&row.content), "about") == "stall" { "stall" } else { "limit" },
                "title": item.content.title,
                "description": item.content.description,
            }),
            _ => continue,
        };
        let mut event = base;
        if let (Some(event), serde_json::Value::Object(more)) = (event.as_object_mut(), more) {
            event.extend(more);
        }
        let event = serde_json::from_value(event).map_err(|error| {
            ReadError::unreadable(format!("the {} {} as an event", row.kind, row.id), error)
        })?;
        events.push(event);
    }
    // Each automatic answer counted under whoever made it, never the person's own answers.
    let instance = &reading.instance;
    let answered: Vec<(String, i64, String)> = rows(
        connection,
        "SELECT d.decided_by_actor_id AS actor_id, count(*) AS count, min(d.decided_at) AS first
        FROM decisions d JOIN projects p ON p.id = d.project_id
        WHERE p.archived_at IS NULL AND d.permission_request_id IS NOT NULL
          AND d.decided_by_actor_id IN (?1, ?2) AND d.decided_at > ?3
        GROUP BY d.decided_by_actor_id",
        (&instance.system_id, &instance.coordinator_id, from),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    for (actor_id, count, first) in answered {
        let by = if actor_id == instance.coordinator_id {
            HomeEventAnsweredBy::Coordinator
        } else {
            HomeEventAnsweredBy::Rules
        };
        events.push(HomeEvent::Answered(HomeEventAnswered {
            kind: Default::default(),
            id: format!("answered:{}:{from}", by.as_str()),
            by: Some(by),
            at: first,
            count: (count as f64).into(),
            extra: Default::default(),
        }));
    }
    Ok(events)
}
