//! Tasks' changes on their code hosts, of the `changes` area (packages/runtime/src/api/changes.ts).

use althar_wire::generated::StopListeningPayload;
use althar_wire::server::Answered;

use crate::commanded::Commanded;

/// `StopListening`.
pub async fn stop_listening(asked: Commanded<StopListeningPayload>) -> Answered<()> {
    let given = &asked.payload;
    let changes = &asked.services.changes;
    let stopped = changes.stop_listening(asked.cause(), &given.task_id, &given.url);
    stopped.await.map_err(asked.failed())
}
