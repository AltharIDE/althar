//! The workspace's side of its workers: computers that run its tasks' agents, each enrolled by the person and reached by nobody
//! else. The workspace is its own authority for them ([`authority`]); one joins by a key it makes itself, which the workspace
//! signs once the person adds it, over SSH or by a one-time code ([`codes`]); and what each was given, and how it ended, is kept in
//! a ledger of its own beside the store ([`ledger`]).

pub mod addresses;
pub mod authority;
pub mod codes;
pub mod enrolled;
pub mod enrolling;
pub mod exchange;
pub mod execution;
pub mod folder;
pub mod ledger;
pub mod listener;
pub mod network;
pub mod operator;
pub mod peer;
pub mod placement;
pub mod port;
pub mod protocol;
pub mod relay;
pub mod runs;

/// Why the workspace's workers can't be as they are asked to be, in words for whoever asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct WorkersError {
    pub code: WorkersErrorCode,
    pub message: String,
}

/// What kind of refusal it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkersErrorCode {
    UnsafePermissions,
    InvalidConfig,
    HostUnavailable,
    StorageUnavailable,
}

impl WorkersError {
    pub fn new(code: WorkersErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(WorkersErrorCode::InvalidConfig, message)
    }
}

/// Whether text is an id of the worker protocol's, by its prefix (`home_`, `wrk_`): 32 digits of lower-case hexadecimal after it.
pub fn is_protocol_id(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix)
        .is_some_and(|rest| althar_rt_reach::encoded::is_hex(rest, 32))
}

/// A new id of the worker protocol's: a random UUID's digits.
pub(crate) fn new_id(prefix: &str) -> Result<String, WorkersError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| no_random())?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    Ok(format!(
        "{prefix}_{}",
        althar_rt_reach::encoded::hex(&bytes)
    ))
}

pub(crate) fn no_random() -> WorkersError {
    let message = "This computer gave no random bytes.";
    WorkersError::new(WorkersErrorCode::HostUnavailable, message)
}
