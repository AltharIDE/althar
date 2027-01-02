//! Why something a caller asked for wasn't done, as every layer that writes says it: what it named isn't there, it is
//! refused for a reason the contract has a code for, a part of it isn't ported, or the store failed. The API alone makes
//! the contract's error of it (`errors.rs`, in `althar-rt-api`).

use althar_kit::errors::ErrorCode;
use althar_record::WriteError;

use crate::reads::ReadError;

/// Why an act wasn't done. Its transaction is rolled back.
#[derive(Debug, thiserror::Error)]
pub enum ActError {
    /// Refused as it stands, by the code that says why with the facts its words need: the TypeScript's tagged errors.
    #[error("refused: {0:?}")]
    Refused(Box<ErrorCode>),
    /// Refused by a code, by the reason it had before codes (`codedError`'s `reason`).
    #[error("refused: {code:?}")]
    Called {
        reason: &'static str,
        code: Box<ErrorCode>,
    },
    /// Refused by a code whose words only this workspace has, as what names its computer (`saidOf`'s `said`): those with it.
    #[error("{words}")]
    Said { code: Box<ErrorCode>, words: String },
    /// What it read failed, or what it named isn't there.
    #[error(transparent)]
    Read(#[from] ReadError),
    /// The store refused what it wrote.
    #[error(transparent)]
    Write(#[from] WriteError),
}

impl ActError {
    /// `NotFound`, of `kind`.
    pub fn not_found(kind: &'static str, id: impl Into<String>) -> Self {
        Self::Read(ReadError::not_found(kind, id))
    }

    /// A part of it that isn't ported yet: nothing of it is done, rather than some.
    pub fn owed(part: &'static str) -> Self {
        Self::Read(ReadError::Owed(part))
    }
}

impl From<ErrorCode> for ActError {
    fn from(code: ErrorCode) -> Self {
        Self::Refused(Box::new(code))
    }
}

impl From<rusqlite::Error> for ActError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Read(error.into())
    }
}

impl From<althar_git::GitFailed> for ActError {
    fn from(failed: althar_git::GitFailed) -> Self {
        Self::Read(failed.into())
    }
}
