//! Finished tasks' folders on this computer, of the `folders` area (packages/runtime/src/api/folders.ts): what they take,
//! cleaning them up, removing one, and when they go.

use althar_wire::generated::{
    CleanUpFoldersPayload, FoldersFreed, RemoveTaskFolderPayload, SetFolderWaitPayload, TaskFolders,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::Asked;
use crate::commanded::Commanded;
use crate::errors::act_failed;

/// `GetTaskFolders`.
pub async fn get_task_folders((services, _, _): Asked<NoPayload>) -> Answered<TaskFolders> {
    let listed = services.cleanup.list().await;
    listed.map_err(act_failed("GetTaskFolders"))
}

/// `SetFolderWait`.
pub async fn set_folder_wait(asked: Commanded<SetFolderWaitPayload>) -> Answered<()> {
    let set = asked.services.cleanup.set_wait(asked.payload.wait);
    set.await.map_err(act_failed("SetFolderWait"))
}

/// `CleanUpFolders`.
pub async fn clean_up_folders(asked: Commanded<CleanUpFoldersPayload>) -> Answered<FoldersFreed> {
    let by = &asked.caller.identity.actor_id;
    let cleaned = asked.services.cleanup.clean_up(by);
    cleaned.await.map_err(act_failed("CleanUpFolders"))
}

/// `RemoveTaskFolder`.
pub async fn remove_task_folder(
    asked: Commanded<RemoveTaskFolderPayload>,
) -> Answered<FoldersFreed> {
    let given = &asked.payload;
    let by = &asked.caller.identity.actor_id;
    let cleanup = &asked.services.cleanup;
    let removed = cleanup.remove(&given.task_id, given.seen.clone(), by);
    removed.await.map_err(act_failed("RemoveTaskFolder"))
}
