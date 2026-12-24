//! The artifact a task's own chat makes.

use althar_contract::{BoardTask, CanvasByRole, CanvasSummary};

/// Its canvas among the project's: the one its chat is about, or that its chat last published.
pub fn canvas_of<'a>(
    canvases: &'a [CanvasSummary],
    task_id: &str,
    chat: Option<&BoardTask>,
) -> Option<&'a CanvasSummary> {
    let about = chat
        .and_then(|chat| chat.artifact.as_ref())
        .and_then(|artifact| artifact.canvas_id.as_deref());
    canvases.iter().find(|one| {
        one.chat
            .as_ref()
            .is_some_and(|chat| chat.task_id == task_id)
            || about == Some(one.id.as_str())
            || (one.latest.by.role == CanvasByRole::Chat
                && one.latest.by.task_id.as_deref() == Some(task_id))
    })
}
