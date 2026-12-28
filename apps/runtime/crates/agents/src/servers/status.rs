//! Whether one of the person's MCP servers is up in a session, and which server a tool call went to (ADR-097, "A server
//! that fails"). claude-agent-acp reports a server that failed to start or needs the person to sign in in a notice's
//! `_meta.claudeCode`; a call to one of its tools is named `mcp__<server>__<tool>`, or says its server there.

use althar_kit::js::patterns;
use serde::{Deserialize, Serialize};

use crate::json::{Fields, fields, filled};

/// How a server stands, as the agent says: only those that stop its tools matter here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServerStatus {
    /// Its tools can be called.
    Connected,
    /// It didn't start, or stopped.
    Failed,
    /// It needs the person to sign in.
    NeedsAuth,
    /// It is starting.
    Pending,
    /// The person turned it off.
    Disabled,
}

patterns! {
    ALTHAR = any_case(r"^althar$");
    SERVER = new(r"^[A-Za-z0-9_-]+$");
    TOOL = new(r"^[A-Za-z0-9_.-]+$");
}

/// What a status update says of a server, by its name, from the update's `_meta`; none for anything else.
pub fn server_status_of(meta: Option<&Fields>) -> Option<(String, ServerStatus)> {
    let claude = fields(meta?.get("claudeCode"))?;
    if claude.get("kind")?.as_str()? != "mcpServerStatus" {
        return None;
    }
    let server = filled(claude.get("server"))?;
    let status = ServerStatus::deserialize(claude.get("status")?).ok()?;
    Some((server.to_owned(), status))
}

/// The server a tool call goes to, by its title or what its `_meta` names; Althar's own server is no one else's.
pub fn server_of_call(title: &str, meta: Option<&Fields>) -> Option<String> {
    let claude = fields(meta.and_then(|meta| meta.get("claudeCode")));
    let get = |key: &str| claude?.get(key);
    let named = filled(fields(get("mcpServer")).and_then(|server| server.get("name")));
    let tool = get("toolName")
        .and_then(|tool| tool.as_str())
        .unwrap_or(title);
    named
        .or_else(|| in_tool_name(tool))
        .filter(|server| !ALTHAR.test(server))
        .map(str::to_owned)
}

/// `mcp__<server>__<tool>`, split at its first `__` after the server's first character.
fn in_tool_name(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("mcp__")?;
    let first = rest.chars().next()?.len_utf8();
    let at = first + rest.get(first..)?.find("__")?;
    let (server, tool) = (rest.get(..at)?, rest.get(at + 2..)?);
    (SERVER.test(server) && TOOL.test(tool)).then_some(server)
}
