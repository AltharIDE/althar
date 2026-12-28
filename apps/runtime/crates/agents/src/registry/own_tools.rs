//! The person's own MCP servers, kept out of an agent's sessions: agents reach code hosts and trackers only through
//! Althar. Codex and OpenCode load every server their config files name, the person's and a repository's, beside the one
//! Althar gives a session, so each is switched off by name as the agent starts, through the config the agent takes from
//! its environment; the files are only read, each one the agent itself would read.

use serde_json::{Value, json};

use super::held_skills::once;
use super::session::StartingAt;
use crate::json::{self, Fields, entries};
use crate::paths::{dirname, join};
use crate::system::System;

/// The name Althar gives its own server: one of the person's by that name is left to the agent's own handling of the
/// clash.
const ALTHAR: &str = "althar";

/// A file's text, or nothing where it can't be read.
fn read(path: &str) -> String {
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// The folders from the session's folder up to its repository's root (the first with a `.git`), the root first; outside
/// a repository, up to the top.
pub(super) fn up_to_repository(system: System, cwd: &str) -> Vec<String> {
    let mut folders = vec![cwd.to_owned()];
    let mut folder = cwd.to_owned();
    loop {
        let up = dirname(system, &folder);
        let root = std::path::Path::new(&join(system, &[&folder, ".git"])).exists();
        if root || up == folder {
            folders.reverse();
            return folders;
        }
        folders.push(up.clone());
        folder = up;
    }
}

/// How Codex reaches a server: the command it runs, or the URL it calls.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Transport {
    Command(String),
    Url(String),
}

/// The MCP servers a Codex config file names that say how they are reached; none where the file isn't TOML.
fn codex_servers(text: &str) -> Vec<(String, Transport)> {
    let Ok(config) = toml::from_str::<toml::Table>(text) else {
        return Vec::new();
    };
    let Some(toml::Value::Table(servers)) = config.get("mcp_servers") else {
        return Vec::new();
    };
    // Through JSON's map, whose entries come in JavaScript's order.
    let servers: Fields = servers
        .iter()
        .map(|(name, server)| {
            let text = |field: &str| server.get(field).and_then(toml::Value::as_str);
            (
                name.clone(),
                json!({ "command": text("command"), "url": text("url") }),
            )
        })
        .collect();
    entries(&servers)
        .into_iter()
        .filter_map(|(name, server)| {
            let text = |field: &str| server.get(field)?.as_str().map(str::to_owned);
            let transport = text("command")
                .map(Transport::Command)
                .or_else(|| text("url").map(Transport::Url))?;
            Some((name.to_owned(), transport))
        })
        .collect()
}

/// JSON without its comments, its strings as they are. A comment that never closes is kept, so it is no JSON.
fn without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut from, mut at) = (0, 0);
    let find = |what: &str, from: usize| {
        text.get(from..)
            .and_then(|rest| rest.find(what))
            .map(|found| from + found)
    };
    while let Some(byte) = bytes.get(at) {
        let end = match (byte, bytes.get(at + 1)) {
            (b'"', _) => {
                // A string, to the quote that closes it: an escaped one doesn't.
                at += 1;
                while let Some(byte) = bytes.get(at).filter(|byte| **byte != b'"') {
                    at += if *byte == b'\\' { 2 } else { 1 };
                }
                at += 1;
                continue;
            }
            (b'/', Some(b'/')) => find("\n", at).unwrap_or(text.len()),
            (b'/', Some(b'*')) => match find("*/", at + 2) {
                Some(end) => end + 2,
                None => break,
            },
            _ => {
                at += 1;
                continue;
            }
        };
        out.push_str(text.get(from..at).unwrap_or_default());
        at = end;
        from = end;
    }
    out.push_str(text.get(from..).unwrap_or_default());
    out
}

/// JSON's text without the commas before a closing bracket.
fn without_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(',') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        out.push_str(before);
        let next = after.trim_start_matches(althar_kit::js::is_space);
        if !next.starts_with(['}', ']']) {
            out.push(',');
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The MCP servers an OpenCode config file names, by its `mcp` object: JSON with comments and trailing commas.
fn open_code_servers(text: &str) -> Vec<String> {
    let stripped = without_trailing_commas(&without_comments(text));
    let Ok(config) = json::parse(&stripped) else {
        return Vec::new();
    };
    match config.get("mcp") {
        Some(Value::Object(servers)) => entries(servers)
            .into_iter()
            .map(|(name, _)| name.to_owned())
            .collect(),
        Some(Value::Array(all)) => (0..all.len()).map(|at| at.to_string()).collect(),
        _ => Vec::new(),
    }
}

/// Codex's: the servers its system config, its home's `config.toml` and a project's `.codex/config.toml` name, each
/// switched off by dotted keys in `CODEX_CONFIG`, with how it is reached, as Codex refuses one it can't reach. A name
/// with a dot in it can't be reached that way, and stays.
pub(super) fn codex(system: System, at: &StartingAt) -> Vec<(String, String)> {
    let usual = join(system, &[&at.home, ".codex"]);
    let home = at.env.said("CODEX_HOME").unwrap_or(&usual);
    let mut files = vec![
        "/etc/codex/config.toml".to_owned(),
        join(system, &[home, "config.toml"]),
    ];
    let project = up_to_repository(system, &at.cwd);
    files.extend(
        project
            .iter()
            .map(|folder| join(system, &[folder, ".codex", "config.toml"])),
    );
    let mut servers: Vec<(String, Transport)> = Vec::new();
    for (name, transport) in files.iter().flat_map(|file| codex_servers(&read(file))) {
        let met = servers.iter().any(|(one, _)| *one == name);
        if !met && !name.contains('.') && name != ALTHAR {
            servers.push((name, transport));
        }
    }
    if servers.is_empty() {
        return Vec::new();
    }
    let mut config = Fields::new();
    for (name, transport) in servers {
        let (field, value) = match transport {
            Transport::Command(command) => ("command", command),
            Transport::Url(url) => ("url", url),
        };
        config.insert(format!("mcp_servers.{name}.{field}"), json!(value));
        config.insert(format!("mcp_servers.{name}.enabled"), json!(false));
    }
    vec![(
        "CODEX_CONFIG".to_owned(),
        json::stringify(&Value::Object(config)),
    )]
}

/// OpenCode's: the servers named in each file it reads, the way it finds them, each switched off in the config it takes
/// from `OPENCODE_CONFIG_CONTENT`, which it merges over the files. `base` is the rest of that config.
pub(super) fn open_code(system: System, base: Fields, at: &StartingAt) -> Vec<(String, String)> {
    let usual = join(system, &[&at.home, ".config"]);
    let config_home = at.env.said("XDG_CONFIG_HOME").unwrap_or(&usual);
    let global = join(system, &[config_home, "opencode"]);
    let project = match at.env.said("OPENCODE_DISABLE_PROJECT_CONFIG") {
        Some(_) => Vec::new(),
        None => up_to_repository(system, &at.cwd),
    };
    let mut folders = project.clone();
    folders.extend(
        project
            .iter()
            .map(|folder| join(system, &[folder, ".opencode"])),
    );
    folders.push(join(system, &[&at.home, ".opencode"]));
    folders.extend(at.env.said("OPENCODE_CONFIG_DIR").map(str::to_owned));
    let mut files: Vec<String> = ["config.json", "opencode.json", "opencode.jsonc"]
        .iter()
        .map(|name| join(system, &[&global, name]))
        .collect();
    files.extend(at.env.said("OPENCODE_CONFIG").map(str::to_owned));
    files.extend(folders.iter().flat_map(|folder| {
        ["opencode.json", "opencode.jsonc"].map(|name| join(system, &[folder, name]))
    }));
    let named: Vec<String> = files
        .iter()
        .flat_map(|file| open_code_servers(&read(file)))
        .collect();
    let off: Fields = once(named.iter().map(String::as_str))
        .into_iter()
        .filter(|name| *name != ALTHAR)
        .map(|name| (name.to_owned(), json!({ "enabled": false })))
        .collect();
    let mut config = base;
    if !off.is_empty() {
        config.insert("mcp".to_owned(), Value::Object(off));
    }
    vec![(
        "OPENCODE_CONFIG_CONTENT".to_owned(),
        json::stringify(&Value::Object(config)),
    )]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_open_code_config_with_comments_and_trailing_commas() {
        let text = "{ // a \"comment\"\n \"mcp\": { \"a//b\": {}, /* c */ \"2\": {}, }, }";
        assert_eq!(open_code_servers(text), ["2", "a//b"]);
        assert_eq!(open_code_servers("{ \"mcp\": {} } /* open"), [""; 0]);
        assert_eq!(open_code_servers("{\"mcp\":{\"a\\\"\\\\\":1}}"), ["a\"\\"]);
        assert_eq!(open_code_servers("\"\\"), [""; 0]);
    }

    #[test]
    fn reads_the_servers_a_codex_config_names() {
        let text = "[mcp_servers.b]\ncommand = \"x\"\nurl = \"y\"\n[mcp_servers.a]\nurl = \"u\"\n[mcp_servers.c]\n";
        let command = |text: &str| Transport::Command(text.to_owned());
        assert_eq!(
            codex_servers(text),
            [
                ("b".to_owned(), command("x")),
                ("a".to_owned(), Transport::Url("u".to_owned()))
            ]
        );
        assert_eq!(codex_servers("not toml"), []);
    }
}
