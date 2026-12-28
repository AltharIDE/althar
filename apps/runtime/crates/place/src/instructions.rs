//! The person's instructions (packages/runtime/src/policy/instructions.ts): standing guidance in their own words, a set
//! for every project and one for each project, said whole as a command. Empty takes a set away, its row kept.

use althar_domain::AggregateType;
use althar_kit::errors::{ErrorCode, InstructionsRefusedWhy};
use althar_kit::js;
use althar_record::{Envelope, Fact, Writing, fields, sql};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

/// The most a set may say (`INSTRUCTIONS_LENGTH`), as JavaScript counts it: as long as a brief holds.
const MOST: usize = 4_000;

/// Their words as they are kept (`instructionsSaid`): lines as they wrote them, without space at either end.
pub fn said(body: &str) -> String {
    let lines = body.replace("\r\n", "\n").replace('\r', "\n");
    js::trim(&lines).to_owned()
}

/// Refuses words longer than a brief holds: the window stops there, so only a client of its own gets this far.
pub fn fits(body: &str) -> Result<(), ActError> {
    if js::length(&said(body)) > MOST {
        return Err(ErrorCode::InstructionsRefused {
            why: InstructionsRefusedWhy::Long,
            most: Some(MOST as i64),
        }
        .into());
    }
    Ok(())
}

/// Says the person's instructions for every project, or for one: the same words change nothing.
pub fn set(
    writing: &Writing<'_>,
    envelope: &Envelope,
    project_id: Option<&str>,
    body: &str,
) -> Result<(), ActError> {
    let (scope, id) = match project_id {
        None => ("everywhere", ""),
        Some(project) => ("project", project),
    };
    let body = said(body);
    writing.once(envelope, project_id, || {
        let kept: Option<(String, i64)> = writing.read::<_, ActError>(|connection| {
            Ok(first(
                connection,
                "SELECT body, revision FROM instructions WHERE scope = ?1 AND scope_id = ?2",
                (scope, id),
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })?;
        let (before, revision) = kept.unwrap_or_default();
        if before == body {
            return Ok(());
        }
        let revision = revision + 1;
        writing.run(
            sql!(
                "INSERT INTO instructions (scope, scope_id, body, changed_by_actor_id, changed_at, revision)
          VALUES (?1, ?2, ?3, ?4, ?5, ?6)
          ON CONFLICT (scope, scope_id) DO UPDATE SET body = excluded.body, changed_by_actor_id = excluded.changed_by_actor_id,
          changed_at = excluded.changed_at, revision = excluded.revision"
            ),
            (scope, id, &body, &envelope.actor_id, writing.timestamp()?, revision),
        )?;
        let aggregate_id = match project_id {
            None => format!("instructions:{scope}"),
            Some(id) => format!("instructions:{scope}:{id}"),
        };
        // A setting of the person's, as the window reads it again: what it said stays on the record.
        writing.record(&Fact {
            project_id,
            aggregate_type: AggregateType::Setting,
            aggregate_id: &aggregate_id,
            revision,
            kind: "instructions.changed",
            payload: fields! { "scope" => scope, "body" => body },
            actor_id: &envelope.actor_id,
            command_id: Some(&envelope.command_id),
        })?;
        Ok(())
    })
}
