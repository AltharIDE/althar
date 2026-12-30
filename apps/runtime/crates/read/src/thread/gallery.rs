//! A thread's screenshots as they stand, made from its steps' reports (packages/runtime/src/workflow/runs/
//! evidenceGallery.ts), from the collection last kept and the reports since: the same one serves the window, the lead and
//! what is posted on a pull request.
//!
//! The TypeScript keeps the collection as it reads it, where it is behind; a read here writes nothing, and says it is
//! behind, for its caller to keep it once the reader is given back ([`keep`]).

use althar_record::json::Json;
use althar_record::{Writing, fields, sql};
use althar_rt_place::task_kinds::quick_in;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::GalleryUpdate;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::screenshots::{Of, Report, update};
use crate::items::handed::{evidence_of, kept_views_in};
use crate::json::{decoded, parse, text};

/// The collection as its reports make it.
pub struct Gallery {
    /// What it is made for, as it is kept by: whether its task is a change, and since when.
    scope: String,
    /// The last report it was made to, and the last of the lead's.
    pub revision: i64,
    handoff: i64,
    pub shots: Vec<Value>,
    /// What is kept of it stops short of its reports.
    pub behind: bool,
}

/// The collection as it was last kept.
#[derive(Default)]
struct Kept {
    scope: String,
    revision: i64,
    handoff: i64,
    shots: String,
}

pub fn gallery(connection: &Connection, thread_id: &str) -> Result<Gallery, ReadError> {
    let sql = format!(
        "SELECT {} AS quick,
        EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change') AS changed,
        (SELECT e.occurred_at FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id
          AND e.type = 'task.made_change' ORDER BY e.sequence DESC LIMIT 1) AS since
      FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ?1",
        quick_in("k")
    );
    let task: Option<(Option<i64>, i64, Option<String>)> =
        first(connection, &sql, [thread_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    let (quick, changed, since) = task.unwrap_or_default();
    let of = Of {
        change: quick != Some(1) || changed == 1,
        since,
    };
    let scope = json!({ "change": of.change, "since": of.since }).to_string();
    let checkpoint = first(
        connection,
        "SELECT scope, through_sequence AS revision, handoff, shots FROM evidence_galleries WHERE thread_id = ?1",
        [thread_id],
        |row| {
            Ok(Kept {
                scope: row.get(0)?,
                revision: row.get(1)?,
                handoff: row.get(2)?,
                shots: row.get(3)?,
            })
        },
    )?;
    let was_kept = checkpoint.is_some();
    let existing = checkpoint.filter(|kept| kept.scope == scope);
    let is_new = existing.is_none();
    let kept = existing.unwrap_or_default();
    let mut shots = match parse(&kept.shots) {
        Value::Array(shots) => shots,
        _ => Vec::new(),
    };
    let (mut revision, mut handoff) = (kept.revision, kept.handoff);
    let reports: Vec<(String, i64, String, String)> = rows(
        connection,
        "SELECT id, sequence, created_at, content FROM thread_items
      WHERE thread_id = ?1 AND kind = 'step_result' AND undone_at IS NULL AND sequence > ?2 ORDER BY sequence",
        (thread_id, revision),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    for (id, sequence, created_at, content) in &reports {
        let content = parse(content);
        if ["implement", "settle"].contains(&text(&content, "step")) {
            handoff = *sequence;
            let edit = content.get("gallery");
            let reads = decoded::<GalleryUpdate>(edit).is_some();
            let report = Report {
                id: id.clone(),
                sequence: *sequence,
                created_at: created_at.clone(),
                evidence: evidence_of(content.get("evidence")),
                kept_views: kept_views_in(content.get("keptViews")).unwrap_or_default(),
                gallery: edit.filter(|_| reads).cloned().unwrap_or_default(),
            };
            shots = update(shots, &report, &of);
        }
        revision = *sequence;
    }
    // Behind where it has reports since, or was kept for another scope. With none kept and no report, there is nothing to
    // keep: what it would keep reads as none kept does.
    let behind = if is_new {
        was_kept || !reports.is_empty()
    } else {
        revision != kept.revision
    };
    Ok(Gallery {
        scope,
        revision,
        handoff,
        shots,
        behind,
    })
}

impl Gallery {
    /// As a screen has it: each screenshot, and whether it is from before the lead's last report.
    pub fn shown(&self) -> Value {
        let shots = self.shots.iter().map(|shot| {
            let mut shot = shot.clone();
            shot["earlier"] = self.is_earlier(&shot).into();
            shot
        });
        json!({ "revision": self.revision, "shots": shots.collect::<Vec<_>>() })
    }

    /// As its lead reads it, before editing it: the same, in JSON.
    pub fn said(&self) -> String {
        let shots = self.kept().into_iter().zip(&self.shots);
        let shots = shots.map(|(mut kept, shot)| {
            kept.set_before("earlier", self.is_earlier(shot), &[]);
            kept
        });
        let shots = Json::List(shots.collect());
        fields! { "revision" => self.revision, "shots" => shots }.text()
    }

    /// Whether a screenshot is from before the lead's last report.
    fn is_earlier(&self, shot: &Value) -> bool {
        let sequence = shot.get("sequence").and_then(Value::as_i64);
        sequence.unwrap_or(self.handoff) < self.handoff
    }

    /// Its screenshots as they are kept.
    fn kept(&self) -> Vec<Json> {
        const SHOT: [&str; 7] = [
            "key",
            "id",
            "caption",
            "picture",
            "sequence",
            "reportedAt",
            "needsRefresh",
        ];
        const PICTURE: [&str; 7] = [
            "digest",
            "mediaType",
            "bytes",
            "width",
            "height",
            "name",
            "unkept",
        ];
        let shots = self.shots.iter().map(|shot| {
            let mut kept = in_order(shot, &SHOT);
            if let (Some(place), Some(picture)) = (kept.get_mut("picture"), shot.get("picture")) {
                *place = in_order(picture, &PICTURE);
            }
            kept
        });
        shots.collect()
    }
}

/// An object with its fields in the order the TypeScript writes them.
fn in_order(value: &Value, order: &[&str]) -> Json {
    let Some(fields) = value.as_object() else {
        return Json::from(value.clone());
    };
    let place = |key: &str| (order.iter().position(|one| *one == key)).unwrap_or(order.len());
    let mut fields: Vec<(String, Json)> = (fields.iter())
        .map(|(key, value)| (key.clone(), Json::from(value.clone())))
        .collect();
    fields.sort_by_key(|(key, _)| place(key));
    Json::Fields(fields)
}

/// Keeps a thread's collection as it stands now, where what is kept is behind, and gives it.
pub fn keep(writing: &Writing<'_>, thread_id: &str) -> Result<Gallery, ActError> {
    let now = writing.read(|connection| gallery(connection, thread_id).map_err(ActError::from))?;
    if !now.behind {
        return Ok(now);
    }
    writing.run(
        sql!(
            "INSERT INTO evidence_galleries (thread_id, scope, through_sequence, handoff, shots) VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT (thread_id) DO UPDATE SET scope = excluded.scope, through_sequence = excluded.through_sequence, handoff = excluded.handoff, shots = excluded.shots"
        ),
        (
            thread_id,
            &now.scope,
            now.revision,
            now.handoff,
            Json::List(now.kept()).text(),
        ),
    )?;
    Ok(now)
}
