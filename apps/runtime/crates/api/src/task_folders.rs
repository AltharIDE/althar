//! Finished tasks' folders on this computer, of the `folders` area (packages/runtime/src/api/folders.ts): what they take,
//! cleaning them up, removing one, and when they go.

use althar_kit::files::Size;
use althar_rt_read::storage_sizes::wire_of;
use althar_wire::generated::{
    CleanUpFoldersPayload, FoldersFreed, GetStorageSizePayload, PlaceId, RemoveTaskFolderPayload,
    SetFolderWaitPayload, StorageSize, TaskFolders,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::commanded::Commanded;
use crate::errors::act_failed;
use crate::{Asked, Services};

/// `GetTaskFolders`.
pub async fn get_task_folders((services, _, _): Asked<NoPayload>) -> Answered<TaskFolders> {
    let listed = services.cleanup.list().await;
    listed.map_err(act_failed("GetTaskFolders"))
}

/// `GetStorageSize`: what About › Storage measures, stopped as the window gives up.
pub async fn get_storage_size(
    (services, _, payload): Asked<GetStorageSizePayload>,
) -> Answered<StorageSize> {
    let size = match &services.storage {
        None => Size::Failed,
        Some(storage) => storage.size(&payload.place, payload.refresh).await,
    };
    Ok(wire_of(size))
}

/// Folders were removed, or some before a failure: what was kept of the tasks' folders' size no longer holds.
fn sizes_changed(services: &Services) {
    if let Some(storage) = &services.storage {
        storage.forget(&PlaceId::Worktrees);
    }
}

/// `SetFolderWait`.
pub async fn set_folder_wait(asked: Commanded<SetFolderWaitPayload>) -> Answered<()> {
    let set = asked.services.cleanup.set_wait(asked.payload.wait);
    set.await.map_err(act_failed("SetFolderWait"))
}

/// `CleanUpFolders`.
pub async fn clean_up_folders(asked: Commanded<CleanUpFoldersPayload>) -> Answered<FoldersFreed> {
    let by = &asked.caller.identity.actor_id;
    let cleaned = asked.services.cleanup.clean_up(by).await;
    sizes_changed(&asked.services);
    cleaned.map_err(act_failed("CleanUpFolders"))
}

/// `RemoveTaskFolder`.
pub async fn remove_task_folder(
    asked: Commanded<RemoveTaskFolderPayload>,
) -> Answered<FoldersFreed> {
    let given = &asked.payload;
    let by = &asked.caller.identity.actor_id;
    let cleanup = &asked.services.cleanup;
    let removed = cleanup.remove(&given.task_id, given.seen.clone(), by).await;
    sizes_changed(&asked.services);
    removed.map_err(act_failed("RemoveTaskFolder"))
}
