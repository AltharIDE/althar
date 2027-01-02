//! Why an agent failed (`provider-adapters/src/failures`): the errors the rest of the runtime is told of, what one is
//! classed as from what the agent said, and whether its reason is on this computer.

mod classify;
mod errors;
mod in_the_way;
mod local_cause;
mod reset;
pub(crate) mod session_log;
mod start_failure;

pub use classify::{Classified, Severity, StructuredFailure, classify, raw_of, structured_failure};
pub use errors::{
    AgentError, AgentExited, AgentRequestFailed, AgentStartFailed, Failure, OptionUnavailable,
    TurnInProgress,
};
pub use in_the_way::{in_repository, still_there, stray_in};
pub use local_cause::{LocalCause, LocalCauseKind, local_cause_of};
pub use reset::{Now, reset_time};
pub use start_failure::{
    StartFailure, Told, closing_error_line, closing_failure_of, first_error_line, start_failure_of,
};
