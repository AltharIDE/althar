//! Why something of a connection didn't happen. None of it holds a token: what a service said is its own words, and what
//! the keychain said never has the secret in it.

use althar_connectors::errors::{ConnectorFailed, NotSignedIn, Reason, SignInEnded};
use althar_connectors::products::info_of;
use althar_kit::errors::{ErrorCode, HostRefusal, last_line};
use althar_record::WriteError;
use althar_rt_store::{ActError, ReadError};

use super::offered::{CliTool, CliUnanswered};
use super::rows::Row;
use crate::secrets::SecretsUnavailable;

/// A browser sign-in that reaches none of the projects' repositories its account's working connection reaches: that
/// connection's sign-in stays, rather than one that would lose them.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct WouldLoseReach {
    /// What to say of it.
    pub message: String,
    /// Where Althar's app is installed, where that is what the sign-in lacked.
    pub install: Option<String>,
}

/// A token for another account than the connection it was to sign in again.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("That is {login}, not {expected}")]
pub struct OtherAccount {
    /// Who the token is for.
    pub login: String,
    /// Who the connection signs in as.
    pub expected: String,
}

/// Why a service failed a call, as a window is told: which it was, a token it didn't take as against one it took and limits. What
/// the service said is in it only for a refusal its words quote: elsewhere that is a request's own error, or a page's body.
pub fn service_failed(failed: &ConnectorFailed) -> ErrorCode {
    let said = || Some(last_line(&failed.message).to_owned()).filter(|said| !said.is_empty());
    let (why, said) = match failed.reason {
        Reason::Unauthorized => (HostRefusal::Unauthorized, None),
        Reason::Forbidden => (HostRefusal::Forbidden, said()),
        Reason::NotFound => (HostRefusal::NotFound, None),
        Reason::RateLimited => (HostRefusal::RateLimited, None),
        Reason::Unreachable => (HostRefusal::Unreachable, None),
        Reason::Rejected => (HostRefusal::Rejected, said()),
        Reason::InvalidResponse => (HostRefusal::InvalidResponse, None),
    };
    ErrorCode::ConnectorFailed {
        why,
        service: info_of(failed.product).name.to_owned(),
        said,
    }
}

/// Why something of a connection didn't happen.
#[derive(Debug, thiserror::Error)]
pub enum ConnectionError {
    /// The service refused it, or couldn't be asked.
    #[error(transparent)]
    Failed(Box<ConnectorFailed>),
    /// The keychain couldn't keep a secret, or give it back.
    #[error(transparent)]
    Secrets(#[from] SecretsUnavailable),
    /// No connection reaches what was asked for: a product no one connected, or an instance.
    #[error("Not connected to {product}")]
    NotConnected {
        /// The product.
        product: String,
    },
    /// The product has no browser sign-in here: Althar's app isn't registered with it, so it takes a pasted token.
    #[error("{product} has no sign-in here")]
    SignInUnavailable {
        /// The product.
        product: String,
    },
    /// A command-line tool isn't signed in to the host here, so there is no sign-in of its to take.
    #[error("{tool} isn’t signed in to {host}")]
    CliSignedOut {
        /// The tool.
        tool: CliTool,
        /// The host.
        host: String,
    },
    /// It didn't say whether it is.
    #[error(transparent)]
    CliUnanswered(#[from] CliUnanswered),
    /// An address gh's or glab's sign-in isn't given to: one not over HTTPS, or not an instance Althar knows of (the hosted
    /// service at its own address, a server connected, or one a project's remote names that answered).
    #[error("{tool}’s sign-in isn’t given to {address}")]
    CliElsewhere {
        /// The tool.
        tool: CliTool,
        /// The address.
        address: String,
    },
    /// A token for another account.
    #[error(transparent)]
    OtherAccount(#[from] OtherAccount),
    /// A sign-in that would lose what its connection reaches.
    #[error(transparent)]
    WouldLoseReach(#[from] WouldLoseReach),
    /// A sign-in that ended without a token.
    #[error(transparent)]
    Ended(#[from] SignInEnded),
    /// The keychain keeps no token for a connection, or none Althar can read.
    #[error("{0}")]
    NoToken(&'static str),
    /// A connection signed in again or removed while Althar looked at its sign-in: what the look found is no longer its to
    /// write.
    #[error("The connection moved on")]
    MovedOn,
    /// The computer gave no random bytes, which a browser sign-in is kept safe by.
    #[error("This computer gave no random bytes")]
    NoRandom,
    /// Refused by a code, with what git or the host said of it, for Details, where it said any.
    #[error("refused: {code:?}")]
    Refused {
        /// Why.
        code: Box<ErrorCode>,
        /// What was said, or where the person puts it right.
        detail: Option<String>,
    },
    /// The runtime is stopping, and what it began goes no further.
    #[error("Althar is stopping")]
    Stopping,
    /// The store's, or what was named isn't there.
    #[error(transparent)]
    Act(#[from] ActError),
}

impl ConnectionError {
    /// Refused by a code, with what was said of it; nothing where that is empty.
    pub(crate) fn refused(code: ErrorCode, detail: Option<String>) -> Self {
        Self::Refused {
            code: Box::new(code),
            detail: detail.filter(|detail| !detail.is_empty()),
        }
    }
}

impl From<ConnectorFailed> for ConnectionError {
    fn from(failed: ConnectorFailed) -> Self {
        Self::Failed(Box::new(failed))
    }
}

impl From<NotSignedIn> for ConnectionError {
    fn from(error: NotSignedIn) -> Self {
        match error {
            NotSignedIn::Failed(failed) => failed.into(),
            NotSignedIn::Ended(ended) => ended.into(),
        }
    }
}

impl From<ReadError> for ConnectionError {
    fn from(error: ReadError) -> Self {
        ActError::from(error).into()
    }
}

impl From<WriteError> for ConnectionError {
    fn from(error: WriteError) -> Self {
        ActError::from(error).into()
    }
}

impl ConnectionError {
    /// No token, said as a service refusing one would say it.
    pub(super) fn refused_for(self, row: &Row) -> Self {
        match (self, row.known()) {
            (Self::NoToken(message), Some(product)) => {
                ConnectorFailed::new(product, Reason::Unauthorized, message).into()
            }
            (error, _) => error,
        }
    }

    /// The service's refusal of the sign-in itself, where it is one.
    pub(super) fn unauthorized(&self) -> Option<&ConnectorFailed> {
        match self {
            Self::Failed(failed) if failed.reason == Reason::Unauthorized => Some(failed),
            _ => None,
        }
    }
}
