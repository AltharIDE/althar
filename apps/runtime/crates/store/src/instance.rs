//! Which workspace this is, and who acts in it (packages/runtime/src/store/instance/instance.ts): each found as the
//! runtime starts, or made, as all are on a new person's first start.

use althar_domain::kinds;
use althar_record::{Writing, set};
use rusqlite::Connection;

use crate::launch::LaunchError;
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
    /// The workspace the record holds. `NotFound` where no runtime ever started on it.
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

    /// The workspace the record holds, with whatever of it isn't there yet made: its device, as this computer is called
    /// (`device_name`), the person, the workspace itself, Althar and the coordinator, in the order the TypeScript makes them.
    pub(crate) fn found_or_made(
        writing: &Writing<'_>,
        device_name: &str,
    ) -> Result<Self, LaunchError> {
        let kept: Option<(String, String, String)> = read(writing, |connection| {
            first(
                connection,
                "SELECT id, device_id, person_id FROM runtime_workspaces WHERE singleton = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })?;
        let (workspace_id, device_id, person_id) = match kept {
            Some(kept) => kept,
            None => {
                let device_id = device(writing, device_name)?;
                let person_id = actor(writing, "person", "You", None)?;
                let id = writing.id::<kinds::Workspace>()?;
                writing.insert(&set!("runtime_workspaces";
                    "singleton" => 1_i64,
                    "id" => id.clone(),
                    "device_id" => device_id.clone(),
                    "person_id" => person_id.clone(),
                    "created_at" => writing.timestamp()?,
                ))?;
                (id, device_id, person_id)
            }
        };
        Ok(Self {
            workspace_id,
            device_id,
            person_id,
            system_id: actor(writing, "system", "Althar", None)?,
            coordinator_id: actor(writing, "agent", "Coordinator", Some("coordinator"))?,
        })
    }
}

fn read<T>(
    writing: &Writing<'_>,
    body: impl FnOnce(&Connection) -> Result<T, ReadError>,
) -> Result<T, LaunchError> {
    writing.read(|connection| Ok(body(connection)?))
}

/// The device of a record with no workspace yet: the one an earlier Althar started on, else the first it knew, else a new one.
fn device(writing: &Writing<'_>, name: &str) -> Result<String, LaunchError> {
    let known = read(writing, |connection| {
        first(
            connection,
            "SELECT d.id FROM devices d
             ORDER BY EXISTS (SELECT 1 FROM runtime_instances r WHERE r.device_id = d.id) DESC, d.created_at, d.id LIMIT 1",
            [],
            |row| row.get(0),
        )
    })?;
    if let Some(known) = known {
        return Ok(known);
    }
    let id = writing.id::<kinds::Device>()?;
    writing.insert(&set!("devices";
        "id" => id.clone(),
        "name" => name.to_owned(),
        "created_at" => writing.timestamp()?,
    ))?;
    Ok(id)
}

/// One person and one Althar per profile; an agent by its agent's id. The coordinator's is its role: it runs on whichever
/// agent is chosen, and each of its sessions records which.
fn actor(
    writing: &Writing<'_>,
    kind: &str,
    name: &str,
    agent_id: Option<&str>,
) -> Result<String, LaunchError> {
    let known = read(writing, |connection| {
        first(
            connection,
            "SELECT id FROM actors WHERE kind = ?1 AND agent_id IS ?2 ORDER BY created_at, id LIMIT 1",
            (kind, agent_id),
            |row| row.get(0),
        )
    })?;
    if let Some(known) = known {
        return Ok(known);
    }
    let id = writing.id::<kinds::Actor>()?;
    writing.insert(&set!("actors";
        "id" => id.clone(),
        "kind" => kind.to_owned(),
        "display_name" => name.to_owned(),
        "agent_id" => agent_id.map(str::to_owned),
        "created_at" => writing.timestamp()?,
    ))?;
    Ok(id)
}
