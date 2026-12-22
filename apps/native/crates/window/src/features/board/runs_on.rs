//! The worker a card's task runs on, by its name (the renderer's `shared/computers/useWorkers.ts`, `runsOnOf`).

use althar_contract::{WorkspaceWorker, WorkspaceWorkers};

use super::cards::RunsOn;
use crate::features::project::worker_placement::worker_name_of;

/// A worker as the window names it: as the person added it, where they did; else by its system and the end of its id.
fn worker_name(worker: &WorkspaceWorker) -> String {
    worker.name.clone().unwrap_or_else(|| {
        worker_name_of(
            &worker.worker_id,
            worker.capacity.as_ref().map(|capacity| capacity.platform),
        )
    })
}

/// The worker a task runs on, as its card says it; none where the workspace's workers aren't read, or no longer have it
/// (`runsOnOf`).
pub fn runs_on_of(workers: Option<&WorkspaceWorkers>, worker_id: &str) -> Option<RunsOn> {
    let worker = (workers?.workers.iter()).find(|one| one.worker_id == worker_id)?;
    Some(RunsOn {
        name: worker_name(worker),
        offline: !worker.connected,
    })
}
