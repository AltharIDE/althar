//! Where a task stands, as the kit draws it.

use althar_kit::foundations::TaskStatus as KitStatus;

use super::TaskStatus;

pub fn kit_status(status: TaskStatus) -> KitStatus {
    match status {
        TaskStatus::Running => KitStatus::Running,
        TaskStatus::Yours => KitStatus::Yours,
        TaskStatus::Done => KitStatus::Done,
        TaskStatus::Paused => KitStatus::Paused,
        TaskStatus::Queued => KitStatus::Queued,
        TaskStatus::Stopped => KitStatus::Stopped,
    }
}
