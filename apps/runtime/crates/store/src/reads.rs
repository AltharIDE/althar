//! Reads on the record's lanes, as `run(onReaders(…))` has them in the TypeScript (packages/runtime/src/read/queries/
//! kit.ts): each given the reader's connection, its statements prepared once and kept.

use althar_git::GitFailed;
use althar_kit::errors::ErrorCode;
use althar_record::{Store, StoreError};
use rusqlite::{Connection, OptionalExtension, Params, Row};

pub use althar_record::Lane;

/// Why a read has nothing to give.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// What it names isn't there (`NotFound`), by the runtime's kind for it.
    #[error("no {kind} {id}")]
    NotFound { kind: &'static str, id: String },
    /// Asked for what can't be done, by the TypeScript's name for its error and the words it says of it.
    #[error("{words}")]
    Refused { by: &'static str, words: String },
    /// Asked for what can't be done, by its code, whose words a client has.
    #[error("{}", .0.tag())]
    Coded(Box<ErrorCode>),
    /// Something the record keeps isn't of the shape it is kept in.
    #[error("{what} doesn't read: {reason}")]
    Unreadable { what: String, reason: String },
    /// A part of a read that isn't ported yet, by what it is: the answer would be wrong without it, so there is none.
    #[error("{0} isn't read here yet")]
    Owed(&'static str),
    /// Git failed what the read asked of it.
    #[error(transparent)]
    Git(#[from] GitFailed),
    /// SQLite refused it, or the store has closed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<rusqlite::Error> for ReadError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Store(StoreError::Sqlite(error))
    }
}

impl ReadError {
    /// `NotFound`, of `kind`.
    pub fn not_found(kind: &'static str, id: impl Into<String>) -> Self {
        Self::NotFound {
            kind,
            id: id.into(),
        }
    }

    /// `what` doesn't read, as `error` says.
    pub fn unreadable(what: impl Into<String>, error: impl std::fmt::Display) -> Self {
        Self::Unreadable {
            what: what.into(),
            reason: error.to_string(),
        }
    }
}

/// The record's readers, as the queries use them.
#[derive(Clone)]
pub struct Reads(Store);

impl Reads {
    pub fn new(store: Store) -> Self {
        Self(store)
    }

    /// Reads on `lane`'s reader, all of it in one read transaction, so what a screen shows is of one moment.
    pub async fn run<T: Send + 'static>(
        &self,
        lane: Lane,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.0
            .read(lane, move |connection| {
                let at_once = connection.unchecked_transaction()?;
                Ok(read(&at_once))
            })
            .await?
    }
}

/// The rows a statement gives, each read by `read`; the statement is prepared once a connection.
pub fn rows<T>(
    connection: &Connection,
    sql: &str,
    params: impl Params,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, ReadError> {
    let mut statement = connection.prepare_cached(sql)?;
    let found = statement
        .query_map(params, read)?
        .collect::<rusqlite::Result<Vec<T>>>()?;
    Ok(found)
}

/// The first row a statement gives, or none.
pub fn first<T>(
    connection: &Connection,
    sql: &str,
    params: impl Params,
    read: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Option<T>, ReadError> {
    Ok(connection
        .prepare_cached(sql)?
        .query_row(params, read)
        .optional()?)
}
