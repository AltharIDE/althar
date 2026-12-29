//! Why something a task's course does stopped: its code host's refusal, git's, or the runtime's own.

use althar_connectors::errors::ConnectorFailed;
use althar_git::GitFailed;
use althar_record::WriteError;
use althar_rt_store::{ActError, ReadError};

/// Why it stopped.
#[derive(Debug, thiserror::Error)]
pub enum Failed {
    #[error(transparent)]
    Host(#[from] ConnectorFailed),
    #[error(transparent)]
    Git(#[from] GitFailed),
    /// An agent it needs didn't start, with what its thread says of it.
    #[error("{0}")]
    Unstarted(String),
    #[error(transparent)]
    Act(#[from] ActError),
}

impl From<ReadError> for Failed {
    fn from(error: ReadError) -> Self {
        Self::Act(error.into())
    }
}

impl From<WriteError> for Failed {
    fn from(error: WriteError) -> Self {
        Self::Act(error.into())
    }
}
