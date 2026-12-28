//! What an agent asks to do, as it put it.

use serde::{Deserialize, Serialize};

use crate::js::{self, pattern::patterns};
use crate::json::Json;

patterns! {
    /// A word a shell reads as it is written.
    PLAIN = new(r"^[\w@%+=:,./-]+$");
    MCP_SERVER = new(r"^[A-Za-z0-9_-]+$");
    MCP_TOOL = new(r"^[A-Za-z0-9_.-]+$");
}

/// The kind of tool an agent says it calls, in the Agent Client Protocol's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    /// Reads files or data.
    Read,
    /// Changes files.
    Edit,
    /// Deletes files.
    Delete,
    /// Moves or renames files.
    Move,
    /// Searches.
    Search,
    /// Runs a command.
    Execute,
    /// Reasons or plans.
    Think,
    /// Fetches from outside.
    Fetch,
    /// Switches the session's mode.
    SwitchMode,
    /// Anything else.
    Other,
}

impl ToolKind {
    /// It changes files.
    pub(crate) fn changes(self) -> bool {
        matches!(self, ToolKind::Edit | ToolKind::Delete | ToolKind::Move)
    }

    /// It only looks, which even a project that asks about everything lets through.
    pub(crate) fn looks(self) -> bool {
        matches!(self, ToolKind::Read | ToolKind::Search | ToolKind::Think)
    }
}

/// A call to an MCP server: the server by the name its config gives it, and the tool.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct McpCall {
    /// The server.
    pub server: String,
    /// The tool.
    pub tool: String,
}

/// A request an agent makes before it does something: what of it the rules read.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest {
    /// What it says it does; a command's line, where it gives no other.
    pub title: String,
    /// The kind of tool it calls.
    pub kind: ToolKind,
    /// The call's input, as the agent gives it.
    #[serde(default)]
    pub raw_input: Option<Json>,
    /// The files the action touches, as the agent reported them.
    pub paths: Vec<String>,
    /// The person's MCP server and tool it calls, where it is a call to one.
    #[serde(default)]
    pub mcp: Option<McpCall>,
    /// The tool of Althar's own server it calls, by its name there (`draft_review`), where it is one: from the name the
    /// agent gives the tool, never from a title a command could have.
    #[serde(default)]
    pub althar: Option<String>,
}

/// The fields of a tool call's input that name a path.
const PATH_KEYS: [&str; 9] = [
    "file_path",
    "filePath",
    "path",
    "notebook_path",
    "old_path",
    "new_path",
    "destination",
    "source",
    "target",
];

/// How much of a command the store keeps, in UTF-16 units. The rules read all of it, in memory.
pub const COMMAND_KEPT: usize = 4_000;

/// The command line in a tool call's raw input, as a shell would read it, when it names one.
pub fn command_in(raw_input: Option<&Json>) -> Option<String> {
    let input = raw_input?;
    let given = |name: &str| input.field(name).filter(|value| **value != Json::Null);
    match given("command").or_else(|| given("cmd"))? {
        Json::String(command) => Some(command.clone()),
        Json::Array(parts) => {
            let words: Option<Vec<String>> = parts
                .iter()
                .map(|part| part.text().map(quote_word))
                .collect();
            words.map(|words| words.join(" "))
        }
        _ => None,
    }
}

fn quote_word(word: &str) -> String {
    if PLAIN.test(word) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

impl PermissionRequest {
    /// Whether it runs a command, or may.
    pub(crate) fn runs(&self) -> bool {
        matches!(self.kind, ToolKind::Execute | ToolKind::Other)
    }

    /// A field of its raw input.
    pub(crate) fn field(&self, name: &str) -> Option<&Json> {
        self.raw_input.as_ref()?.field(name)
    }

    /// The command its raw input gives.
    pub(crate) fn given_command(&self) -> Option<String> {
        command_in(self.raw_input.as_ref())
    }

    /// The command an execute request runs: from its raw input where the agent gives one, else its title.
    pub fn command(&self) -> String {
        self.given_command().unwrap_or_else(|| self.title.clone())
    }

    /// The host a sandbox's network request is for (Claude Code's `SandboxNetworkAccess`), or none. Its raw input names a
    /// host and no command, and the request's title is that host: claude-agent-acp's presentation gives a network request
    /// the host as its subject (permissions/presentation.ts), where a tool that merely takes a `host` argument keeps its
    /// own title and is read as what it says it does. A host is never read as a shell command, however it is spelled (a
    /// port, an underscore); a line that does name a command is read as one.
    pub fn network_host(&self) -> Option<String> {
        if !self.runs() || self.given_command().is_some() {
            return None;
        }
        let name = js::trim(self.field("host")?.text()?);
        (!name.is_empty() && js::trim(&self.title) == name).then(|| name.to_owned())
    }

    /// Every path an action names: the agent's locations, path fields of its raw input, and the files of a patch (Codex's
    /// `changes`).
    pub fn every_path(&self) -> Vec<String> {
        let changes = self.field("changes");
        let named = PATH_KEYS.iter().filter_map(|key| self.field(key)?.text());
        let patched = changes
            .and_then(Json::object)
            .map_or_else(Vec::new, |files| files.keys());
        let listed = changes
            .and_then(Json::array)
            .unwrap_or(&[])
            .iter()
            .filter_map(|change| change.field("path")?.text());
        js::once(
            self.paths
                .iter()
                .map(String::as_str)
                .chain(named)
                .chain(patched)
                .chain(listed)
                .filter(|path| !path.is_empty()),
        )
        .into_iter()
        .map(str::to_owned)
        .collect()
    }
}

/// What an MCP call is called with: its input, or, where the input is the call itself (`{ server, tool, arguments }`), as
/// Codex's bridge gives it, its `arguments`.
pub(crate) fn mcp_arguments(input: Option<&Json>) -> Option<&Json> {
    let fields = input?.object();
    let named = |name: &str, looks: &js::Pattern| {
        fields
            .and_then(|fields| fields.get(name)?.text())
            .is_some_and(|value| looks.test(value))
    };
    let is_call = fields.is_some_and(|fields| fields.get("command").is_none())
        && named("server", &MCP_SERVER)
        && named("tool", &MCP_TOOL);
    if is_call {
        fields.and_then(|fields| fields.get("arguments"))
    } else {
        input
    }
}
