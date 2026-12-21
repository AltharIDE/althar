//! The reads the window makes, each by its key (the renderer's `keys` and `reads(client)`, `data/reads.ts`): one
//! function a read, named as the renderer's key is, giving the [`Read`] a screen watches and the feed reads again.
//!
//! A key's name is the renderer's, so the feed's rules (which reads a change touches) read the same here.

use althar_contract::{
    AppSettings, CoordinatorSnapshot, GetCoordinatorPayload, GetInstructionsPayload,
    GetThreadPayload, Instructions, NoPayload, ThreadSnapshot, calls,
};

use super::cache::{Read, ReadKey};

/// Althar's settings, as Settings shows them.
pub fn settings() -> Read<AppSettings> {
    Read::call::<calls::GetSettings>(ReadKey::new("settings"), NoPayload)
}

/// The person's instructions: every project's, then the project's where one is named.
pub fn instructions(project_id: Option<&str>) -> Read<Vec<Instructions>> {
    Read::call::<calls::GetInstructions>(
        ReadKey::new("instructions").of(project_id.map(str::to_owned)),
        GetInstructionsPayload {
            project_id: project_id.map(str::to_owned),
            ..Default::default()
        },
    )
}

/// A task's thread, its head without its items (`['thread', threadId]`): the store holds its items.
pub fn thread(thread_id: &str) -> Read<ThreadSnapshot> {
    Read::call::<calls::GetThread>(
        ReadKey::new("thread").of(thread_id.to_owned()),
        GetThreadPayload {
            thread_id: thread_id.to_owned(),
            limit: Some(0),
            ..Default::default()
        },
    )
}

/// A project's coordinator, its head without its items (`['coordinator', projectId]`).
pub fn coordinator(project_id: &str) -> Read<CoordinatorSnapshot> {
    Read::call::<calls::GetCoordinator>(
        ReadKey::new("coordinator").of(project_id.to_owned()),
        GetCoordinatorPayload {
            project_id: project_id.to_owned(),
            limit: Some(0),
            ..Default::default()
        },
    )
}
