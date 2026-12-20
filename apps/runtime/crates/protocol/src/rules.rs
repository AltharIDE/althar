//! What every call is held to before its handler runs, as the TypeScript runtime's `ClientAuthority` middleware holds
//! it (`packages/runtime/src/api/api.ts`): the API version its request speaks (`apiVersionRefusal`), and the rules the
//! contract declares on the call (`refusedBy`, `packages/runtime/src/store/instance/clientContext.ts`): whether a socket
//! may make it, whether only a window on the workspace's own computer may, and whether only the person's own clients
//! may. Each refusal is the error the TypeScript makes, its code and its words, which `tests/vectors/callAuthority.json`
//! holds the two to.

use althar_wire::API_VERSION;
use althar_wire::generated::{
    ApiError, ClientIdentity, ClientRole, ErrorCode, ErrorCodeApiVersionMismatch,
    ErrorCodeForbidden, ErrorCodeForbiddenWhy, ErrorCodePersonRequired, ErrorCodePersonRequiredWhy,
    ErrorCodeRequestFailed, ErrorCodeWorkspaceKeeps,
};
use althar_wire::rpc::CallRules;
use althar_wire::wire::Lit;
use serde_json::Map;

/// The header every request carries naming the API version its client speaks (`API_VERSION_HEADER`).
pub const API_VERSION_HEADER: &str = "x-althar-api-version";
/// The header a read carries when nobody waits on it (`LANE_HEADER`), with `background` (`BACKGROUND`).
pub const LANE_HEADER: &str = "x-althar-lane";
pub const BACKGROUND: &str = "background";

/// A request's headers as Effect's server reads them (`Headers.fromInput`): each name in lower case, and a name said
/// twice holding both values, joined by `, `.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Headers(Vec<(String, String)>);

impl Headers {
    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut headers: Vec<(String, String)> = Vec::new();
        for (name, value) in pairs {
            let name = name.to_lowercase();
            match headers.iter_mut().find(|(known, _)| *known == name) {
                Some((_, joined)) => {
                    joined.push_str(", ");
                    joined.push_str(value);
                }
                None => headers.push((name, value.to_owned())),
            }
        }
        Headers(headers)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.as_str())
    }
}

/// The workspace a connection is to, as far as the rules ask: its person and the device it runs on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub person_id: String,
    pub device_id: String,
}

/// Which rule refuses a client a call (`refusedBy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A socket may not make it.
    Socket,
    /// Only a window on the workspace's own computer may make it.
    Here,
    /// Only the person's own clients may make it, on a listener that takes such calls.
    Admin,
}

impl Refusal {
    /// As the TypeScript names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Refusal::Socket => "socket",
            Refusal::Here => "here",
            Refusal::Admin => "admin",
        }
    }

    /// The error a call is refused with, as the TypeScript's middleware makes it.
    pub fn error(self, tag: &str) -> Box<ApiError> {
        match self {
            Refusal::Socket => coded(
                ErrorCode::PersonRequired(ErrorCodePersonRequired {
                    tag: Lit,
                    why: ErrorCodePersonRequiredWhy::Socket,
                    extra: Map::new(),
                }),
                "PersonRequired",
                "This workspace doesn’t take that from this connection yet.",
            ),
            Refusal::Here => {
                let mut error = coded(
                    ErrorCode::WorkspaceKeeps(ErrorCodeWorkspaceKeeps {
                        tag: Lit,
                        call: tag.to_owned(),
                        extra: Map::new(),
                    }),
                    "WorkspaceKeeps",
                    "This workspace doesn’t take that from a window on another computer yet.",
                );
                error.detail = Some(tag.to_owned());
                error
            }
            Refusal::Admin => coded(
                ErrorCode::Forbidden(ErrorCodeForbidden {
                    tag: Lit,
                    why: ErrorCodeForbiddenWhy::Admin,
                    extra: Map::new(),
                }),
                "Forbidden",
                "Pair and remove devices from a window over SSH, or on the workspace itself.",
            ),
        }
    }
}

/// Whether a client is one of the person's own (`isAdmin`): their window, here or paired from another computer, or a
/// socket on the workspace's own computer; never a socket from another computer.
pub fn is_admin(identity: &ClientIdentity, workspace: &Workspace) -> bool {
    identity.actor_id == workspace.person_id
        && (identity.role != ClientRole::Socket || identity.device_id == workspace.device_id)
}

/// Which of a call's rules refuses a client it, in the TypeScript's order; none where the client may make it. `listener`
/// is whether the listener it came in on takes calls only the person's own clients may make (`AdminListener`).
pub fn refused_by(
    rules: &CallRules,
    identity: &ClientIdentity,
    workspace: &Workspace,
    listener: bool,
) -> Option<Refusal> {
    if identity.role == ClientRole::Socket && !rules.socket {
        return Some(Refusal::Socket);
    }
    if rules.here && identity.role != ClientRole::Window && identity.role != ClientRole::Internal {
        return Some(Refusal::Here);
    }
    if rules.admin && !(listener && is_admin(identity, workspace)) {
        return Some(Refusal::Admin);
    }
    None
}

/// The refusal of a request whose client speaks another API version than this workspace, or didn't say
/// (`apiVersionRefusal`); none where it speaks this one. A version is said in digits alone, as the TypeScript reads it.
pub fn api_version_refusal(headers: &Headers) -> Option<Box<ApiError>> {
    let spoken = headers
        .get(API_VERSION_HEADER)
        .filter(|said| !said.is_empty() && said.bytes().all(|byte| byte.is_ascii_digit()))
        .map(spoken_version);
    match spoken {
        Some(version) if version == API_VERSION => None,
        Some(version) => Some(version_mismatch(Some(version))),
        None => Some(version_mismatch(None)),
    }
}

/// Digits as JavaScript's `Number` reads them, held in an `i64`: past it, the most an `i64` holds, which is no version
/// this workspace speaks either way.
fn spoken_version(digits: &str) -> i64 {
    digits.parse().unwrap_or(i64::MAX)
}

/// A client of another API version, or of none it said, refused in the words a client says of its workspace
/// (`workspaceVersionRefusal`): from this workspace's side, its version is the runtime's.
pub fn version_mismatch(client: Option<i64>) -> Box<ApiError> {
    let message = match client {
        None => format!(
            "This client didn’t say which API version it speaks; this runtime serves version {API_VERSION}."
        ),
        Some(client) if API_VERSION > client => {
            "This workspace runs a newer Althar than this one. Update this one, then connect again."
                .to_owned()
        }
        Some(client) if API_VERSION < client => {
            "This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again."
                .to_owned()
        }
        Some(_) => "This workspace and this client speak the same API version.".to_owned(),
    };
    let mut error = coded(
        ErrorCode::ApiVersionMismatch(ErrorCodeApiVersionMismatch {
            tag: Lit,
            client_version: client,
            runtime_version: API_VERSION,
            extra: Map::new(),
        }),
        "ApiVersionMismatch",
        &message,
    );
    error.client_version = client;
    error.runtime_version = Some(API_VERSION);
    error
}

/// A call that failed in a way there are no other words for (`RequestFailed`).
pub fn request_failed() -> Box<ApiError> {
    coded(
        ErrorCode::RequestFailed(ErrorCodeRequestFailed::default()),
        "RequestFailed",
        "Althar could not complete this action.",
    )
}

fn coded(code: ErrorCode, reason: &str, message: &str) -> Box<ApiError> {
    Box::new(ApiError {
        code: Some(code),
        reason: reason.to_owned(),
        message: message.to_owned(),
        ..ApiError::default()
    })
}
