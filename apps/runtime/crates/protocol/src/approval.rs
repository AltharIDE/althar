//! A call a phone approved (ADR-119): the proof travels beside the call, in its request's headers, never in a payload. What
//! checks it is the workspace's ([`crate::Authority::admit`]); what it lifts is here: a call refused a socket, or refused
//! anyone but the person's own clients, is made as the person's own window would make it, once.

use std::fmt;

use althar_wire::generated::{ApiError, ClientIdentity};
use althar_wire::rpc::CallRules;
use serde_json::Value;

/// The header an approved call carries: the challenge's id, a dot, and the approval key's signature over it.
pub const APPROVAL_HEADER: &str = "x-althar-approval";

/// A call its rules refuse, that carries an approval.
#[derive(Clone, Copy, Debug)]
pub struct Asking<'a> {
    pub identity: &'a ClientIdentity,
    /// Whether its listener takes the calls only the person's own clients may make.
    pub admin_listener: bool,
    pub rules: &'static CallRules,
    /// What its header says.
    pub said: &'a str,
    /// Its payload as it came.
    pub payload: &'a Value,
}

type Take = Box<dyn Fn() -> Result<(), Box<ApiError>> + Send + Sync>;

/// An approval that holds: whom its call is made as, and whose it was.
pub struct Approval {
    /// The person, as a device paired with the workspace: what a command's receipt says asked.
    pub identity: ClientIdentity,
    pub approver_id: String,
    pub challenge_id: String,
    take: Take,
}

impl Approval {
    /// One whose challenge `take` uses up, or says that another call used it first.
    pub fn new(
        identity: ClientIdentity,
        approver_id: String,
        challenge_id: String,
        take: impl Fn() -> Result<(), Box<ApiError>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            identity,
            approver_id,
            challenge_id,
            take: Box::new(take),
        }
    }

    /// Uses its challenge up, as its call is admitted.
    pub fn take(&self) -> Result<(), Box<ApiError>> {
        (self.take)()
    }
}

impl fmt::Debug for Approval {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Approval")
            .field("challenge_id", &self.challenge_id)
            .finish_non_exhaustive()
    }
}
