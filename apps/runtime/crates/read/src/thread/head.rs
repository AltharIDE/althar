//! A task's head in its thread: what its rows alone say of it (`thread`, packages/runtime/src/read/queries/thread.ts).

use althar_rt_place::setups::UNSET;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::AttachedFile;
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use crate::items::handed::pictures_of;
use crate::json::{decoded, parse, text_or_none};
use crate::standing::facts::Facts;

/// The task a thread is of, or a helper's works for.
pub struct Head {
    pub project_id: String,
    pub project_name: String,
    pub task_id: String,
    pub title: String,
    pub description: String,
    pub request: Option<String>,
    pub slug: String,
    pub state: String,
    pub branch: Option<String>,
    pub worktree: Option<String>,
    pub base_ref: Option<String>,
    pub settled_at: Option<String>,
    resolve_conflicts: Option<bool>,
    project_resolves: Option<i64>,
    allow_everything: bool,
    project_allows: bool,
    pub made_change_at: Option<String>,
}

pub fn head(facts: &Facts<'_>, thread_id: &str) -> Result<Head, ReadError> {
    let found = first(
        facts.connection,
        "SELECT p.id, p.name, k.id, k.title, k.description, k.request, k.slug, k.state,
          k.settled_at, CASE WHEN w.branched_at IS NULL THEN NULL ELSE w.branch END, w.path, w.base_ref, k.resolve_conflicts,
          (SELECT e.occurred_at FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id AND e.type = 'task.made_change'
            ORDER BY e.sequence DESC LIMIT 1) AS made_change_at,
          (SELECT json_extract(r.rules, '$.resolveConflicts') FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1) AS project_resolves,
          k.allow_everything,
          -- By the switch, or as an earlier revision said it, as a mode.
          (SELECT json_extract(r.rules, '$.allowEverything') IS 1 OR json_extract(r.rules, '$.permissions') IS 'allow'
            FROM policies r WHERE r.project_id = p.id ORDER BY r.revision DESC LIMIT 1) AS project_allows
        FROM threads t JOIN tasks k ON k.id = t.task_id JOIN projects p ON p.id = t.project_id
        LEFT JOIN folders w ON w.id = (SELECT f.id FROM folders f JOIN repository_bindings fb ON fb.id = f.binding_id WHERE f.task_id = k.id AND f.device_id = ?2 ORDER BY fb.created_at, fb.rowid LIMIT 1)
        WHERE t.id = ?1 AND (t.kind = 'task' OR EXISTS (SELECT 1 FROM helpers h WHERE h.thread_id = t.id))",
        [thread_id, &facts.instance.device_id],
        |row| {
            Ok(Head {
                project_id: row.get(0)?,
                project_name: row.get(1)?,
                task_id: row.get(2)?,
                title: row.get(3)?,
                description: row.get(4)?,
                request: row.get(5)?,
                slug: row.get(6)?,
                state: row.get(7)?,
                settled_at: row.get(8)?,
                branch: row.get(9)?,
                worktree: row.get(10)?,
                base_ref: row.get(11)?,
                resolve_conflicts: row.get::<_, Option<i64>>(12)?.map(|kept| kept == 1),
                made_change_at: row.get(13)?,
                project_resolves: row.get(14)?,
                allow_everything: row.get::<_, i64>(15)? == 1,
                project_allows: row.get::<_, Option<i64>>(16)? == Some(1),
            })
        },
    )?;
    found.ok_or_else(|| ReadError::NotFound {
        kind: "task thread",
        id: thread_id.to_owned(),
    })
}

impl Head {
    /// What it says for itself.
    pub fn said(&self) -> Map<String, Value> {
        let mut said = Map::new();
        let mut put = |key: &str, value: Value| said.insert(key.to_owned(), value);
        put("id", self.task_id.as_str().into());
        put("title", self.title.as_str().into());
        put("description", self.description.as_str().into());
        put("request", self.request.clone().into());
        put("slug", self.slug.as_str().into());
        put("state", self.state.as_str().into());
        put("branch", self.branch.clone().into());
        put("worktree", self.worktree.clone().into());
        put("baseRef", self.base_ref.clone().into());
        put("madeChangeAt", self.made_change_at.clone().into());
        put("settledAt", self.settled_at.clone().into());
        // On unless the person turned it off.
        let resolves =
            json!({ "task": self.resolve_conflicts, "project": self.project_resolves != Some(0) });
        put("resolveConflicts", resolves);
        let allows = json!({ "task": self.allow_everything, "project": self.project_allows });
        put("allowEverything", allows);
        said
    }
}

/// What its rows beside it say, each where there is anything to say.
pub fn beside(
    facts: &Facts<'_>,
    task_id: &str,
    said: &mut Map<String, Value>,
) -> Result<(), ReadError> {
    let connection = facts.connection;
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            said.insert(key.to_owned(), value);
        }
    };
    let sent: Vec<Value> = rows(
        connection,
        "SELECT ti.content FROM task_request_inputs r JOIN thread_items ti ON ti.user_input_id = r.user_input_id AND ti.kind = 'user_message'
        WHERE r.task_id = ?1 ORDER BY r.position, ti.sequence",
        [task_id],
        |row| Ok(parse(&row.get::<_, String>(0)?)),
    )?;
    let some = |all: Vec<Value>| (!all.is_empty()).then(|| Value::Array(all));
    let pictures = sent
        .iter()
        .flat_map(|sent| pictures_of(sent.get("pictures")));
    put("requestPictures", some(pictures.collect()));
    let files = (sent.iter())
        .filter_map(|sent| decoded::<Vec<AttachedFile>>(sent.get("files")))
        .flatten()
        .map(|file| json!(file));
    put("requestFiles", some(files.collect()));
    // An artifact's own chat opens as the artifact (ADR-104): the canvas it is about.
    let artifact: Option<(i64, Option<String>)> = first(
        connection,
        "SELECT artifact_chat, artifact_canvas_id FROM tasks WHERE id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let canvas = artifact.filter(|(chat, _)| *chat == 1);
    put(
        "artifact",
        canvas.map(|(_, canvas)| json!({ "canvasId": canvas })),
    );
    put("helpers", some(helpers(connection, task_id)?));
    put("moving", moving(connection, task_id)?);
    put(
        "folder",
        folder(facts, task_id)?.map(|folder| folder.into()),
    );
    // Said as null where there is none, as the TypeScript says it.
    put(
        "placing",
        Some(placing(connection, task_id)?.unwrap_or_default()),
    );
    let worker: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(parameters, '$.workerId') AS worker_id FROM task_plans
    WHERE state = 'accepted' AND task_id = ?1
    ORDER BY decided_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    put("workerId", Some(worker.flatten().into()));
    Ok(())
}

/// Its lead's helpers at work (ADR-087), each on its change.
fn helpers(connection: &Connection, task_id: &str) -> Result<Vec<Value>, ReadError> {
    rows(
        connection,
        "SELECT h.id, h.name, w.name AS change, coalesce(h.model, h.agent_id) AS model FROM helpers h LEFT JOIN folders w ON w.id = h.folder_id
        WHERE h.task_id = ?1 AND h.state = 'working' ORDER BY h.started_at",
        [task_id],
        |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "change": row.get::<_, Option<String>>(2)?,
                "model": row.get::<_, String>(3)?,
            }))
        },
    )
}

/// A move between a worktree and Local that waits: where to, why, and what it asks of the person, as last said.
fn moving(connection: &Connection, task_id: &str) -> Result<Option<Value>, ReadError> {
    first(
        connection,
        "SELECT w.moving_to, json_extract(e.payload, '$.why') AS why, json_extract(e.payload, '$.seen.branch') AS branch,
          json_extract(e.payload, '$.seen.head') AS head
        FROM folders w LEFT JOIN record_events e ON e.rowid = (
          SELECT max(x.rowid) FROM record_events x
          WHERE x.aggregate_type = 'folder' AND x.aggregate_id = w.id AND x.type = 'folder.move_waits')
        WHERE w.task_id = ?1 AND w.moving_to IS NOT NULL LIMIT 1",
        [task_id],
        |row| {
            let why: Option<String> = row.get(1)?;
            let mut moving = json!({
                "to": row.get::<_, String>(0)?,
                "why": why.unwrap_or_default(),
            });
            if let Some(head) = row.get::<_, Option<String>>(3)? {
                let branch: Option<String> = row.get(2)?;
                moving["seen"] = json!({ "branch": branch, "head": head });
            }
            Ok(moving)
        },
    )
}

/// Where its folder is (`folderOf`, workspace/worktrees/bringBack.ts): removed, while every one of its worktrees here is;
/// coming back, while one put back isn't set up again yet; none while it is here.
fn folder(facts: &Facts<'_>, task_id: &str) -> Result<Option<&'static str>, ReadError> {
    let found: Option<(i64, i64, i64)> = first(
        facts.connection,
        &format!("SELECT count(*) AS total, coalesce(sum(state = 'cleaned'), 0) AS removed,
        coalesce(sum(state = 'ready' AND access = 'write' AND cleaned_at IS NOT NULL AND {UNSET}), 0) AS coming_back
      FROM folders w WHERE task_id = ?1 AND device_id = ?2"),
        [task_id, &facts.instance.device_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let (total, removed, coming_back) = found.unwrap_or_default();
    Ok(if total == 0 {
        None
    } else if removed == total {
        Some("removed")
    } else {
        (coming_back > 0).then_some("returning")
    })
}

/// Its move to another computer that waits for its lead's turn to end (`placingOf`, workspace/workers/taskPlaces.ts):
/// where to, and what it says meanwhile.
fn placing(connection: &Connection, task_id: &str) -> Result<Option<Value>, ReadError> {
    let kept: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(parameters, '$.movingTo') AS moving_to FROM task_plans WHERE task_id = ?1 AND state = 'accepted'
      ORDER BY decided_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let Some(moving) = kept.flatten().map(|kept| parse(&kept)) else {
        return Ok(None);
    };
    let why = text_or_none(&moving, "why").unwrap_or("Moves once its lead’s turn ends.");
    Ok(text_or_none(&moving, "to").map(|to| json!({ "to": to, "why": why })))
}
