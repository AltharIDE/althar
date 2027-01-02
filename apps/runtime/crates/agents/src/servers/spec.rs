//! One MCP server as an agent's settings set it up, in one shape whichever agent's they are, so the same server can be told
//! apart from one set up two ways (ADR-097).

use std::fmt;

use althar_kit::js::patterns;
use serde::{Deserialize, Serialize};

use crate::json::Texts;

/// The person's agents whose servers Althar reads, and keeps the same where they ask it to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncedAgent {
    /// Claude Code.
    Claude,
    /// Codex.
    Codex,
    /// OpenCode.
    OpenCode,
}

impl SyncedAgent {
    /// Every one.
    pub const ALL: [SyncedAgent; 3] = [
        SyncedAgent::Claude,
        SyncedAgent::Codex,
        SyncedAgent::OpenCode,
    ];

    /// Its word, as records and settings keep it.
    pub const fn word(self) -> &'static str {
        match self {
            SyncedAgent::Claude => "claude",
            SyncedAgent::Codex => "codex",
            SyncedAgent::OpenCode => "opencode",
        }
    }
}

/// How a server is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerTransport {
    /// A command it runs.
    Stdio,
    /// An address it calls, over streamable HTTP.
    Http,
    /// An address it calls, over server-sent events.
    Sse,
}

/// One MCP server, as an agent's config sets it up: a command it runs, or an address it calls. Its environment, headers,
/// arguments and address may hold a secret the person wrote out there, so one that is printed says none of them.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSpec {
    /// The name its config gives it.
    pub name: String,
    /// How it is reached.
    pub transport: ServerTransport,
    /// The command it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The command's arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// Its environment, as the file writes it: a value, or a reference to one (`${VAR}`, `{env:VAR}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<Texts>,
    /// The address it calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The headers it is called with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<Texts>,
    /// Where the bearer token is read from, by its variable's name (Codex's `bearer_token_env_var`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_variable: Option<String>,
    /// Off in that agent, as the person set it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<bool>,
}

impl fmt::Debug for ServerSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerSpec")
            .field("name", &self.name)
            .field("transport", &self.transport)
            .finish_non_exhaustive()
    }
}

impl ServerSpec {
    /// One by its name, with nothing said of it yet.
    pub fn new(name: impl Into<String>, transport: ServerTransport) -> Self {
        Self {
            name: name.into(),
            transport,
            command: None,
            args: None,
            env: None,
            url: None,
            headers: None,
            token_variable: None,
            off: None,
        }
    }

    /// What it runs or calls, in a line: `npx -y @github/github-mcp-server`, `https://mcp.linear.app/mcp`.
    pub fn runs(&self) -> String {
        if let Some(url) = &self.url {
            return url.clone();
        }
        let command = self.command.as_deref().unwrap_or_default();
        let args = self.args.iter().flatten().map(String::as_str);
        let line = std::iter::once(command).chain(args).collect::<Vec<_>>();
        althar_kit::js::trim(&line.join(" ")).to_owned()
    }
}

patterns! {
    BRACED = new(r"^\$\{([A-Za-z_][A-Za-z0-9_]*)\}$");
    OPENCODES = new(r"^\{env:([A-Za-z_][A-Za-z0-9_]*)\}$");
    BARE = new(r"^\$([A-Za-z_][A-Za-z0-9_]*)$");
    BEARER = any_case(r"^Bearer\s+(.*)$");
    BEFORE_TOKEN = any_case(r"^Bearer\s+");
}

/// The variable a reference names, whichever agent's way it is written: `${VAR}`, `{env:VAR}`, or `$VAR`.
pub fn reference_of(value: &str) -> Option<&str> {
    [&BRACED, &OPENCODES, &BARE]
        .iter()
        .find_map(|way| way.exec::<2>(value)?[1])
}

/// Whether a value names a variable rather than holding a secret.
pub fn is_reference(value: &str) -> bool {
    reference_of(value).is_some()
}

/// What a header's value says after `Bearer `, where it is one.
pub(super) fn bearer(value: &str) -> Option<&str> {
    BEARER.exec::<2>(value)?[1]
}

/// A header's value without the `Bearer ` it may start with.
pub(super) fn without_bearer(value: &str) -> String {
    BEFORE_TOKEN.without_first(value)
}

/// A server's whole set-up, as one agent's way of writing it or another's would read: the same reference to a variable
/// whichever way it is written, a bearer token by its variable the same as an `Authorization` header naming it, and a
/// remote server the same over HTTP or SSE, as OpenCode writes both alike. Whether it is off is said apart.
#[derive(PartialEq, Eq)]
struct Canonical {
    stdio: bool,
    url: String,
    command: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    headers: Vec<(String, String)>,
}

fn canonical(server: &ServerSpec) -> Canonical {
    let value = |raw: &str| {
        let after = bearer(raw);
        match (reference_of(after.unwrap_or(raw)), after) {
            (None, _) => raw.to_owned(),
            (Some(name), None) => format!("${{{name}}}"),
            (Some(name), Some(_)) => format!("Bearer ${{{name}}}"),
        }
    };
    let sorted = |values: &Texts| {
        let mut made: Vec<(String, String)> = values
            .iter()
            .map(|(key, raw)| {
                let key = if key.to_lowercase() == "authorization" {
                    "authorization"
                } else {
                    key
                };
                (key.to_owned(), value(raw))
            })
            .collect();
        made.sort_by(|(one, _), (other, _)| one.cmp(other));
        made
    };
    let mut headers = server.headers.clone().unwrap_or_default();
    if let Some(variable) = &server.token_variable {
        headers.set("Authorization", format!("Bearer ${{{variable}}}"));
    }
    Canonical {
        stdio: server.transport == ServerTransport::Stdio,
        url: server.url.clone().unwrap_or_default(),
        command: server.command.clone().unwrap_or_default(),
        args: server.args.clone().unwrap_or_default(),
        env: sorted(server.env.as_ref().unwrap_or(&Texts::default())),
        headers: sorted(&headers),
    }
}

/// Whether two agents set a server up the same way: the same command, arguments and environment, or address and headers.
pub fn same_server(one: &ServerSpec, other: &ServerSpec) -> bool {
    canonical(one) == canonical(other)
}

/// Whether a server is still exactly as Althar wrote it: set up the same, and not turned off since.
pub fn as_written(now: &ServerSpec, written: &ServerSpec) -> bool {
    same_server(now, written) && (now.off == Some(true)) == (written.off == Some(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_nothing_the_person_wrote_out() {
        let mut spec = ServerSpec::new("api", ServerTransport::Http);
        let secret = || Some(Texts::from_iter([("KEY", "made-up-for-a-test")]));
        (spec.env, spec.headers) = (secret(), secret());
        spec.args = Some(vec!["made-up-for-a-test".to_owned()]);
        spec.url = Some("https://a.example/?key=made-up-for-a-test".to_owned());
        assert_eq!(
            format!("{spec:?}"),
            r#"ServerSpec { name: "api", transport: Http, .. }"#
        );
    }
}
