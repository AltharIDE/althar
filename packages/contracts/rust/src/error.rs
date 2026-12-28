//! The one error a call fails with, `ApiError` (`api/shared.ts`), and those the client makes itself: of its connection,
//! or of a call it refuses before it goes. A client decides by an error's code, never its reason or its words; the
//! message is the English a client already released shows, from `@althar/words`, kept for one that has no words of its
//! own for the code.
//!
//! Every one goes boxed, `Box<ApiError>`: it is large, with each of its fields and a code with its facts, and a call that
//! succeeds shouldn't carry the room for one, nor a stream each of its chunks.

use std::fmt;

use serde_json::Map;

use crate::generated::{
    ApiError, ErrorCode, ErrorCodeApiVersionMismatch, ErrorCodeConnectionClosed,
    ErrorCodeConnectionRefused, ErrorCodeConnectionRefusedWhy, ErrorCodeDeviceRefused,
    ErrorCodeDeviceRefusedWhy, ErrorCodeRequestFailed, ErrorCodeWorkspaceLacks,
};
use crate::wire::Lit;

impl ApiError {
    /// An error with a reason and words, and no code.
    pub fn new(reason: impl Into<String>, message: impl Into<String>) -> Box<Self> {
        Box::new(ApiError::plain(reason.into(), message.into()))
    }

    /// An error with its code, its reason the code's name as `codedError` makes it.
    pub fn coded(code: ErrorCode, message: impl Into<String>) -> Box<Self> {
        let reason = code_name(&code).unwrap_or_else(|| "RequestFailed".into());
        Box::new(ApiError {
            code: Some(code),
            ..ApiError::plain(reason, message.into())
        })
    }

    /// What it says besides, for a log: never shown.
    pub fn with_detail(mut self: Box<Self>, detail: impl Into<String>) -> Box<Self> {
        self.detail = Some(detail.into());
        self
    }

    /// The code's name, where it has a code: `ConnectionClosed`, `WorkspaceLacks`, or one a newer workspace sent.
    pub fn code_name(&self) -> Option<String> {
        self.code.as_ref().and_then(code_name)
    }

    /// The connection closed under the call, or was closed before it.
    pub fn connection_closed() -> Box<Self> {
        ApiError::coded(
            ErrorCode::ConnectionClosed(ErrorCodeConnectionClosed::default()),
            "The Althar connection closed.",
        )
    }

    /// The call failed in a way there are no other words for: its answer didn't read, or the workspace died making it.
    pub fn request_failed(detail: impl Into<String>) -> Box<Self> {
        ApiError::coded(
            ErrorCode::RequestFailed(ErrorCodeRequestFailed::default()),
            "Althar could not complete this action.",
        )
        .with_detail(detail)
    }

    /// A call the workspace doesn't have, of an older release: refused before it goes, as `workspaceLacks` does.
    pub fn workspace_lacks(tag: &str) -> Box<Self> {
        let code = ErrorCode::WorkspaceLacks(ErrorCodeWorkspaceLacks {
            tag: Lit,
            call: tag.to_owned(),
            extra: Map::new(),
        });
        let mut error = ApiError::coded(
            code,
            "This workspace runs an older Althar, without this yet. Update Althar on the workspace to use it.",
        );
        error.reason = "WorkspaceLacks".into();
        error.with_detail(tag)
    }

    /// A workspace of another major version than this client's, saying which of the two to update.
    pub fn version_mismatch(home: i64) -> Box<Self> {
        let client = crate::API_VERSION;
        let code = ErrorCode::ApiVersionMismatch(ErrorCodeApiVersionMismatch {
            tag: Lit,
            client_version: Some(client),
            runtime_version: home,
            extra: Map::new(),
        });
        let message = if home > client {
            "This workspace runs a newer Althar than this one. Update this one, then connect again."
        } else {
            "This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again."
        };
        let mut error = ApiError::coded(code, message);
        error.client_version = Some(client);
        error.runtime_version = Some(home);
        error
    }

    /// The connection couldn't say who it is, or the workspace wouldn't take it.
    pub fn authentication_failed() -> Box<Self> {
        let code = ErrorCode::DeviceRefused(ErrorCodeDeviceRefused {
            tag: Lit,
            why: ErrorCodeDeviceRefusedWhy::ConnectionUnauthenticated,
            extra: Map::new(),
        });
        let mut error = ApiError::coded(
            code,
            "This connection could not authenticate. Check the workspace and pair the device again.",
        );
        error.reason = "AuthenticationFailed".into();
        error
    }

    /// Nothing listens where the profile says: Althar isn't open on it, or doesn't let a client in.
    pub fn not_listening() -> Box<Self> {
        let code = ErrorCode::ConnectionRefused(ErrorCodeConnectionRefused {
            tag: Lit,
            why: ErrorCodeConnectionRefusedWhy::NoSocket,
            extra: Map::new(),
        });
        let mut error = ApiError::coded(code, "Althar could not open its private API connection.");
        error.reason = "HostUnavailable".into();
        error.why = Some("not_listening".into());
        error
    }

    /// The workspace took the connection, but didn't say what it is and has in time.
    pub fn unanswered_check() -> Box<Self> {
        ApiError::new(
            "HostUnavailable",
            "The authenticated workspace did not answer its API identity check.",
        )
    }

    /// The profile's description of its socket is missing, or isn't safe to trust: someone else could have written it.
    pub fn unsafe_endpoint() -> Box<Self> {
        ApiError::new(
            "UnsafeEndpoint",
            "The private API descriptor is missing or unsafe. Check the profile and host service.",
        )
    }

    /// The profile, or the connection, is another workspace's than the one asked for.
    pub fn home_mismatch() -> Box<Self> {
        ApiError::new(
            "HomeMismatch",
            "This profile belongs to a different Althar workspace. Check its identity before reconnecting.",
        )
    }

    fn plain(reason: String, message: String) -> Self {
        ApiError {
            tag: Lit,
            client_version: None,
            code: None,
            detail: None,
            message,
            reason,
            runtime_version: None,
            why: None,
            extra: Map::new(),
        }
    }
}

fn code_name(code: &ErrorCode) -> Option<String> {
    code.tag_text()
}

impl fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} ({})", self.message, self.reason)?;
        if let Some(detail) = &self.detail {
            write!(formatter, ": {detail}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ApiError {}
