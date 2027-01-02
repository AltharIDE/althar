//! The `workers` area (packages/runtime/src/api/workers.ts): the workspace's workers as its windows list them, and as the person
//! adds, changes and removes them. What manages them says in its own words why it wouldn't.

use althar_kit::errors::{ErrorCode as Code, Gone, WorkerRefusedWhy};
use althar_protocol::server::Caller;
use althar_record::rusqlite::Connection;
use althar_rt_place::settings::say;
use althar_rt_place::workers::opening::worker_of;
use althar_rt_place::workers::snapshots::{NotMade, Owner};
use althar_rt_reach::encoded::hex;
use althar_rt_store::artifacts::handed::decoded;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Lane, ReadError};
use althar_rt_workers::enrolled::WorkersHere;
use althar_rt_workers::execution::At;
use althar_rt_workers::folder::copy::home_copy_file;
use althar_rt_workflow::places;
use althar_wire::generated::{
    AddWorkerPayload, CancelWorkerUpdatePayload, ClientIdentity, CreateWorkerCodePayload,
    CreateWorkerCodeSuccess, ListProjectWorkersPayload, PrepareWorkerSnapshotPayload,
    ProjectWorker, ReadWorkerFilePayload, ReadWorkerSnapshotChunkPayload,
    ReleaseWorkerSnapshotPayload, RemoveWorkerPayload, SetWorkerAgentsAtOncePayload,
    SetWorkerProjectsPayload, UpdateWorkerPayload, WorkerFile, WorkerGrant, WorkerSnapshot,
    WorkerSnapshotChunk, WorkerSnapshotRepository, WorkerSnapshotSource, WorkspaceWorkers,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::{Answered, Failure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::commanded::{Commanded, act};
use crate::errors::{coded, coded_with, is_gone, read_failed};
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

/// `ReadWorkerFile`: a file of a task on a worker, from its folder there while anything of the task has it open; else from the copy here,
/// which is all of its work then.
pub async fn read_worker_file(
    (services, caller, payload): Asked<ReadWorkerFilePayload>,
) -> Answered<WorkerFile> {
    let failed = read_failed("ReadWorkerFile");
    let ReadWorkerFilePayload {
        project_id,
        task_id,
        folder_id,
        relative_path,
        ..
    } = payload;
    let device_id = services.queries.reading.instance.device_id.clone();
    let of = project_id.clone();
    let found = services.queries.read(lane(&caller), move |connection, _| {
        let site: Option<String> = first(
            connection,
            "SELECT path FROM folders
            WHERE task_id = ?1 AND project_id = ?2 AND device_id = ?3
              AND access = 'write' AND state = 'ready'
              AND (?4 IS NULL OR id = ?4)
            ORDER BY created_at, rowid LIMIT 1",
            (&task_id, &of, &device_id, &folder_id),
            |row| row.get(0),
        )?;
        Ok(site.zip(worker_of(connection, &task_id)?))
    });
    let Some((worktree, worker_id)) = found.await.map_err(failed)? else {
        return Err(is_gone(Gone::WorkerFile));
    };
    let at = At {
        worker_id: &worker_id,
        project_id: &project_id,
        worktree: &worktree,
    };
    let (sha256, bytes) = if services.workers.holds_open(at) {
        let read = services.workers.reads_file(at, &relative_path).await;
        let read =
            read.map_err(|error| refused(WorkerRefusedWhy::FileUnread, "NotFound")(error.message))?;
        (read.sha256, read.bytes)
    } else {
        let path = relative_path.clone();
        let read = tokio::task::spawn_blocking(move || home_copy_file(worktree.as_ref(), &path));
        let Some(read) = read.await.ok().flatten() else {
            let name = Some(relative_path);
            let what = Some(Gone::TaskFile);
            return Err(coded(&Code::NotFound { what, name }).into());
        };
        (read.sha256, read.bytes)
    };
    Ok(WorkerFile {
        sha256,
        size: bytes.len() as i64,
        body_base64: STANDARD.encode(&bytes),
        extra: Default::default(),
    })
}

/// Whose a copy is: the device that asked, of its person, in its workspace.
fn owner_of(caller: &Caller) -> Owner {
    let ClientIdentity {
        workspace_id,
        actor_id,
        device_id,
        ..
    } = &caller.identity;
    [workspace_id, actor_id, device_id].map(ToString::to_string)
}

/// `PrepareWorkerSnapshot`: a copy of a task's folders made and verified, for the device that asks to download.
pub async fn prepare_worker_snapshot(
    (services, caller, payload): Asked<PrepareWorkerSnapshotPayload>,
) -> Answered<WorkerSnapshot> {
    let PrepareWorkerSnapshotPayload {
        project_id,
        task_id,
        source,
        ..
    } = payload;
    let from_worker = source == WorkerSnapshotSource::Worker;
    let owner = owner_of(&caller);
    let made = (services.snapshots).prepare(owner, (&project_id, &task_id), from_worker);
    let (id, repositories) = made.await.map_err(|error| {
        let refused = |why, said| {
            let code = Code::FolderSnapshotRefused { why };
            coded_with("WorkerUnavailable", &code, said).into()
        };
        match error {
            NotMade::NoneSuch => is_gone(Gone::Snapshot),
            NotMade::Refused(why) => refused(why, None),
            NotMade::Said(why, said) => refused(why, Some(said)),
        }
    })?;
    let repositories = repositories
        .into_iter()
        .map(|one| WorkerSnapshotRepository {
            bytes: one.bytes as i64,
            folder_id: one.folder_id,
            head: one.head,
            index: one.index,
            name: one.name,
            sha256: hex(&one.sha256),
            tree: one.tree,
            extra: Default::default(),
        });
    Ok(WorkerSnapshot {
        id,
        project_id,
        repositories: repositories.collect(),
        source,
        task_id,
        extra: Default::default(),
    })
}

/// `ReadWorkerSnapshotChunk`.
pub async fn read_worker_snapshot_chunk(
    (services, caller, payload): Asked<ReadWorkerSnapshotChunkPayload>,
) -> Answered<WorkerSnapshotChunk> {
    let gone = || is_gone(Gone::Snapshot);
    let offset = u64::try_from(payload.offset).map_err(|_| gone())?;
    let (owner, of) = (owner_of(&caller), (&*payload.id, &*payload.folder_id));
    let read = services.snapshots.read(&owner, of, offset).await;
    let piece = read.ok_or_else(gone)?;
    Ok(WorkerSnapshotChunk {
        body_base64: STANDARD.encode(&piece.bytes),
        done: piece.is_last,
        next_offset: piece.next as i64,
        extra: Default::default(),
    })
}

/// `ReleaseWorkerSnapshot`.
pub async fn release_worker_snapshot(
    (services, caller, payload): Asked<ReleaseWorkerSnapshotPayload>,
) -> Answered<()> {
    services.snapshots.release(&owner_of(&caller), &payload.id);
    Ok(())
}
