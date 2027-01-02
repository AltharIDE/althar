//! Why a session didn't start (`SessionFailed`, packages/runtime/src/kit/errors/errors.ts), beside what any act fails with.

use althar_kit::errors::ErrorCode;
use althar_record::WriteError;
use althar_rt_store::ActError;
use althar_rt_store::reads::ReadError;
use althar_rt_store::reserve::OutOfRoom;

/// What a start cut short by a stop says: no agent starts, and nothing is said as a start that failed.
pub const STOPPED_STARTING: &str = "Stopped before it started.";

/// What a start says that Althar itself broke down in: which of its parts did is for the log.
const BROKE_DOWN: &str = "Something went wrong in Althar as it started the agent.";

/// A start that panicked, which is a start that failed: never one a stop called off.
pub(super) fn panicked_starting(agent_id: &str, panicked: &str) -> SessionFailed {
    tracing::error!(agent = agent_id, panicked, "An agent's start panicked");
    SessionFailed {
        reason: format!("Its start panicked: {panicked}"),
        ..SessionFailed::said(agent_id, BROKE_DOWN)
    }
}

/// An agent that couldn't start, or whose start was called off.
#[derive(Clone, Debug, Default, PartialEq, Eq, thiserror::Error)]
#[error("{summary}")]
pub struct SessionFailed {
    pub agent_id: String,
    /// Everything that went wrong, for the log.
    pub reason: String,
    /// What went wrong, in a sentence a person reads.
    pub summary: String,
    /// The model it was asked for, where the agent stopped listing it and still didn't after being asked again a while.
    pub model_gone: Option<String>,
    /// The model it was asked for, where the agent refused it: listed lately or not, the agent doesn't offer it now.
    pub model_refused: Option<String>,
    /// Its thread's stop ended it before it started: what asked for it was stopped, nothing failed of its own.
    pub stopped: bool,
    /// Another run took its worker before it could start there: it waits for the worker again.
    pub worker_taken: bool,
    /// Only Althar closing called it off: what it was for goes on in the next launch.
    pub quit: bool,
}

impl SessionFailed {
    /// One Althar itself refuses, in its own words.
    pub fn said(agent_id: &str, words: impl Into<String>) -> Self {
        let words = words.into();
        Self {
            agent_id: agent_id.to_owned(),
            reason: words.clone(),
            summary: words,
            ..Self::default()
        }
    }

    /// One whose worker another run took, as it is said where it doesn't wait for it again.
    pub(super) fn worker_taken(reason: &str) -> Self {
        Self {
            reason: reason.to_owned(),
            summary: format!("{reason} Try again once it is free."),
            worker_taken: true,
            ..Self::default()
        }
    }

    /// One its thread's stop called off.
    pub fn stopped(agent_id: &str, words: &str) -> Self {
        Self {
            stopped: true,
            ..Self::said(agent_id, words)
        }
    }
}

/// Why something asked of a session wasn't done.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// Its agent didn't start.
    #[error(transparent)]
    Failed(Box<SessionFailed>),
    /// It was refused, or the store failed.
    #[error(transparent)]
    Act(#[from] ActError),
}

impl SessionError {
    /// Whether a stop called it off.
    pub fn is_stopped(&self) -> bool {
        matches!(self, Self::Failed(failed) if failed.stopped)
    }

    /// Whether only Althar closing called it off, which leaves its session's row starting, for the next launch to take up.
    pub fn is_quit(&self) -> bool {
        matches!(self, Self::Failed(failed) if failed.quit)
    }
}

impl From<SessionFailed> for SessionError {
    fn from(failed: SessionFailed) -> Self {
        Self::Failed(Box::new(failed))
    }
}

impl From<ReadError> for SessionError {
    fn from(error: ReadError) -> Self {
        Self::Act(error.into())
    }
}

impl From<WriteError> for SessionError {
    fn from(error: WriteError) -> Self {
        Self::Act(error.into())
    }
}

impl From<ErrorCode> for SessionError {
    fn from(code: ErrorCode) -> Self {
        Self::Act(code.into())
    }
}

impl OutOfRoom for SessionError {
    fn out_of_room(&self) -> bool {
        matches!(self, Self::Act(error) if error.out_of_room())
    }
}
