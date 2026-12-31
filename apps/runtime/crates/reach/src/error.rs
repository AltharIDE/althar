//! Why a device wasn't let in, paired or changed. The API alone makes the contract's error of it (`errors.rs` there).

use althar_kit::errors::ErrorCode;
use althar_protocol::rules::Refusal;
use althar_record::WriteError;
use althar_rt_store::{ActError, ReadError};

/// Why something of who reaches the workspace wasn't done.
#[derive(Debug, thiserror::Error)]
pub enum ReachError {
    /// Refused, by the code that says why and the reason it had before codes.
    #[error("{reason}")]
    Refused {
        reason: &'static str,
        code: Box<ErrorCode>,
    },
    /// Refused by a call's own rules, whatever approves it: the rule, and the call.
    #[error("{1} is refused by its rules")]
    Ruled(Refusal, String),
    /// A call the workspace doesn't have.
    #[error("no call is {0}")]
    Lacks(String),
    /// Something failed that there are no other words for.
    #[error("the request failed")]
    Failed,
    /// Phones aren't let in, as something else here has their port: its number, which the words name.
    #[error("the port for phones, {0}, is taken")]
    PortTaken(u16),
    /// The store failed.
    #[error(transparent)]
    Act(#[from] ActError),
}

/// Refused, by a code and the reason it had before codes.
pub fn refused(reason: &'static str, code: ErrorCode) -> ReachError {
    ReachError::Refused {
        reason,
        code: Box::new(code),
    }
}

impl From<WriteError> for ReachError {
    fn from(error: WriteError) -> Self {
        Self::Act(error.into())
    }
}

impl From<ReadError> for ReachError {
    fn from(error: ReadError) -> Self {
        Self::Act(error.into())
    }
}
