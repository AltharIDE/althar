//! The `workers` area (packages/runtime/src/api/workers.ts): the workspace's workers as its windows list them, and as the person
//! adds, changes and removes them. What manages them says in its own words why it wouldn't.

use althar_kit::errors::{ErrorCode as Code, Gone, WorkerRefusedWhy};
use althar_record::rusqlite::Connection;
use althar_rt_place::settings::say;
use althar_rt_store::artifacts::handed::decoded;
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError};
use althar_rt_workers::enrolled::WorkersHere;
use althar_rt_workflow::places;
use althar_wire::generated::{
    AddWorkerPayload, CancelWorkerUpdatePayload, CreateWorkerCodePayload, CreateWorkerCodeSuccess,
    ListProjectWorkersPayload, ProjectWorker, RemoveWorkerPayload, SetWorkerAgentsAtOncePayload,
    SetWorkerProjectsPayload, UpdateWorkerPayload, WorkerGrant, WorkspaceWorkers,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::{Answered, Failure};

use crate::commanded::{Commanded, act};
use crate::errors::{coded_with, is_gone, read_failed};
use crate::{Asked, Services, lane};

/// Refused by what manages the workspace's workers, in its words: why, and the reason a client released before codes knows it by.
fn refused(why: WorkerRefusedWhy, reason: &'static str) -> impl Fn(String) -> Failure {
    move |said| coded_with(reason, &Code::WorkerRefused { why }, Some(said)).into()
}

/// `ListProjectWorkers`.
pub async fn list_project_workers(
    (services, caller, payload): Asked<ListProjectWorkersPayload>,
) -> Answered<Vec<ProjectWorker>> {
    let listed = services
        .worker_lists
        .of_project(lane(&caller), &payload.project_id);
    listed.await.map_err(read_failed("ListProjectWorkers"))
}

/// `GetWorkers`.
pub async fn get_workers((services, caller, _): Asked<NoPayload>) -> Answered<WorkspaceWorkers> {
    let listed = services.worker_lists.workers(lane(&caller)).await;
    listed.map_err(read_failed("GetWorkers"))
}

/// `RemoveWorker`.
pub async fn remove_worker(asked: Commanded<RemoveWorkerPayload>) -> Answered<()> {
    let revoked = asked
        .services
        .workers
        .revoke(&asked.payload.worker_id)
        .await;
    revoked.map_err(refused(WorkerRefusedWhy::NotRemoved, "WorkerNotRemoved"))
}

/// `UpdateWorker`: it is brought to the workspace's own release, between its runs or anyway.
pub async fn update_worker(asked: Commanded<UpdateWorkerPayload>) -> Answered<()> {
    let UpdateWorkerPayload {
        worker_id, anyway, ..
    } = &asked.payload;
    let updated = (asked.services.workers).update(worker_id, *anyway == Some(true));
    updated
        .await
        .map_err(refused(WorkerRefusedWhy::NotUpdated, "WorkerNotUpdated"))
}

/// `CancelWorkerUpdate`.
pub async fn cancel_worker_update(asked: Commanded<CancelWorkerUpdatePayload>) -> Answered<()> {
    let taken_back = (asked.services.workers).cancel_update(&asked.payload.worker_id);
    taken_back.map_err(refused(WorkerRefusedWhy::NotUpdated, "WorkerNotUpdated"))
}

/// `AddWorker`.
pub async fn add_worker(asked: Commanded<AddWorkerPayload>) -> Answered<WorkerGrant> {
    let AddWorkerPayload {
        public_key,
        name,
        ssh,
        ..
    } = &asked.payload;
    let trim = althar_kit::js::trim;
    let ssh = ssh.as_deref().map(trim).filter(|ssh| !ssh.is_empty());
    let added = (asked.services.workers).add(decoded(public_key), trim(name), ssh);
    let grant = added
        .await
        .map_err(refused(WorkerRefusedWhy::NotAdded, "WorkerNotAdded"))?;
    Ok(WorkerGrant {
        addresses: grant.addresses,
        authority: grant.authority,
        certificate: grant.certificate,
        port: grant.port.into(),
        relays: grant.relays,
        server_name: grant.server_name,
        worker_id: grant.worker_id,
        workspace_id: grant.workspace_id,
        extra: Default::default(),
    })
}

/// `CreateWorkerCode`.
pub async fn create_worker_code(
    (services, _, payload): Asked<CreateWorkerCodePayload>,
) -> Answered<CreateWorkerCodeSuccess> {
    let made = services.workers.code(&payload.name).await;
    let made = made.map_err(refused(WorkerRefusedWhy::NotAdded, "WorkerNotAdded"))?;
    Ok(CreateWorkerCodeSuccess {
        code: made.code,
        expires_at: (made.expires_at as f64).into(),
        id: Some(made.id),
        extra: Default::default(),
    })
}

/// Whether the workspace enrolled a worker, asked off the threads that answer, as its ledger is on the disk.
async fn is_enrolled(services: &Services, worker_id: &str) -> Result<bool, ReadError> {
    let (workers, worker_id) = (services.workers.clone(), worker_id.to_owned());
    let asked = services.queries.read(Lane::Interactive, move |_, _| {
        let enrolled = workers.enrolled().unwrap_or_default();
        Ok(enrolled.iter().any(|one| one.worker_id == worker_id))
    });
    asked.await
}

/// `SetWorkerAgentsAtOnce`: it takes effect at once, so what waits there starts if there is room.
pub async fn set_worker_agents_at_once(
    asked: Commanded<SetWorkerAgentsAtOncePayload>,
) -> Answered<()> {
    let enrolled = is_enrolled(&asked.services, &asked.payload.worker_id).await;
    if !enrolled.map_err(read_failed("SetWorkerAgentsAtOnce"))? {
        return Err(is_gone(Gone::Worker));
    }
    act(asked, |writing, asked| {
        let SetWorkerAgentsAtOncePayload {
            worker_id, count, ..
        } = &asked.payload;
        places::set_worker_at_once(writing, worker_id, *count)?;
        say(writing, "workerAgentsAtOnce")?;
        let busy = asked.services.busy.clone();
        writing.once_kept(move || busy.says_again());
        Ok(())
    })
    .await
}

fn known(connection: &Connection, projects: &[String]) -> Result<usize, ReadError> {
    let asked = serde_json::Value::from(projects.to_vec()).to_string();
    let known = "SELECT id FROM projects WHERE id IN (SELECT value FROM json_each(?1))";
    Ok(rows(connection, known, [asked], |_| Ok(()))?.len())
}

/// `SetWorkerProjects`.
pub async fn set_worker_projects(asked: Commanded<SetWorkerProjectsPayload>) -> Answered<()> {
    let mut wanted: Vec<String> = Vec::new();
    for id in &asked.payload.project_ids {
        if !wanted.contains(id) {
            wanted.push(id.clone());
        }
    }
    let named = wanted.clone();
    let read = asked
        .services
        .queries
        .read(Lane::Interactive, move |connection, _| {
            known(connection, &named)
        });
    if read.await.map_err(read_failed("SetWorkerProjects"))? != wanted.len() {
        return Err(is_gone(Gone::ProjectHere));
    }
    let assigned = (asked.services.workers).assign(&asked.payload.worker_id, wanted);
    assigned
        .await
        .map_err(refused(WorkerRefusedWhy::NotChanged, "WorkerNotChanged"))
}
