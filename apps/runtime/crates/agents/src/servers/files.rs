//! The person's own MCP servers, as each of their agents keeps them (ADR-097): Claude Code in `~/.claude.json` (its user
//! scope), Codex in `~/.codex/config.toml` (`CODEX_HOME` where it is set), OpenCode in `~/.config/opencode/opencode.json`
//! (or `.jsonc`, or `config.json`); and a repository's own `.mcp.json`, which only Claude Code reads. A file Althar can't
//! read is said, not guessed at. Nothing here writes.

use std::path::Path;

use althar_kit::js::is_space;
use serde::Serialize;
use serde_json::Value;

use super::spec::{ServerSpec, ServerTransport, SyncedAgent};
use crate::json::{self, Fields, Texts, entries, fields};
use crate::paths::join;
use crate::system::Computer;

/// A file of an agent's servers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ServerFile {
    /// As the person would name it.
    pub file: String,
    /// Its path on this computer.
    pub path: String,
}

/// One agent's servers, as its file says them; or why they couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AgentServers {
    /// The agent.
    pub agent: SyncedAgent,
    /// The file read, as the person would name it.
    pub file: String,
    /// The file's path on this computer.
    pub path: String,
    /// Its servers.
    pub servers: Vec<ServerSpec>,
    /// Why the file couldn't be read: it's there, but isn't what that agent writes, or can't be opened. None where it was
    /// read, or isn't there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<&'static str>,
    /// That there is no file, or nothing in it: it says nothing of a server that was there before.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub nothing: bool,
}

/// A list of texts, and nothing else in it.
fn strings(value: Option<&Value>) -> Option<Vec<String>> {
    let all = value?.as_array()?;
    all.iter()
        .map(|each| each.as_str().map(str::to_owned))
        .collect()
}

/// The texts among an object's fields: none where there are none.
fn texts(value: Option<&Value>) -> Option<Texts> {
    let kept: Texts = entries(fields(value)?)
        .into_iter()
        .filter_map(|(key, each)| Some((key, each.as_str()?)))
        .collect();
    (!kept.is_empty()).then_some(kept)
}

fn owned(value: Option<&Value>) -> Option<String> {
    value?.as_str().map(str::to_owned)
}

/// JSON with its comments taken out: strings kept whole, line and block comments dropped.
fn without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut from, mut at) = (0, 0);
    while let Some(byte) = bytes.get(at) {
        let after = match (byte, bytes.get(at + 1)) {
            (b'"', _) => {
                at += 1;
                while let Some(byte) = bytes.get(at).filter(|byte| **byte != b'"') {
                    at += if *byte == b'\\' { 2 } else { 1 };
                }
                at += 1;
                continue;
            }
            (b'/', Some(b'/')) => text.get(at..).and_then(|rest| rest.find('\n')),
            (b'/', Some(b'*')) => {
                let rest = text.get(at + 2..);
                rest.and_then(|rest| rest.find("*/")).map(|end| end + 4)
            }
            _ => {
                at += 1;
                continue;
            }
        };
        out.push_str(text.get(from..at).unwrap_or_default());
        at = after.map_or(text.len(), |length| at + length);
        from = at;
    }
    out.push_str(text.get(from..).unwrap_or_default());
    out
}

/// A comma before a closing bracket or brace, as `.jsonc` allows, taken out.
fn without_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices();
    let mut in_string = false;
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' if in_string => {
                out.push(c);
                out.extend(chars.next().map(|(_, escaped)| escaped));
                continue;
            }
            '"' => in_string = !in_string,
            ',' if !in_string => {
                let rest = text.get(at + 1..).unwrap_or_default();
                if rest.trim_start_matches(is_space).starts_with(['}', ']']) {
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

/// JSON with comments and trailing commas, as OpenCode's `.jsonc` allows; none where it isn't JSON after all.
pub fn parse_jsonc(text: &str) -> Option<Value> {
    json::parse(&without_trailing_commas(&without_comments(text))).ok()
}

/// Each server under a key of a config, by its name and its fields.
fn servers_under<'a>(config: &'a Value, under: &str) -> Vec<(&'a str, &'a Fields)> {
    let servers = fields(fields(Some(config)).and_then(|config| config.get(under)));
    servers
        .map(entries)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, server)| Some((name, server.as_object()?)))
        .collect()
}

/// Whether the person turned a server off, as Codex and OpenCode keep it.
fn off(server: &Fields) -> Option<bool> {
    (server.get("enabled") == Some(&Value::Bool(false))).then_some(true)
}

/// Claude Code's servers, as `mcpServers` in `~/.claude.json` or a repository's `.mcp.json` keeps them.
pub fn claude_servers_in(config: &Value) -> Vec<ServerSpec> {
    let one = |(name, server): (&str, &Fields)| {
        if let Some(url) = owned(server.get("url")) {
            let sse = server.get("type").and_then(Value::as_str) == Some("sse");
            let transport = if sse {
                ServerTransport::Sse
            } else {
                ServerTransport::Http
            };
            return Some(ServerSpec {
                url: Some(url),
                headers: texts(server.get("headers")),
                ..ServerSpec::new(name, transport)
            });
        }
        Some(ServerSpec {
            command: Some(owned(server.get("command"))?),
            args: strings(server.get("args")),
            env: texts(server.get("env")),
            ..ServerSpec::new(name, ServerTransport::Stdio)
        })
    };
    let servers = servers_under(config, "mcpServers");
    servers.into_iter().filter_map(one).collect()
}

/// Codex's servers, as `[mcp_servers.<name>]` in its `config.toml` keeps them.
pub fn codex_servers_in(config: &Value) -> Vec<ServerSpec> {
    let one = |(name, server): (&str, &Fields)| {
        let off = off(server);
        if let Some(url) = owned(server.get("url")) {
            return Some(ServerSpec {
                url: Some(url),
                token_variable: owned(server.get("bearer_token_env_var")),
                headers: texts(server.get("http_headers")),
                off,
                ..ServerSpec::new(name, ServerTransport::Http)
            });
        }
        Some(ServerSpec {
            command: Some(owned(server.get("command"))?),
            args: strings(server.get("args")),
            env: texts(server.get("env")),
            off,
            ..ServerSpec::new(name, ServerTransport::Stdio)
        })
    };
    let servers = servers_under(config, "mcp_servers");
    servers.into_iter().filter_map(one).collect()
}

/// OpenCode's servers, as `mcp` in its `opencode.json` keeps them: a local command, as one list, or a remote address.
pub fn opencode_servers_in(config: &Value) -> Vec<ServerSpec> {
    let one = |(name, server): (&str, &Fields)| {
        let off = off(server);
        let remote = server.get("type").and_then(Value::as_str) == Some("remote");
        if let Some(url) = owned(server.get("url")).filter(|_| remote) {
            return Some(ServerSpec {
                url: Some(url),
                headers: texts(server.get("headers")),
                off,
                ..ServerSpec::new(name, ServerTransport::Http)
            });
        }
        let mut command = strings(server.get("command"))?.into_iter();
        let program = command.next()?;
        let args: Vec<String> = command.collect();
        Some(ServerSpec {
            command: Some(program),
            args: (!args.is_empty()).then_some(args),
            env: texts(server.get("environment")),
            off,
            ..ServerSpec::new(name, ServerTransport::Stdio)
        })
    };
    let servers = servers_under(config, "mcp");
    servers.into_iter().filter_map(one).collect()
}

/// A file's text: none where there is none, or where a device or a pipe in its place would hold the read up.
pub(super) fn read(path: &str) -> Option<String> {
    std::fs::metadata(path).ok().filter(|at| at.is_file())?;
    let read = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&read).into_owned())
}

/// Where an agent keeps its servers on a computer: where its folder is moved to, as its own command writes it.
pub fn server_file(agent: SyncedAgent, computer: &Computer) -> ServerFile {
    let (home, env) = (computer.home.as_str(), &computer.env);
    let join = |parts: &[&str]| join(computer.system, parts);
    // Named with forward slashes whatever the system, as the person is shown it.
    let named = |path: &str| path.replacen(home, "~", 1).replace('\\', "/");
    match agent {
        // Claude Code keeps its settings in CLAUDE_CONFIG_DIR where that is set, else in the home: read where its command
        // writes.
        SyncedAgent::Claude => match env.said("CLAUDE_CONFIG_DIR") {
            Some(folder) => {
                let path = join(&[folder, ".claude.json"]);
                let file = named(&path);
                ServerFile { file, path }
            }
            None => ServerFile {
                file: "~/.claude.json".to_owned(),
                path: join(&[home, ".claude.json"]),
            },
        },
        SyncedAgent::Codex => match env.said("CODEX_HOME") {
            Some(folder) => {
                let path = join(&[folder, "config.toml"]);
                let file = path.clone();
                ServerFile { file, path }
            }
            None => ServerFile {
                file: "~/.codex/config.toml".to_owned(),
                path: join(&[home, ".codex", "config.toml"]),
            },
        },
        SyncedAgent::OpenCode => {
            let config = match env.said("XDG_CONFIG_HOME") {
                Some(config) => config.to_owned(),
                None => join(&[home, ".config"]),
            };
            let folder = join(&[&config, "opencode"]);
            let found = ["opencode.jsonc", "opencode.json", "config.json"]
                .map(|name| join(&[&folder, name]))
                .into_iter()
                .find(|path| Path::new(path).exists());
            match found {
                Some(path) => ServerFile {
                    file: named(&path),
                    path,
                },
                None => ServerFile {
                    file: "~/.config/opencode/opencode.json".to_owned(),
                    path: join(&[&folder, "opencode.json"]),
                },
            }
        }
    }
}

/// Whether nothing is there by a path: a folder on the way that can't be opened, or a link to what is away, isn't nothing.
fn is_nothing(path: &str) -> bool {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    let there = std::fs::symlink_metadata(path);
    there.is_err_and(|error| matches!(error.kind(), NotFound | NotADirectory))
}

const NOT_OPENED: &str = "Althar can’t open it";
const NOT_JSON: &str = "it isn’t JSON Althar can read";
const NOT_TOML: &str = "it isn’t TOML Althar can read";

/// One agent's servers, read from its own file.
pub fn agent_servers(agent: SyncedAgent, computer: &Computer) -> AgentServers {
    let ServerFile { file, path } = server_file(agent, computer);
    let text = read(&path);
    // JSON with nothing in it is no JSON: only TOML may be empty.
    let empty = |text: &String| agent == SyncedAgent::Codex && text.trim().is_empty();
    let nothing = text.as_ref().map_or_else(|| is_nothing(&path), empty);
    let read = text.map(|text| match agent {
        SyncedAgent::Claude => json::parse(&text)
            .map(|config| claude_servers_in(&config))
            .map_err(|_| NOT_JSON),
        SyncedAgent::OpenCode => parse_jsonc(&text)
            .map(|config| opencode_servers_in(&config))
            .ok_or(NOT_JSON),
        SyncedAgent::Codex => toml::from_str::<Value>(&text)
            .map(|config| codex_servers_in(&config))
            .map_err(|_| NOT_TOML),
    });
    let (servers, problem) = match read {
        None => (Vec::new(), (!nothing).then_some(NOT_OPENED)),
        Some(Ok(servers)) => (servers, None),
        Some(Err(problem)) => (Vec::new(), Some(problem)),
    };
    AgentServers {
        agent,
        file,
        path,
        servers,
        problem,
        nothing,
    }
}

/// A repository's own servers, from its `.mcp.json`: the project's, which only Claude Code reads.
pub fn repository_servers(root: &Path) -> Vec<ServerSpec> {
    let text = read(&root.join(".mcp.json").to_string_lossy());
    text.and_then(|text| json::parse(&text).ok())
        .map(|config| claude_servers_in(&config))
        .unwrap_or_default()
}
