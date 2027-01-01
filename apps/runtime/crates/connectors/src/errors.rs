//! Why a call to a code host or tracker didn't do what was asked, classified so the runtime can act on it: sign in again,
//! wait, or tell the person.

use serde::{Deserialize, Serialize};

use crate::json::Num;
use crate::model::{Product, words};

words! {
    /// What kind of failure it was.
    Reason {
        /// The token is missing, expired or revoked; sign in again.
        Unauthorized = "unauthorized",
        /// Signed in, but this account may not do it.
        Forbidden = "forbidden",
        /// It isn't there, or this account can't see it.
        NotFound = "not_found",
        /// Too many calls; `retry_at` says when to try again.
        RateLimited = "rate_limited",
        /// The network, or the service, didn't answer.
        Unreachable = "unreachable",
        /// The service refused the request as it stands, such as a pull request whose branch has nothing to merge.
        Rejected = "rejected",
        /// An answer Althar couldn't read.
        InvalidResponse = "invalid_response",
    }
}

/// A call that didn't do what was asked. Its words are the service's own or Althar's, never what the call carried.
#[derive(Clone, Debug, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
pub struct ConnectorFailed {
    /// The service asked.
    pub product: Product,
    /// What kind of failure it was.
    pub reason: Reason,
    /// Why, in words.
    pub message: String,
    /// A bounded response exceeded this byte limit; retrying cannot help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_limit: Option<u64>,
    /// The host rejected an upload above this many bytes; a smaller upload may succeed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_limit: Option<Num>,
    /// The HTTP status, when there was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// When a rate-limited call may be tried again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<String>,
    /// The scope, or the token's permission, a `forbidden` call needs and the connection lacks, where the adapter knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// Whether nothing was done: what was asked was never sent, as a question asked before it failed, or its service had
    /// refused it already. Without it, an answer that was lost (`Unreachable`, `InvalidResponse`) may be to a call that was
    /// done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undone: bool,
}

impl ConnectorFailed {
    /// A failure with its words alone.
    pub fn new(product: Product, reason: Reason, message: impl Into<String>) -> Self {
        Self {
            product,
            reason,
            message: message.into(),
            size_limit: None,
            upload_limit: None,
            status: None,
            retry_at: None,
            scope: None,
            undone: false,
        }
    }

    /// The same, of what is asked before something is done, or once its service refused it.
    pub fn nothing_done(self) -> Self {
        Self {
            undone: true,
            ..self
        }
    }

    /// The same, of what is read once something was done, for how it came out: whatever its service says of the read, it was
    /// done all the same, and only its answer is lost. A read turned down (a rate limit, a sign-in that ran out) is no refusal
    /// of it.
    pub fn once_done(self) -> Self {
        let reason = match self.reason {
            Reason::InvalidResponse => Reason::InvalidResponse,
            _ => Reason::Unreachable,
        };
        Self::new(self.product, reason, self.message)
    }

    /// The same, with the status it was answered with.
    pub fn with_status(mut self, status: u16) -> Self {
        self.status = Some(status);
        self
    }
}

/// A call Althar won't make of a host as it was asked (`HostCalls`), refused by Althar itself, before the host was asked or
/// whatever it answered: its words are Althar's, to pass on as they are, and the host said nothing of it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[error("{message}")]
pub struct CallRefused {
    /// The service it was for.
    pub product: Product,
    /// Why, in words an agent can pass on.
    pub message: String,
}

/// Why a call past the model didn't happen: the host, or Althar.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum NotCalled {
    /// The host's, or the way to it.
    #[error(transparent)]
    Failed(#[from] ConnectorFailed),
    /// Althar's own refusal.
    #[error(transparent)]
    Refused(#[from] CallRefused),
}

/// How a sign-in ended without a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
    /// The person said no.
    Denied,
    /// The code expired before they said anything.
    Expired,
}

/// A sign-in that ended without a token.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[error("The sign-in ended without a token")]
pub struct SignInEnded {
    /// The service signed in to.
    pub product: Product,
    /// How it ended.
    pub reason: Ended,
}

/// Why a device sign-in gave no token.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum NotSignedIn {
    /// The service failed, or the way to it.
    #[error(transparent)]
    Failed(#[from] ConnectorFailed),
    /// It ended without one.
    #[error(transparent)]
    Ended(#[from] SignInEnded),
}
