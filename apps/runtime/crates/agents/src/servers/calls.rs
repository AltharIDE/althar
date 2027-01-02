//! Which of the person's MCP servers a tool call goes to, and which of its tools (ADR-097). Claude Code's bridge says the
//! server in a call's `_meta` (`claudeCode.mcpServer`) and names the tool `mcp__<server>__<tool>`; Codex names it
//! `<server>.<tool>` in some versions and `mcp.<server>.<tool>` in others. Althar's own server is no one else's call, so it
//! is never one of these.

use althar_kit::js::{self, patterns};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::{Fields, fields, filled};

/// A call to an MCP server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpCall {
    /// The server, by the name its config gives it.
    pub server: String,
    /// The tool.
    pub tool: String,
}

patterns! {
    ALTHAR = any_case(r"^althar$");
    NAME = new(r"^[A-Za-z0-9_-]+$");
    TOOL = new(r"^[A-Za-z0-9_.-]+$");
    /// Codex names some calls by server and tool alone, `althar.draft_task` or `althar/draft_task`; Claude Code's bridge
    /// titles one `althar: draft_task`.
    BARE = any_case(r"^althar(?:[./]|: ?)([A-Za-z0-9_-]+)$");
    BRIDGED = new(r"^mcp__.*?__");
}

fn call(server: &str, tool: &str) -> Option<McpCall> {
    (NAME.test(server) && TOOL.test(tool)).then(|| McpCall {
        server: server.to_owned(),
        tool: tool.to_owned(),
    })
}

/// The name forms agents give an MCP tool: Claude Code's `mcp__server__tool`, then Codex's `mcp.server.tool`.
fn from_name(name: &str) -> Option<McpCall> {
    let name = js::trim(name);
    if let Some(rest) = name.strip_prefix("mcp__") {
        let (server, tool) = rest.split_once("__")?;
        return call(server, tool);
    }
    let (server, tool) = name.strip_prefix("mcp.")?.split_once('.')?;
    call(server, tool)
}

/// The MCP call a tool call's input says it is, as Codex's bridge says one: its input is the call itself, `{ server, tool,
/// arguments }`. The bridge shapes that input, never the agent's command, which it gives as `command`.
pub fn mcp_call_in_input(input: Option<&Value>) -> Option<McpCall> {
    let input = fields(input)?;
    if input.contains_key("command") {
        return None;
    }
    call(input.get("server")?.as_str()?, input.get("tool")?.as_str()?)
}

/// What an MCP call is called with: its input, or, where the input is the call itself, as Codex's bridge gives it, its
/// `arguments`.
pub fn mcp_arguments_of(input: Option<&Value>) -> Option<&Value> {
    match mcp_call_in_input(input) {
        Some(_) => fields(input)?.get("arguments"),
        None => input,
    }
}

/// The tool Claude Code says a call is to, and the server it names.
fn claude_says(meta: Option<&Fields>) -> (Option<&str>, Option<&str>) {
    let claude = fields(meta.and_then(|meta| meta.get("claudeCode")));
    let get = |key: &str| claude?.get(key);
    let tool = get("toolName").and_then(Value::as_str);
    (
        tool,
        filled(fields(get("mcpServer")).and_then(|server| server.get("name"))),
    )
}

/// The call a tool's name says, or else its title.
fn named(title: &str, tool: Option<&str>) -> Option<McpCall> {
    from_name(tool.unwrap_or(title)).or_else(|| tool.and_then(|_| from_name(title)))
}

/// The tool of Althar's own server a tool call is, by its name there (`draft_task`, `propose_plan`), from its input, its
/// title and what its `_meta` says. Althar follows some of its own tools as they are written.
pub fn althar_tool_of(title: &str, meta: Option<&Fields>, input: Option<&Value>) -> Option<String> {
    let own = |call: McpCall| ALTHAR.test(&call.server).then_some(call.tool);
    if let Some(called) = mcp_call_in_input(input) {
        return own(called);
    }
    let (tool, _) = claude_says(meta);
    if let Some(named) = named(title, tool) {
        return own(named);
    }
    let [_, bare] = BARE.exec(js::trim(tool.unwrap_or(title)))?;
    bare.map(str::to_owned)
}

/// The MCP call a tool call is, from its title and what its `_meta` says; none for anything else, and for Althar's own
/// server.
pub fn mcp_call_of(title: &str, meta: Option<&Fields>, input: Option<&Value>) -> Option<McpCall> {
    any_mcp_call_of(title, meta, input).filter(|call| !ALTHAR.test(&call.server))
}

/// The MCP call a tool call is, to any server, Althar's own too (its page tools): a call that is never anything else.
pub fn any_mcp_call_of(
    title: &str,
    meta: Option<&Fields>,
    input: Option<&Value>,
) -> Option<McpCall> {
    if let Some(called) = mcp_call_in_input(input) {
        return Some(called);
    }
    let (tool, server) = claude_says(meta);
    let named = named(title, tool);
    let Some(server) = server else {
        return named;
    };
    Some(McpCall {
        server: server.to_owned(),
        tool: named.map(|named| named.tool).unwrap_or_else(|| match tool {
            Some(tool) => BRIDGED.without_first(tool),
            None => title.to_owned(),
        }),
    })
}
