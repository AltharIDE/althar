//! Tasks' changes on their code hosts, of the `changes` area (packages/runtime/src/api/changes.ts).

use althar_wire::generated::{RefreshTaskPayload, StopListeningPayload};
use althar_wire::server::Answered;

use crate::commanded::Commanded;

/// `RefreshTask`.
pub async fn refresh_task(asked: Commanded<RefreshTaskPayload>) -> Answered<()> {
    asked.services.changes.refresh(&asked.payload.task_id);
    Ok(())
}

/// `StopListening`.
pub async fn stop_listening(asked: Commanded<StopListeningPayload>) -> Answered<()> {
    let given = &asked.payload;
    let changes = &asked.services.changes;
    let stopped = changes.stop_listening(asked.cause(), &given.task_id, &given.url);
    stopped.await.map_err(asked.failed())
}
