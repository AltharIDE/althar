//! Why something a task's course does stopped: its code host's refusal, git's, or the runtime's own.

use std::borrow::Cow;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::Product;
use althar_connectors::products::info_of;
use althar_git::GitFailed;
use althar_kit::errors::{ChangeRefusedWhy, ErrorCode, PushRefusal};
use althar_record::WriteError;
use althar_rt_place::code_hosts::push_failure::{push_detail_of, push_failure_of};
use althar_rt_place::connections::Unread;
use althar_rt_store::{ActError, ReadError};

/// A push its remote didn't take, or Althar didn't send.
#[derive(Clone, Debug, thiserror::Error)]
#[error("{remote} didn’t take a push: {}", why.as_str())]
pub struct PushRefused {
    pub why: PushRefusal,
    /// Where it went, as the person knows it: PR #12, origin/althar/retry.
    pub remote: String,
    /// What the remote said, for one it refused.
    pub said: Option<String>,
    /// The code host by its name, where Althar knows it.
    pub host: Option<String>,
    /// All git said and how it ended, for Details, with no secret in it.
    pub detail: String,
    /// Whose sign-in it went with, where that was a connection's the remote refused.
    pub sign_in: Option<SignInRefused>,
}

/// A connection's sign-in a push went with and its host refused: never what signs it in.
#[derive(Clone, Debug)]
pub struct SignInRefused {
    /// Whose it is, by its name there.
    pub account: String,
    /// Signed in by Althar's app, or by a token pasted or taken from gh or glab.
    pub app: bool,
    pub product: Product,
    /// The repository it was refused for, as its host names it.
    pub repository: String,
    pub cause: Option<RefusedBy>,
}

/// Why, where the host established it when asked again: the account's role there, or the sign-in while the account may push.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusedBy {
    Role,
    Token,
}

impl PushRefused {
    /// One Althar didn't send.
    pub fn unsent(why: PushRefusal, remote: impl Into<String>) -> Self {
        Self {
            why,
            remote: remote.into(),
            said: None,
            host: None,
            detail: String::new(),
            sign_in: None,
        }
    }

    /// One git failed at, by what it wrote. One that says nothing Althar knows keeps all git said, for Details.
    pub fn of(remote: impl Into<String>, failed: &GitFailed, host: Option<String>) -> Self {
        let (why, said) = push_failure_of(failed).unwrap_or((PushRefusal::Failed, None));
        Self {
            why,
            remote: remote.into(),
            said,
            host,
            detail: push_detail_of(failed),
            sign_in: None,
        }
    }
}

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
    Push(Box<PushRefused>),
    /// Refused as the tools agents have refuse it, in words.
    #[error("{0}")]
    Refused(Cow<'static, str>),
    #[error(transparent)]
    Act(#[from] ActError),
}

/// Refused in words only this workspace has, as a merge that can't wait in its line.
pub fn refused(words: impl Into<String>) -> Failed {
    Failed::Act(refusal(words))
}

/// The same, where a transaction refuses.
pub fn refusal(words: impl Into<String>) -> ActError {
    let code = ErrorCode::ChangeRefused {
        why: ChangeRefusedWhy::MergeLine,
        name: None,
        repository: None,
        repositories: None,
        branch: None,
        count: None,
        most: None,
    };
    let words = words.into();
    ActError::Said {
        code: Box::new(code),
        words,
    }
}

impl Failed {
    /// As a transaction, or what waits on one, refuses it.
    pub(crate) fn into_act(self) -> ActError {
        match self {
            Self::Act(error) => error,
            Self::Git(error) => ActError::Read(ReadError::Git(error)),
            other => ActError::Read(ReadError::Refused {
                by: "ToolRefused",
                words: other.says(),
            }),
        }
    }

    /// Why, in words for the person: its own where it has them, or what its code host said.
    pub fn says(&self) -> String {
        match self {
            Self::Act(ActError::Said { words, .. }) => words.clone(),
            Self::Refused(words) => words.clone().into_owned(),
            Self::Host(failed) => match (failed.reason, &failed.scope) {
                (Reason::NotFound, _) => {
                    "That is not there, or Althar’s sign-in can’t see it.".to_owned()
                }
                (Reason::Forbidden, Some(scope)) => format!(
                    "The code host refused: {}. Althar’s connection lacks {scope}; the person gives it that in Settings.",
                    failed.message
                ),
                _ => format!("The code host said: {}", failed.message),
            },
            _ => "Althar could not do that, and what it did is in its log. Try again.".to_owned(),
        }
    }
}

impl From<PushRefused> for Failed {
    fn from(refused: PushRefused) -> Self {
        Self::Push(Box::new(refused))
    }
}

/// An issue that couldn't be read, for the person who named it.
impl From<Unread> for Failed {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::NotFound(id) => ActError::not_found("issue", id).into(),
            Unread::NotConnected(product) => {
                let service = Some(info_of(product).name.to_owned());
                ErrorCode::NotConnected { service }.into()
            }
            Unread::NotAnIssue(what) => ErrorCode::NotAnIssue { what }.into(),
            Unread::Tracker(failed) => failed.into(),
            Unread::Read(error) => error.into(),
        }
    }
}

impl From<ErrorCode> for Failed {
    fn from(code: ErrorCode) -> Self {
        Self::Act(code.into())
    }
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
