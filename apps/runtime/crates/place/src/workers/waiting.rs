//! What keeps a worker from taking a lead's run now, by the workers the workspace has (`holdOn`,
//! packages/runtime/src/store/plans/workerWait.ts): said in `althar_rt_store::worker_wait`'s words.

use althar_rt_store::worker_wait::WorkerHold;
use althar_rt_workers::enrolled::{Resume, WorkersHere};
use althar_rt_workers::runs::updates::UpdateState;

/// What holds a worker, and the task folder its run holds, where it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    pub hold: WorkerHold,
    pub folder_id: Option<String>,
}

impl Hold {
    fn of(hold: WorkerHold) -> Self {
        Self {
            hold,
            folder_id: None,
        }
    }
}

/// What keeps a worker from taking a lead's run now, where something does. A worker of an older release runs one agent at a time: another
/// task's run there, one being readied, or a run of this task's own that it hasn't said has stopped holds it. One that runs tasks side by
/// side is held only while it updates, or, as Busy says, while as many tasks are at work there as its own number. Either is held while it
/// isn't connected. None where it is free to take the run in the folder at `folder_id`.
pub fn hold_on(
    workers: &dyn WorkersHere,
    project_id: &str,
    worker_id: &str,
    folder_id: Option<&str>,
) -> Option<Hold> {
    let listed = || {
        let mut listed = workers.list(project_id).into_iter();
        listed.find(|one| one.live.worker_id == worker_id)
    };
    let mut enrolled = workers.enrolled().unwrap_or_default().into_iter();
    let Some(one) = enrolled.find(|one| one.worker_id == worker_id) else {
        let Some(listed) = listed() else {
            return Some(Hold::of(WorkerHold::Away { never: false }));
        };
        return listed.is_busy.then(|| Hold::of(WorkerHold::Busy));
    };
    if !one.is_connected() {
        let never = one.seen == Some(None);
        return Some(Hold {
            hold: WorkerHold::Away { never },
            folder_id: one.folder_id,
        });
    }
    // At work on other tasks, one that runs them side by side takes this one too, up to its number, which Busy keeps.
    if one.is_side_by_side() {
        if one.update == Some(UpdateState::Started) {
            return Some(Hold::of(WorkerHold::Updating));
        }
        if let Some(folder_id) = folder_id.filter(|_| one.update.is_some()) {
            match workers.resume_of(worker_id, folder_id) {
                // The worker can report the result before its kept folder's stream comes back.
                Some(Resume::Away) => {
                    return Some(Hold::of(WorkerHold::Away { never: false }));
                }
                Some(Resume::Ready) if one.is_update_pending() => return None,
                _ => {}
            }
        }
        let is_busy = listed().is_some_and(|one| one.is_busy);
        return is_busy.then(|| Hold::of(WorkerHold::Updating));
    }
    one.is_busy().then(|| Hold {
        hold: WorkerHold::Busy,
        folder_id: one.folder_id.clone(),
    })
}
