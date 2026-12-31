//! Commands run exactly once (packages/persistence-sqlite/src/writes/commands.ts; docs/architecture/02): each in one
//! transaction with its receipt, kept per actor. The same command again by the same actor is answered from the first one's
//! receipt; its id with another command is refused; another actor's id reveals nothing. One that fails leaves no receipt
//! and no writes, so a retry evaluates it afresh.

use rusqlite::OptionalExtension;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::fields;
use crate::json::{Json, sha256_hex};
use crate::ledger::{Cause, WriteError, Writing};
use crate::set;

/// A command, ready to run (`CommandEnvelope`, `@althar/domain`).
#[derive(Clone, Debug, PartialEq)]
pub struct Envelope {
    /// Its id, the client's own, so a retry says the same.
    pub command_id: String,
    /// What it is, as `task.rename`.
    pub command_type: &'static str,
    /// Who makes it.
    pub actor_id: String,
    /// Whom they make it for, where another.
    pub on_behalf_of: Option<String>,
    /// The device it comes from.
    pub device_id: String,
    /// What it acts on.
    pub aggregate_id: Option<String>,
    /// What it says, digested so its id can't come again with something else.
    pub payload: Json,
}

impl Envelope {
    /// Who makes it, and it, as what it writes says.
    pub fn cause(&self) -> Cause {
        Cause {
            actor_id: self.actor_id.clone(),
            command_id: Some(self.command_id.clone()),
        }
    }
}

impl Envelope {
    /// The digest its receipt keeps of it (`payload_digest`).
    pub fn digest(&self) -> String {
        let said = fields! {
            "commandType" => self.command_type,
            "onBehalfOf" => self.on_behalf_of.clone(),
            "payload" => self.payload.clone(),
        };
        sha256_hex(&said.canonical())
    }
}

impl Writing<'_> {
    /// Runs a command once: `handle`, with what it gives kept in its receipt, or what its receipt has. `project_id` is the
    /// project it acts in, where its receipt says one.
    pub fn once<R, E>(
        &self,
        envelope: &Envelope,
        project_id: Option<&str>,
        handle: impl FnOnce() -> Result<R, E>,
    ) -> Result<R, E>
    where
        R: Serialize + DeserializeOwned,
        E: From<WriteError>,
    {
        let digest = envelope.digest();
        let doesnt_read = |error: serde_json::Error| WriteError::Receipt {
            command_type: envelope.command_type.to_owned(),
            reason: error.to_string(),
        };
        if let Some((command_type, payload_digest, result)) = self.receipt(envelope)? {
            if command_type != envelope.command_type || payload_digest != digest {
                return Err(E::from(WriteError::CommandIdReused {
                    command_id: envelope.command_id.clone(),
                }));
            }
            return Ok(serde_json::from_str(&result).map_err(doesnt_read)?);
        }
        let received_at = self.timestamp()?;
        let given = handle()?;
        // A struct's fields are written in the order they are declared: its command's in the TypeScript.
        let result = serde_json::to_string(&given).map_err(doesnt_read)?;
        self.insert(&set!("command_receipts";
            "actor_id" => envelope.actor_id.clone(),
            "command_id" => envelope.command_id.clone(),
            "on_behalf_of_actor_id" => envelope.on_behalf_of.clone(),
            "command_type" => envelope.command_type.to_owned(),
            "schema_version" => 1,
            "payload_digest" => digest,
            "device_id" => envelope.device_id.clone(),
            "project_id" => project_id.map(str::to_owned),
            "aggregate_id" => envelope.aggregate_id.clone(),
            "result" => result,
            "received_at" => received_at,
            "completed_at" => self.timestamp()?,
        ))?;
        Ok(given)
    }

    fn receipt(&self, envelope: &Envelope) -> Result<Option<(String, String, String)>, WriteError> {
        Ok(self
            .transaction
            .prepare_cached(
                "SELECT command_type, payload_digest, result FROM command_receipts WHERE actor_id = ?1 AND command_id = ?2",
            )?
            .query_row((&envelope.actor_id, &envelope.command_id), |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()?)
    }
}
