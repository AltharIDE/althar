//! The person stopped a task's lead, its turn or the task (`leadStopped`, packages/runtime/src/workflow/changes/changes.ts):
//! its change is theirs from here (ADR-040), so checks that fail are no longer told to its lead, nor pushed for. What its lead
//! was resolving of a conflict is settled for them as conflicts are.

use althar_record::Writing;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

use super::Changes;
use crate::conflicts::rounds::taken;

/// What of a task's the person stopped.
#[derive(Clone, Copy, Debug)]
pub enum StoppedOf<'a> {
    Task(&'a str),
    /// The lead on a thread, of a task or of none.
    Thread(&'a str),
}

/// How they did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// The task, or its lead whole.
    Stopped,
    /// Its turn alone.
    Interrupted,
}

impl Stopped {
    fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Interrupted => "interrupted",
        }
    }
}

impl Changes {
    /// Records that they did, as they press, taking no lock: a look at its pull request under way then finds its checks theirs.
    /// What couldn't be recorded is logged, as its lead is stopped all the same.
    pub async fn lead_stopped(&self, of: StoppedOf<'_>, how: Stopped) {
        let (task, thread) = match of {
            StoppedOf::Task(id) => (Some(id.to_owned()), None),
            StoppedOf::Thread(id) => (None, Some(id.to_owned())),
        };
        let taking = move |writing: &Writing<'_>| {
            let task = match (task, thread) {
                (None, Some(thread)) => writing.read(|connection| {
                    let of = "SELECT task_id FROM threads WHERE id = ?1 AND task_id IS NOT NULL";
                    first(connection, of, [thread], |row| row.get::<_, String>(0))
                        .map_err(ActError::from)
                })?,
                (task, _) => task,
            };
            match task {
                Some(task) => taken(writing, &task, how.as_str()),
                None => Ok(()),
            }
        };
        if let Err(error) = self.0.listening.ledger.write(None, taking).await {
            tracing::warn!(error = %error, "Could not record the lead stopped");
        }
    }
}
