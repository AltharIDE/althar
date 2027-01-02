//! Facts recorded and changes said (`Ledger.record`, `Ledger.notify`): each on the client feed in the transaction that
//! makes it, with what it is of, a task and a thread, kept beside it (0112), its place in its log taken by the store's own
//! trigger (0123), and who caused it (0124).

use althar_domain::{AggregateType, kinds};

use crate::json::Json;
use crate::ledger::{Cause, WriteError, Writing};
use crate::set;

/// A fact to add to the operational record, which also tells clients the aggregate changed.
#[derive(Clone, Debug)]
pub struct Fact<'a> {
    /// The project it belongs to; none only for one about the workspace or a device.
    pub project_id: Option<&'a str>,
    /// What changed.
    pub aggregate_type: AggregateType,
    /// Which.
    pub aggregate_id: &'a str,
    /// Its revision since.
    pub revision: i64,
    /// What happened, as `task.renamed`.
    pub kind: &'static str,
    /// What it says of it, its fields in the TypeScript's order.
    pub payload: Json,
    /// Who made it.
    pub actor_id: &'a str,
    /// The command it was made by.
    pub command_id: Option<&'a str>,
}

/// A change to put on the client feed.
#[derive(Clone, Copy, Debug)]
pub struct Change<'a> {
    /// The project whose log it is on; none for the workspace's own.
    pub project_id: Option<&'a str>,
    /// What changed.
    pub aggregate_type: AggregateType,
    /// Which.
    pub aggregate_id: &'a str,
    /// Its revision since.
    pub revision: i64,
}

impl Writing<'_> {
    /// Adds a fact to the record, and its change to the feed. It names who made it; and its command, or the one being
    /// answered where the same actor answers it.
    pub fn record(&self, fact: &Fact<'_>) -> Result<(), WriteError> {
        let id = self.id::<kinds::RecordEvent>()?;
        let occurred_at = self.timestamp()?;
        self.insert(&set!("record_events";
            "id" => id,
            "project_id" => fact.project_id.map(str::to_owned),
            "aggregate_type" => fact.aggregate_type.as_str().to_owned(),
            "aggregate_id" => fact.aggregate_id.to_owned(),
            "aggregate_revision" => fact.revision,
            "type" => fact.kind.to_owned(),
            "schema_version" => 1,
            "payload" => fact.payload.text(),
            "actor_id" => fact.actor_id.to_owned(),
            "command_id" => fact.command_id.map(str::to_owned),
            "occurred_at" => occurred_at.clone(),
        ))?;
        let answering = (self.cause.as_ref())
            .filter(|cause| cause.actor_id == fact.actor_id)
            .and_then(|cause| cause.command_id.as_deref());
        let cause = Cause {
            actor_id: fact.actor_id.to_owned(),
            command_id: fact.command_id.or(answering).map(str::to_owned),
        };
        let change = Change {
            project_id: fact.project_id,
            aggregate_type: fact.aggregate_type,
            aggregate_id: fact.aggregate_id,
            revision: fact.revision,
        };
        self.feed(&change, &occurred_at, Some(&cause))?;
        Ok(())
    }

    /// Tells clients an aggregate changed without adding a fact to the record, for a change nobody would look up. Its
    /// cursor: what an object made of it is made at, at least.
    pub fn notify(&self, change: &Change<'_>) -> Result<i64, WriteError> {
        let at = self.timestamp()?;
        self.feed(change, &at, self.cause.as_ref())
    }

    /// Says a change caused by `cause` rather than by what this transaction answers, as one worked out later from what a
    /// command changed is.
    pub fn notify_as(&self, change: &Change<'_>, cause: Option<&Cause>) -> Result<i64, WriteError> {
        let at = self.timestamp()?;
        self.feed(change, &at, cause)
    }

    fn feed(
        &self,
        change: &Change<'_>,
        changed_at: &str,
        cause: Option<&Cause>,
    ) -> Result<i64, WriteError> {
        let cursor: i64 = self
            .transaction
            .prepare_cached(
                "INSERT INTO change_log (project_id, aggregate_type, aggregate_id, aggregate_revision, changed_at, checkpoint)
                 VALUES (?1, ?2, ?3, ?4, ?5, lower(hex(randomblob(16)))) RETURNING cursor",
            )?
            .query_row(
                (
                    change.project_id,
                    change.aggregate_type.as_str(),
                    change.aggregate_id,
                    change.revision,
                    changed_at,
                ),
                |row| row.get(0),
            )?;
        self.transaction
            .prepare_cached(include_str!("../sql/keepWhatChangeIsOf.sql"))?
            .execute([cursor])?;
        // Who made it and why, where anyone did: Althar's own work, as an agent's message streams, writes nothing more.
        if let Some(cause) = cause {
            self.transaction
                .prepare_cached(
                    "INSERT INTO change_log_causes (cursor, actor_id, command_id) VALUES (?1, ?2, ?3)",
                )?
                .execute((cursor, &cause.actor_id, &cause.command_id))?;
        }
        self.fed.set(true);
        Ok(cursor)
    }
}
