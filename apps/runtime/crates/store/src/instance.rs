//! Which workspace this is, and who acts in it (packages/runtime/src/store/instance/instance.ts). The TypeScript finds
//! or makes each as it starts; this runtime only reads the record so far, so it finds them, and won't serve a profile
//! the TypeScript never opened.

use rusqlite::Connection;

use crate::reads::{ReadError, first};

/// The workspace, its device and its actors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    /// The durable profile workspace: the same on every launch.
    pub workspace_id: String,
    pub device_id: String,
    /// The person using this profile.
    pub person_id: String,
    /// Althar itself: the actor of what the rules decide and the runtime observes.
    pub system_id: String,
    /// The coordinator: the actor of the tasks it drafts and the messages it passes on.
    pub coordinator_id: String,
}

impl Instance {
    /// The workspace the record holds. `NotFound` where the profile was never opened by a runtime that makes one.
    pub fn read(connection: &Connection) -> Result<Self, ReadError> {
        let missing = |kind| ReadError::not_found(kind, "singleton");
        let (workspace_id, device_id, person_id) = first(
            connection,
            "SELECT id, device_id, person_id FROM runtime_workspaces WHERE singleton = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?
        .ok_or_else(|| missing("workspace"))?;
        let actor = |kind: &str, agent_id: Option<&str>| {
            first(
                connection,
                "SELECT id FROM actors WHERE kind = ?1 AND agent_id IS ?2 ORDER BY created_at, id LIMIT 1",
                (kind, agent_id),
                |row| row.get::<_, String>(0),
            )?
            .ok_or_else(|| missing("actor"))
        };
        Ok(Self {
            workspace_id,
            device_id,
            person_id,
            system_id: actor("system", None)?,
            coordinator_id: actor("agent", Some("coordinator"))?,
        })
    }
}
