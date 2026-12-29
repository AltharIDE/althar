//! What keeps a worker from taking a lead's run now, and how a lead's thread says so (packages/runtime/src/store/plans/
//! workerWait.ts). What decides it, by the workers the workspace has, comes with the workers.

/// What holds a worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerHold {
    /// Not connected now; `never` where it has never connected to this workspace, as one that can't reach it hasn't.
    Away { never: bool },
    /// An older release's, at another run: it works on one task at a time.
    Busy,
    /// It runs tasks side by side, and updates now.
    Updating,
    /// It runs tasks side by side, as many at work there as its own number.
    Full { running: u32, at_once: u32 },
}

/// The task that holds it: the lead's own, whose last run there hasn't stopped, or another by its title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerHolder {
    Own,
    Other(String),
}

/// What of a task runs on a worker now, where the workspace has its folder open there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkerHeld {
    pub agents: u32,
    pub commands: u32,
}

/// What a thread says while its lead waits for its worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitWords {
    pub title: String,
    pub description: Option<String>,
}

/// What the thread says while its lead waits for its worker: what holds it, and who. `uses` is what of the task holding it
/// runs there now, where that is known.
pub fn hold_words(
    worker: &str,
    hold: &WorkerHold,
    holder: Option<&WorkerHolder>,
    uses: Option<WorkerHeld>,
) -> WaitWords {
    let words = |title: String, description: Option<&str>| WaitWords {
        title,
        description: description.map(str::to_owned),
    };
    match (hold, holder) {
        (WorkerHold::Away { never: true }, _) => words(
            format!("Waiting for {worker}: it hasn’t connected to this workspace yet."),
            Some(
                "Where it can’t reach this workspace, Settings › Computers says why and what to do.",
            ),
        ),
        (WorkerHold::Away { never: false }, _) => {
            words(format!("Waiting for {worker} to connect again."), None)
        }
        (WorkerHold::Updating, _) => {
            words(format!("Waiting for {worker} to finish updating."), None)
        }
        (WorkerHold::Full { running, at_once }, _) => WaitWords {
            title: format!("Waiting for {worker}: {running} of {at_once} at work there."),
            description: Some(format!(
                "The lead starts there once one of them is done. Settings › Computers sets how many {worker} runs at once."
            )),
        },
        (WorkerHold::Busy, Some(WorkerHolder::Own)) => words(
            format!("Waiting for {worker} to stop this task’s last run there."),
            None,
        ),
        // Held only by what the person ran there, it holds it until they stop that: no lead's turn ends it.
        (WorkerHold::Busy, holder)
            if uses.is_some_and(|uses| uses.agents == 0 && uses.commands > 0) =>
        {
            let whose = match holder {
                Some(WorkerHolder::Other(title)) => format!("“{title}”"),
                _ => "another task".to_owned(),
            };
            words(
                format!("Waiting for {worker}: a run of {whose} holds it."),
                Some(
                    "The lead starts there once that run is stopped: its release works on one task at a time. Update it to \
                     run tasks side by side.",
                ),
            )
        }
        (WorkerHold::Busy, holder) => {
            let who = match holder {
                Some(WorkerHolder::Other(title)) => format!("“{title}” runs there."),
                _ => "another run holds it.".to_owned(),
            };
            words(
                format!("Waiting for {worker}: {who}"),
                Some(
                    "The lead starts there once that one is done: its release works on one task at a time. Update it to run \
                     tasks side by side.",
                ),
            )
        }
    }
}

/// Why a lead's start gives up on a worker that stayed away longer than a reconnect takes: one that has never connected
/// most often can't reach this workspace, which Computers says why of; one that has, may be off or have lost its way back.
pub fn away_words(worker: &str, never: bool) -> String {
    if never {
        format!(
            "{worker} has never connected to this workspace, so the lead can’t start there. Settings › Computers says why \
             and what to do; or run this task on the workspace."
        )
    } else {
        format!(
            "{worker} isn’t connected to this workspace, so the lead can’t start there. It may be off, or unable to reach \
             this workspace: Settings › Computers says why."
        )
    }
}
