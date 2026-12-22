//! Where the person's chats on no project go (the renderer's `shared/computers/chatPlace.ts`): this computer's own place,
//! where its workspace keeps one, as the runtime says it (`GetMachine`); and whether they have a chat there, open or put
//! away, so the workspace is theirs with no project as with some.

use std::collections::HashMap;

use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_client::{HERE, Workspace};
use althar_contract::{BoardTask, Machine, ProjectInk};

use crate::data::boards::board_snapshot_of;
use crate::features::home::ask::ChatPlace;
use crate::features::home::needs::ProjectRef;
use crate::shared::words::workspace_name;

/// The read of this computer, where the workspace can be asked for it.
pub fn watch_machine(
    workspace: &Workspace,
    shown: bool,
    told: impl Fn() + 'static,
) -> Option<Watch<Machine>> {
    (workspace.calls().can_call("GetMachine"))
        .then(|| workspace.reads().watch(&keys::machine(), shown, told))
}

/// Where a chat on no project goes, by the computer's name; none where the workspace keeps none, or before it is read.
pub fn chat_place(workspace: &str, machine: Option<&Machine>) -> Option<ChatPlace> {
    let chats = machine?.chats.as_ref()?;
    Some(ChatPlace {
        project_id: chats.project_id.clone(),
        computer: workspace_name(workspace != HERE, None).title,
    })
}

/// The place among the projects a call is listed under: none where the workspace keeps no chats.
pub fn place_refs(place: Option<&ChatPlace>) -> HashMap<String, ProjectRef> {
    place
        .map(|place| {
            let one = ProjectRef {
                seed: place.project_id.clone(),
                ink: ProjectInk::Slate,
                name: place.computer.clone(),
            };
            (place.project_id.clone(), one)
        })
        .into_iter()
        .collect()
}

/// Whether a board's tasks hold a chat the person said something in.
pub fn chats_in(tasks: &[BoardTask]) -> bool {
    tasks
        .iter()
        .any(|task| task.scratch == Some(true) && task.unsaid != Some(true))
}

/// Whether the person has a chat on no project here, as the place's board is read; none until it is.
pub fn chats_kept(workspace: &Workspace, place: &ChatPlace) -> Option<bool> {
    let synced = workspace.synced();
    let board = synced.store().screens().board(&place.project_id);
    let board = board_snapshot_of(&board.read(&synced.snapshot()))?;
    Some(chats_in(&board.tasks))
}
