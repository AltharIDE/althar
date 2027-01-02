//! What an agent's start, process or request fails with. What an agent wrote may carry what a log mustn't until it is
//! redacted, so one printed says how much it wrote, never what.

use std::fmt;

use serde::Serialize;

/// The agent could not be started: the command is missing, or it failed to launch.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct AgentStartFailed {
    /// Its command.
    pub command: String,
    /// Why, as Node says it (`spawn droid ENOENT`).
    pub reason: String,
}

/// The agent's process exited, or its connection closed, while Althar still needed it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AgentExited {
    /// Its exit code; none where a signal ended it, or only its connection closed.
    pub code: Option<i64>,
    /// The signal that ended it.
    pub signal: Option<String>,
    /// The last it wrote to its stderr.
    pub stderr: String,
    /// Why it went, where Althar knows better than its exit says.
    pub reason: Option<String>,
}

impl std::error::Error for AgentExited {}

/// How it went, for a log.
impl fmt::Display for AgentExited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The agent exited")?;
        match (&self.signal, self.code) {
            (Some(signal), _) => write!(f, " on {signal}")?,
            (None, Some(code)) => write!(f, " with code {code}")?,
            (None, None) => {}
        }
        f.write_str(".")?;
        match &self.reason {
            Some(reason) => write!(f, " {reason}"),
            None => Ok(()),
        }
    }
}

impl fmt::Debug for AgentExited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentExited")
            .field("code", &self.code)
            .field("signal", &self.signal)
            .field("reason", &self.reason)
            .field("stderr", &format_args!("{} bytes", self.stderr.len()))
            .finish()
    }
}

/// What a request's failure is, as the failure table of docs/architecture/03 has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// The account's plan is used up for now.
    UsageLimit,
    /// The conversation no longer fits the model.
    ContextFull,
    /// The agent no longer has the conversation.
    SessionLost,
    /// It isn't signed in, or its sign-in ran out.
    AuthRequired,
    /// It refused what it was asked.
    InvalidRequest,
    /// It may do on another try.
    Transient,
    /// None of these.
    Unknown,
}

impl Failure {
    /// Its name, as the record keeps it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UsageLimit => "usage_limit",
            Self::ContextFull => "context_full",
            Self::SessionLost => "session_lost",
            Self::AuthRequired => "auth_required",
            Self::InvalidRequest => "invalid_request",
            Self::Transient => "transient",
            Self::Unknown => "unknown",
        }
    }
}

/// A request to the agent failed.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentRequestFailed {
    /// What was asked (`session/prompt`).
    pub method: String,
    /// What the failure is.
    pub failure: Failure,
    /// What the agent said.
    pub message: String,
    /// When the limit it ran into is lifted.
    pub resets_at: Option<String>,
    /// The agent's whole answer, its code and all its data, for the log: never shown as it is.
    pub raw: Option<String>,
}

impl std::error::Error for AgentRequestFailed {}

impl fmt::Display for AgentRequestFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl fmt::Debug for AgentRequestFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bytes = |text: &str| format!("{} bytes", text.len());
        f.debug_struct("AgentRequestFailed")
            .field("method", &self.method)
            .field("failure", &self.failure)
            .field("message", &format_args!("{}", bytes(&self.message)))
            .field("resets_at", &self.resets_at)
            .field("raw", &self.raw.as_deref().map(bytes))
            .finish()
    }
}

/// The agent does not offer a mode or option value Althar asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionUnavailable {
    /// The option, or `mode`.
    pub config_id: String,
    /// What it was asked to be.
    pub value: String,
    /// What it can be.
    pub available: Vec<String>,
}

impl std::error::Error for OptionUnavailable {}

impl fmt::Display for OptionUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let offered = match self.available.as_slice() {
            [] => "none".to_owned(),
            values => values.join(", "),
        };
        let (option, value) = (&self.config_id, &self.value);
        write!(f, "{option} has no value {value}; it offers {offered}.")
    }
}

/// A prompt arrived while the session's current turn was still running. One turn runs at a time; interrupt it first.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("A turn is already running in {session_id}.")]
pub struct TurnInProgress {
    /// The session.
    pub session_id: String,
}

/// Any of them.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AgentError {
    /// It never started.
    #[error(transparent)]
    StartFailed(#[from] AgentStartFailed),
    /// It has gone.
    #[error(transparent)]
    Exited(#[from] AgentExited),
    /// It answered with a failure.
    #[error(transparent)]
    RequestFailed(#[from] AgentRequestFailed),
    /// It has no such mode or option.
    #[error(transparent)]
    OptionUnavailable(#[from] OptionUnavailable),
    /// Its last turn still runs.
    #[error(transparent)]
    TurnInProgress(#[from] TurnInProgress),
}
