//! Why a command didn't do what it was asked: the workspace's refusal of a call, or this program's own word of the
//! connection or of what it was given (`attachmentFailure`, apps/cli/src/attachment/attachment.ts).

use althar_contract::{ApiError, ErrorCode};
use althar_words::words;

use crate::terminal::terminal_text;

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// A call the workspace refused, or that the connection closed under.
    Call(Box<ApiError>),
    /// In words of its own: the connection never opened, or what was given isn't right.
    Said(String),
}

impl Failure {
    pub fn said(words: impl Into<String>) -> Self {
        Self::Said(words.into())
    }

    /// Why a connection to a workspace didn't open.
    pub fn connecting(error: Box<ApiError>) -> Self {
        match error.why.as_deref() {
            Some("not_listening") => Self::said(not_listening()),
            _ => Self::Said(error.message),
        }
    }

    /// Whether the connection closed under it: nothing more can be asked.
    pub fn is_closed(&self) -> bool {
        matches!(self, Self::Call(error) if error.code_name().as_deref() == Some("ConnectionClosed"))
    }

    /// What the terminal says of it: a refusal by its reason and its words.
    pub fn words(&self) -> String {
        match self {
            // As apps/cli says it, whose client has it from its transport.
            Self::Call(_) if self.is_closed() => {
                "WorkerReceiveError: The Althar connection closed or sent an invalid message."
                    .to_owned()
            }
            Self::Call(error) => format!("{}: {}", error.reason, terminal_text(&words_of(error))),
            Self::Said(words) => terminal_text(words),
        }
    }
}

impl From<Box<ApiError>> for Failure {
    fn from(error: Box<ApiError>) -> Self {
        Self::Call(error)
    }
}

/// What a refusal says (`errorWords`): those this client makes itself by their codes, and the workspace's as it sent
/// them, which it makes of the same words for the same code.
fn words_of(error: &ApiError) -> String {
    let said = &words().errors.general;
    match &error.code {
        Some(ErrorCode::RequestFailed(_)) => said.codes.request_failed.to_owned(),
        Some(ErrorCode::WorkspaceLacks(_)) => said.codes.workspace_lacks.to_owned(),
        _ if error.message.trim().is_empty() => said.unsaid.to_owned(),
        _ => error.message.clone(),
    }
}

/// Nothing listens on a profile: Althar isn't open on it or doesn't let the command line in, or a workspace's service is
/// stopped (`notListeningWords`, packages/transport-node/src/client/endpoint.ts).
fn not_listening() -> String {
    let here = match std::env::consts::OS {
        "macos" => "this Mac",
        "windows" => "this PC",
        _ => "this computer",
    };
    format!(
        "Althar isn’t open on this profile, or doesn’t let the command line in. Open Althar, and if it’s open, turn on Let the command line reach Althar in Settings › Work on {here}. On a server, start the workspace’s service."
    )
}
