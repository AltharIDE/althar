//! What the merge line notes: what each of its steps has done, how a branch stands, and the person's presses, kept as
//! observations so a restart keeps them (`note`, `notes`, `inFlight`, `sentBackAt`, packages/runtime/src/coordinator/
//! mergeLine.ts).

use althar_domain::kinds;
use althar_kit::js::date_parse;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use serde_json::Value;

use crate::errands::seen_in;

/// A note as kept: what it said, and when.
#[derive(Clone, Debug)]
pub struct Note {
    pub row: i64,
    pub at: String,
    kind: String,
    said: Value,
}

impl Note {
    pub fn text(&self, field: &str) -> Option<&str> {
        self.said.get(field).and_then(Value::as_str)
    }

    pub fn is(&self, field: &str) -> bool {
        self.said.get(field) == Some(&Value::Bool(true))
    }

    pub fn number(&self, field: &str) -> Option<f64> {
        self.said.get(field).and_then(Value::as_f64)
    }

    pub fn texts(&self, field: &str) -> Vec<&str> {
        let all = self.said.get(field).and_then(Value::as_array);
        all.into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }

    /// How long ago it was noted, in milliseconds; none where that can't be told.
    pub fn age(&self, now: i64) -> Option<i64> {
        date_parse(&self.at).map(|at| now - at)
    }

    /// Whether it was noted within so many milliseconds.
    pub fn is_within(&self, now: i64, millis: i64) -> bool {
        self.age(now).is_some_and(|age| age < millis)
    }
}

/// All that was noted of one thing, in order.
#[derive(Clone, Debug, Default)]
pub struct Notes(Vec<Note>);

impl Notes {
    pub fn of(connection: &Connection, subject: &str) -> Result<Self, ReadError> {
        let noted = rows(
            connection,
            "SELECT rowid, observed_at, kind, payload FROM observations
                WHERE subject_type = 'merge_line' AND subject_id = ?1 ORDER BY rowid",
            [subject],
            |row| {
                Ok(Note {
                    row: row.get(0)?,
                    at: row.get(1)?,
                    kind: row.get(2)?,
                    said: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or_default(),
                })
            },
        );
        noted.map(Self)
    }

    pub fn all<'a>(&'a self, kind: &'a str) -> impl DoubleEndedIterator<Item = &'a Note> {
        self.0.iter().filter(move |note| note.kind == kind)
    }

    pub fn last(&self, kind: &str) -> Option<&Note> {
        self.0.iter().rev().find(|note| note.kind == kind)
    }

    /// The step's merge in flight: Althar asked for it, and nothing since said it was refused, sent back or ended.
    pub fn in_flight(&self) -> Option<&Note> {
        let merging = self.last("merging")?;
        let ended = ["refused", "queue_rejected", "flight_settled"];
        let since = |kind: &&str| self.last(kind).is_some_and(|note| note.row > merging.row);
        (!ended.iter().any(since)).then_some(merging)
    }

    /// Whether the host's queue sent the step back at this head since the person last put it back in: such a step waits for
    /// their word, and their fresh word takes it again.
    pub fn sent_back_at(&self, head: Option<&str>) -> bool {
        let readmitted = self.last("queue_readmitted").map_or(0, |note| note.row);
        self.all("queue_rejected")
            .any(|note| note.text("head") == head && note.row > readmitted)
    }

    /// Whether it stepped out of line, its checks failed or its merge conflicting: it holds no slot until that changes.
    pub fn is_out(&self) -> bool {
        self.last("standing").and_then(|note| note.text("state")) == Some("out")
    }
}

/// Notes something once, by its id; whether it was new.
pub fn note(
    writing: &Writing<'_>,
    (project_id, subject): (&str, &str),
    kind: &'static str,
    id: &str,
    mut said: Json,
) -> Result<bool, ActError> {
    let before: Option<i64> = seen_in(writing, |connection| {
        first(
            connection,
            "SELECT 1 FROM observations WHERE subject_type = 'merge_line' AND subject_id = ?1 AND kind = ?2
                AND json_extract(payload, '$.id') = ?3 LIMIT 1",
            [subject, kind, id],
            |row| row.get(0),
        )
    })?;
    if before.is_some() {
        return Ok(false);
    }
    said.set_before("id", id, &[]);
    writing.insert(&set!("observations";
        "id" => writing.id::<kinds::Observation>()?,
        "project_id" => project_id.to_owned(),
        "subject_type" => "merge_line".to_owned(),
        "subject_id" => subject.to_owned(),
        "kind" => kind.to_owned(),
        "payload" => said.text(),
        "source" => "althar".to_owned(),
        "observed_at" => writing.timestamp()?,
    ))?;
    Ok(true)
}
