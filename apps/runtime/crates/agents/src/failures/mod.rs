//! Why an agent failed (`provider-adapters/src/failures`): the errors the rest of the runtime is told of.

mod errors;

pub use errors::{
    AgentError, AgentExited, AgentRequestFailed, AgentStartFailed, Failure, OptionUnavailable,
    TurnInProgress,
};
