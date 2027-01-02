//! A project's canvases (packages/runtime/src/coordinator/canvases/canvases.ts, `list`, `get` and `text`), and where each is saved in
//! a repository (canvasSaves.ts, `saved`).

use std::collections::HashSet;

use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Artifacts, ReadError};
use althar_wire::generated::{ArtifactDrawing, CanvasDetail, CanvasSummary, CanvasText};
use rusqlite::{Connection, Row};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::json::parse;
use crate::nulls::with_nulls;

/// A canvas itself, without its versions.
struct Canvas {
    id: String,
    project_id: String,
    name: String,
    group: Option<String>,
    archived: bool,
}

impl Canvas {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            group: row.get(5)?,
            archived: row.get::<_, Option<String>>(6)?.is_some(),
        })
    }
}

/// A project's canvases, the latest drawn first; archived ones only where asked.
pub fn list(
    connection: &Connection,
    project_id: &str,
    archived: bool,
) -> Result<Vec<CanvasSummary>, ReadError> {
    let found = rows(
        connection,
        "SELECT c.id, c.project_id, c.name, c.title, c.kind, c.group_name, c.archived_at FROM canvases c
              WHERE c.project_id = ?1 AND (c.archived_at IS NULL OR ?2 = 1)
              ORDER BY (SELECT max(v.created_at) FROM canvas_versions v WHERE v.canvas_id = c.id) DESC, c.name",
        (project_id, archived),
        Canvas::read,
    )?;
    let mut all = Vec::new();
    for canvas in &found {
        all.extend(summary(connection, canvas)?);
    }
    with_nulls(&Value::Array(all))
        .map_err(|error| ReadError::unreadable(format!("the canvases of {project_id}"), error))
}

/// One canvas whole: its versions, oldest first, and the comments sent on it. One with no version isn't there.
pub fn get(connection: &Connection, canvas_id: &str) -> Result<CanvasDetail, ReadError> {
    let gone = || ReadError::not_found("canvas", canvas_id);
    let canvas = first(
        connection,
        "SELECT id, project_id, name, title, kind, group_name, archived_at FROM canvases WHERE id = ?1",
        [canvas_id],
        Canvas::read,
    )?
    .ok_or_else(gone)?;
    let summary = summary(connection, &canvas)?.ok_or_else(gone)?;
    let detail = json!({
        "summary": summary,
        "versions": versions(connection, canvas_id, "ORDER BY v.number")?,
        "comments": comments(connection, canvas_id)?,
    });
    with_nulls(&detail)
        .map_err(|error| ReadError::unreadable(format!("the canvas {canvas_id}"), error))
}

/// A project's artifacts whose own chat draws their first version (ADR-104), the latest begun first: each shows among them
/// from the moment it starts, until its first canvas. At work: mid-turn, as `turning` says of its task, a session starting,
/// or first words that no session has taken up yet.
pub fn drawing(
    connection: &Connection,
    project_id: &str,
    turning: &HashSet<String>,
) -> Result<Vec<ArtifactDrawing>, ReadError> {
    rows(
        connection,
        "SELECT k.id AS task_id, t.id AS thread_id, k.project_id, k.title, k.created_at AS started_at,
                (EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = t.id AND s.state = 'starting')
                  OR (NOT EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = t.id)
                    AND EXISTS (SELECT 1 FROM user_inputs i WHERE i.thread_id = t.id AND i.state = 'queued'))) AS starting
              FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
              WHERE k.project_id = ?1 AND k.artifact_chat = 1 AND k.artifact_canvas_id IS NULL
                AND k.state IN ('open', 'draft')
              ORDER BY k.created_at DESC, k.id DESC",
        [project_id],
        |row| {
            let task_id: String = row.get(0)?;
            let starting: bool = row.get(5)?;
            Ok(ArtifactDrawing {
                working: Some(starting || turning.contains(&task_id)),
                task_id,
                thread_id: row.get(1)?,
                project_id: row.get(2)?,
                title: row.get(3)?,
                started_at: row.get(4)?,
                extra: Default::default(),
            })
        },
    )
}

/// The bytes of a Markdown, Mermaid or SVG entry the window reads to draw, at most (`CANVAS_LIMITS.text`).
const TEXT_READ: f64 = (2 * 1024 * 1024) as f64;

/// A version of a canvas, as its files are found: by its manifest, and the file drawn first.
pub struct Drawn {
    manifest: String,
    entry: String,
    /// What a refusal names it by.
    named: String,
}

/// A version's manifest, as the artifact store keeps it (`CanvasManifest`).
#[derive(Deserialize)]
struct Manifest {
    #[serde(rename = "entry")]
    _entry: String,
    files: Vec<ManifestFile>,
}

#[derive(Deserialize)]
struct ManifestFile {
    path: String,
    sha256: String,
    size: f64,
    #[serde(rename = "type")]
    _type: String,
}

/// The version a client reads the text of.
pub fn drawn(connection: &Connection, canvas_id: &str, version: f64) -> Result<Drawn, ReadError> {
    first(
        connection,
        "SELECT id FROM canvases WHERE id = ?1",
        [canvas_id],
        |_| Ok(()),
    )?
    .ok_or_else(|| ReadError::not_found("canvas", canvas_id))?;
    let named = format!("{canvas_id}:{version}");
    let found = first(
        connection,
        "SELECT v.manifest, v.entry FROM canvas_versions v WHERE v.canvas_id = ?1 AND v.number = ?2",
        (canvas_id, version),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((manifest, entry)) = found else {
        return Err(ReadError::not_found("canvas_version", named));
    };
    Ok(Drawn {
        manifest,
        entry,
        named,
    })
}

/// The text of the file a version draws first (`text`), as its manifest has it: none kept, or one longer than the window
/// draws, isn't there.
pub fn text(drawn: Drawn, artifacts: &Artifacts) -> Result<CanvasText, ReadError> {
    let found = || {
        let manifest: Manifest =
            serde_json::from_value(parse(&artifacts.text(&drawn.manifest)?)).ok()?;
        let entry = manifest
            .files
            .into_iter()
            .find(|file| file.path == drawn.entry)
            .filter(|entry| entry.size <= TEXT_READ)?;
        Some(CanvasText {
            text: artifacts.text(&entry.sha256)?,
            path: entry.path,
            bytes: entry.size.into(),
            extra: Default::default(),
        })
    };
    found().ok_or_else(|| ReadError::not_found("canvas_text", drawn.named.as_str()))
}

/// A canvas as its list shows it, by its latest version; none for one with none.
fn summary(connection: &Connection, canvas: &Canvas) -> Result<Option<Value>, ReadError> {
    let latest = versions(connection, &canvas.id, "ORDER BY v.number DESC LIMIT 1")?.pop();
    let Some(latest) = latest else {
        return Ok(None);
    };
    let counts = first(
        connection,
        "SELECT (SELECT count(*) FROM canvas_versions WHERE canvas_id = ?1) AS versions,
                (SELECT version FROM canvas_seen WHERE canvas_id = ?1) AS seen,
                (SELECT count(*) FROM canvas_comments c WHERE c.canvas_id = ?1
                  AND coalesce((SELECT r.resolved FROM canvas_resolutions r WHERE r.comment_id = c.id ORDER BY r.sequence DESC LIMIT 1), 0) = 0) AS open",
        [&canvas.id],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?, row.get::<_, i64>(2)?)),
    )?;
    let (versions, seen, open) = counts.unwrap_or_default();
    Ok(Some(json!({
        "id": canvas.id,
        "projectId": canvas.project_id,
        "name": canvas.name,
        "group": canvas.group,
        "latest": latest,
        "versions": versions,
        "openComments": open,
        "archived": canvas.archived,
        "saved": saved(connection, &canvas.id)?,
        "chat": chat(connection, &canvas.id)?,
        "seen": seen,
    })))
}

/// A canvas's versions as their facts (`factsOf`), in an order.
pub fn versions(
    connection: &Connection,
    canvas_id: &str,
    order: &str,
) -> Result<Vec<Value>, ReadError> {
    let sql = format!(
        "SELECT v.canvas_id, v.number, v.base, v.manifest, v.entry, v.entry_sha256, v.kind, v.title, v.note, v.files, v.bytes, v.task_id, t.title AS task_title, coalesce(t.artifact_chat = 1 AND t.artifact_canvas_id = v.canvas_id, 0) AS own_chat, v.thread_id, v.created_at FROM canvas_versions v LEFT JOIN tasks t ON t.id = v.task_id
            WHERE v.canvas_id = ?1 {order}"
    );
    rows(connection, &sql, [canvas_id], |row| {
        let task_id: Option<String> = row.get(11)?;
        let title = row.get::<_, Option<String>>(12)?;
        let role = match (&task_id, row.get(13)?) {
            (None, _) => "coordinator",
            (Some(_), true) => "chat",
            (Some(_), false) => "lead",
        };
        Ok(json!({
            "number": row.get::<_, i64>(1)?,
            "base": row.get::<_, Option<i64>>(2)?,
            "title": row.get::<_, String>(7)?,
            "kind": row.get::<_, String>(6)?,
            "entry": row.get::<_, String>(4)?,
            "manifest": row.get::<_, String>(3)?,
            "entrySha256": row.get::<_, String>(5)?,
            "note": row.get::<_, Option<String>>(8)?,
            "files": row.get::<_, i64>(9)?,
            "bytes": row.get::<_, i64>(10)?,
            "by": { "role": role, "taskId": task_id, "taskTitle": title, "threadId": row.get::<_, String>(14)? },
            "at": row.get::<_, String>(15)?,
        }))
    })
}

/// The comments sent on a canvas, oldest first, each with what became of it last.
pub fn comments(connection: &Connection, canvas_id: &str) -> Result<Vec<Value>, ReadError> {
    let mut comments = rows(
        connection,
        "SELECT id, version, anchor, body, created_at FROM canvas_comments WHERE canvas_id = ?1 ORDER BY created_at, position",
        [canvas_id],
        |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "version": row.get::<_, i64>(1)?,
                "anchor": parse(&row.get::<_, String>(2)?),
                "body": row.get::<_, String>(3)?,
                "at": row.get::<_, String>(4)?,
            }))
        },
    )?;
    for comment in &mut comments {
        let last = first(
            connection,
            "SELECT resolved, by_version, note, created_at FROM canvas_resolutions WHERE comment_id = ?1 ORDER BY sequence DESC LIMIT 1",
            [comment["id"].as_str()],
            |row| {
                let (resolved, by, note): (bool, Option<i64>, Option<String>) =
                    (row.get(0)?, row.get(1)?, row.get(2)?);
                let at: String = row.get(3)?;
                Ok(resolved.then(|| json!({ "byVersion": by, "note": note, "at": at })))
            },
        )?;
        comment["resolved"] = json!(last.flatten());
    }
    Ok(comments)
}

/// Where a canvas is saved in a repository, and how far its last save got; none where it never was.
fn saved(connection: &Connection, canvas_id: &str) -> Result<Option<Value>, ReadError> {
    first(
        connection,
        "SELECT s.repository_id, b.display_name AS repository, s.path, s.how, s.follow, s.published, s.state, s.problem FROM canvas_saves s
        JOIN repository_bindings b ON b.id = s.repository_id WHERE s.canvas_id = ?1",
        [canvas_id],
        |row| {
            let (repository_id, how): (String, String) = (row.get(0)?, row.get(3)?);
            let last = parse(row.get::<_, Option<String>>(5)?.as_deref().unwrap_or("null"));
            let there = last["repositoryId"] == repository_id.as_str() && how == "pr";
            Ok(json!({
                "repositoryId": repository_id,
                "repository": row.get::<_, String>(1)?,
                "path": row.get::<_, String>(2)?,
                "how": how,
                "follow": row.get::<_, i64>(4)? != 0,
                "version": last["version"],
                "commit": last["commit"],
                "pullRequest": if there { last["pullRequest"].clone() } else { Value::Null },
                "state": row.get::<_, String>(6)?,
                "problem": row.get::<_, Option<String>>(7)?,
            }))
        },
    )
}

/// A canvas's own chat, open: where anyone who opens it talks to it (ADR-104).
fn chat(connection: &Connection, canvas_id: &str) -> Result<Option<Value>, ReadError> {
    first(
        connection,
        "SELECT k.id AS task_id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.artifact_chat = 1 AND k.artifact_canvas_id = ?1 AND k.state IN ('open', 'draft')
            ORDER BY k.created_at DESC LIMIT 1",
        [canvas_id],
        |row| Ok(json!({ "taskId": row.get::<_, String>(0)?, "threadId": row.get::<_, String>(1)? })),
    )
}
