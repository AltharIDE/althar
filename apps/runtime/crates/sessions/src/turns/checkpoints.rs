//! What a turn's folders held before its prompt went out and once it ended, kept with its delivery, and a restore that was
//! interrupted put right (`checkpointBeforeTurn`, `checkpointAfterTurn` and `recoverTurnUndo`,
//! packages/runtime/src/sessions/turns/undo.ts).

use std::path::Path;

use althar_git::{Git, GitFailed};
use althar_kit::errors::ErrorCode;
use althar_record::{Ledger, WriteError, sql};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError, Reads};

use super::snapshots::{
    FolderCheckpoint, RestoreError, RestorePlan, roll_back_restore, take_snapshot,
};

/// Why a turn wasn't kept or undone.
#[derive(Debug, thiserror::Error)]
pub enum UndoError {
    /// Refused, or the store failed.
    #[error(transparent)]
    Act(#[from] ActError),
    /// Git couldn't.
    #[error(transparent)]
    Git(#[from] GitFailed),
}

impl From<RestoreError> for UndoError {
    fn from(error: RestoreError) -> Self {
        match error {
            RestoreError::Git(failed) => Self::Git(failed),
            RestoreError::Refused(why, files) => ErrorCode::UndoRefused { why, files }.into(),
        }
    }
}

impl From<ErrorCode> for UndoError {
    fn from(code: ErrorCode) -> Self {
        Self::Act(code.into())
    }
}

impl From<ReadError> for UndoError {
    fn from(error: ReadError) -> Self {
        Self::Act(error.into())
    }
}

impl From<WriteError> for UndoError {
    fn from(error: WriteError) -> Self {
        Self::Act(error.into())
    }
}

/// The JSON a table keeps, read as what it is.
pub(super) fn kept<T: serde::de::DeserializeOwned>(what: &str, text: &str) -> Result<T, ReadError> {
    serde_json::from_str(text).map_err(|error| ReadError::unreadable(what, error))
}

pub(super) fn to_keep(what: &str, value: &impl serde::Serialize) -> Result<String, ReadError> {
    serde_json::to_string(value).map_err(|error| ReadError::unreadable(what, error))
}

/// The ref a turn's snapshot of a folder is kept under, `when` it was taken.
fn ref_of(delivery_id: &str, folder_id: &str, when: &str) -> String {
    format!("refs/althar/chat/{delivery_id}/{folder_id}/{when}")
}

/// Where turns' folders are kept, and put right.
#[derive(Clone)]
pub struct Checkpoints {
    pub reads: Reads,
    pub ledger: Ledger,
    pub git: Git,
    pub device_id: String,
}

impl Checkpoints {
    async fn keep(&self, delivery_id: &str, points: &[FolderCheckpoint]) -> Result<(), UndoError> {
        let kept = to_keep("a turn's checkpoints", &points)?;
        let id = delivery_id.to_owned();
        let written = self.ledger.write(None, move |writing| {
            let statement = sql!("UPDATE turn_deliveries SET checkpoints = ?1 WHERE id = ?2");
            writing.run(statement, [kept, id]).map(drop)
        });
        Ok(written.await?)
    }

    /// Keeps what a task's worktrees hold before a turn's prompt goes out, rather than when a queued one was typed.
    pub async fn before_turn(&self, thread_id: &str, delivery_id: &str) -> Result<(), UndoError> {
        let of = (thread_id.to_owned(), self.device_id.clone());
        let folders = self.reads.run(Lane::Background, move |connection| {
            rows(
                connection,
                "SELECT w.id, w.path FROM folders w JOIN threads t ON t.task_id = w.task_id
                WHERE t.id = ?1 AND t.kind = 'task' AND w.device_id = ?2
                  AND w.access = 'write' AND w.state = 'ready' AND coalesce(w.kind, 'worktree') = 'worktree'
                  AND w.moving_to IS NULL",
                of,
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
        });
        let mut points = Vec::new();
        for (id, path) in folders.await? {
            let at = ref_of(delivery_id, &id, "before");
            let before = take_snapshot(&self.git, Path::new(&path), &at, &[]).await?;
            points.push(FolderCheckpoint {
                id,
                path,
                before,
                after: None,
            });
        }
        if points.is_empty() {
            return Ok(());
        }
        self.keep(delivery_id, &points).await
    }

    /// Keeps what they hold once it ended: shell writes and commits too, whatever tools the agent used. Removing a project
    /// stops its agents without writing anything else into the person's repositories.
    pub async fn after_turn(&self, delivery_id: &str) -> Result<(), UndoError> {
        let id = delivery_id.to_owned();
        let begun = self.reads.run(Lane::Background, move |connection| {
            first(
                connection,
                "SELECT d.checkpoints FROM turn_deliveries d JOIN projects p ON p.id = d.project_id
                WHERE d.id = ?1 AND p.archived_at IS NULL",
                [id],
                |row| row.get::<_, Option<String>>(0),
            )
        });
        let Some(begun) = begun.await?.flatten() else {
            return Ok(());
        };
        let mut points: Vec<FolderCheckpoint> = kept("a turn's checkpoints", &begun)?;
        for point in &mut points {
            let at = ref_of(delivery_id, &point.id, "after");
            let after = take_snapshot(&self.git, Path::new(&point.path), &at, &[]).await?;
            point.after = Some(after);
        }
        self.keep(delivery_id, &points).await
    }

    /// Puts back what an undo that was interrupted had begun to restore on a thread. What it was to do was kept before any
    /// file moved, and an undo that was done is kept so with its receipt, in one transaction.
    pub(super) async fn recover(&self, thread_id: &str) -> Result<(), UndoError> {
        let id = thread_id.to_owned();
        let prepared = self.reads.run(Lane::Interactive, move |connection| {
            rows(
                connection,
                "SELECT command_id, plans FROM turn_undo_recoveries WHERE thread_id = ?1 AND state = 'prepared'",
                [id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
        });
        for (command_id, plans) in prepared.await? {
            let mut plans: Vec<RestorePlan> = kept("an undo's plans", &plans)?;
            // The first refusal is the one said.
            let mut refused = None;
            for at in (0..plans.len()).rev() {
                let Some(plan) = plans.get_mut(at).filter(|plan| plan.begun != Some(false)) else {
                    continue;
                };
                if let Err(error) = roll_back_restore(&self.git, plan).await {
                    refused.get_or_insert(error);
                    continue;
                }
                plan.begun = Some(false);
                self.keep_plans(&command_id, &plans).await?;
            }
            if let Some(error) = refused {
                return Err(error.into());
            }
            let recovered = self.ledger.write(None, move |writing| {
                let statement = sql!(
                    "UPDATE turn_undo_recoveries SET state = 'recovered' WHERE command_id = ?1"
                );
                writing.run(statement, [command_id]).map(drop)
            });
            recovered.await?;
        }
        Ok(())
    }

    /// Keeps how far an undo has come: which of its folders it began to write.
    pub(super) async fn keep_plans(
        &self,
        command_id: &str,
        plans: &[RestorePlan],
    ) -> Result<(), UndoError> {
        let (id, kept) = (command_id.to_owned(), to_keep("an undo's plans", &plans)?);
        let written = self.ledger.write(None, move |writing| {
            let statement =
                sql!("UPDATE turn_undo_recoveries SET plans = ?1 WHERE command_id = ?2");
            writing.run(statement, [kept, id]).map(drop)
        });
        Ok(written.await?)
    }
}
