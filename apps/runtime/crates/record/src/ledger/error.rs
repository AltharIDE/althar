use althar_domain::{ForbiddenMove, RandomUnavailable, TimestampOutOfRange};

use crate::error::StoreError;

/// What a write can fail with, by the names the TypeScript store gives them
/// (packages/persistence-sqlite/src/writes/errors.ts). Whatever it is, the transaction it was in is rolled back.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// SQLite refused it, or the store has closed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The row isn't there.
    #[error("no row {id} in {table}")]
    RowNotFound {
        /// The table it was looked for in.
        table: &'static str,
        /// The row's id.
        id: String,
    },
    /// The row was changed by someone else since the caller read it.
    #[error("{table} {id} is at revision {actual}, not {expected}")]
    RevisionConflict {
        /// Its table.
        table: &'static str,
        /// Its id.
        id: String,
        /// The revision its caller read.
        expected: i64,
        /// Where it stands.
        actual: i64,
    },
    /// A command's id arrived again with a different command. Retries must repeat the command exactly.
    #[error("the command {command_id} was another one")]
    CommandIdReused {
        /// The id.
        command_id: String,
    },
    /// A move its lifecycle forbids, refused under the tests.
    #[error(transparent)]
    Forbidden(#[from] ForbiddenMove),
    /// The clock reads a time that can't be written.
    #[error(transparent)]
    Time(#[from] TimestampOutOfRange),
    /// No id could be made.
    #[error(transparent)]
    Random(#[from] RandomUnavailable),
    /// What a receipt keeps, or is to keep, isn't of the shape its command answers in.
    #[error("a receipt of {command_type} doesn't read: {reason}")]
    Receipt {
        /// The command.
        command_type: String,
        /// Why.
        reason: String,
    },
    /// A read inside a transaction wrote: every write goes through [`crate::ledger::Writing`].
    #[error("a read wrote to the store")]
    WroteInARead,
}

impl From<rusqlite::Error> for WriteError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Store(StoreError::Sqlite(error))
    }
}
