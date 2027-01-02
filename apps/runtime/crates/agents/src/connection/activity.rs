//! What an agent does beyond the repository, read from its tool calls: a web search or a page it reads (`web_call_of`), a
//! sub-agent it starts (`sub_agent_of`), and which sub-agent a call is made by (`parent_of`). Each agent says these its
//! own way, as its adapter reports them:
//!
//! - Claude Code names its tool in `_meta.claudeCode.toolName` (`WebSearch`, `WebFetch`, `Task` or `Agent`), with the
//!   input in `rawInput`, and stamps a sub-agent's own calls with `_meta.claudeCode.parentToolUseId`.
//! - Codex reports a web search as a `search` call whose input is its item (`type: 'webSearch'`, with a query and an
//!   action: a search, a page it opens, or a search in one), and a sub-agent as a `spawnAgent` call.
//! - OpenCode reports a page it reads as a `fetch` call with its `url`, and a sub-agent as its `task` tool, a `think` call
//!   with `subagent_type`.
//!
//! Anything else is no one of these, and stays the call it is.

use agent_client_protocol_schema::v1::ToolKind;
use althar_kit::js::{self, patterns};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::json::{Fields, fields, words};

/// What an agent does on the web.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum WebCall {
    /// A search, by its query.
    Search {
        /// What it looks for.
        query: String,
    },
    /// A page it read, by its address.
    Fetch {
        /// Where the page is.
        url: String,
    },
}

/// A sub-agent the agent started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubAgentCall {
    /// What it was asked to do, in a line.
    pub label: String,
    /// Its label stands in for what it was asked, which its input doesn't say yet: what a later update says replaces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guessed: Option<bool>,
    /// What kind it is, where it says.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The model it runs on, where it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

patterns! {
    ADDRESS = new(r#"https?:\/\/[^\s"'<>]+"#);
}

fn claude_of<'a>(meta: Option<&'a Fields>, key: &str) -> Option<&'a str> {
    words(fields(meta?.get("claudeCode"))?.get(key))
}

/// A query, or a sub-agent's line, as long as it is kept: what it is, at a glance.
fn line(text: &str) -> String {
    /// In JavaScript's units.
    const LONGEST: usize = 200;
    let first = js::trim(text.split('\n').next().unwrap_or_default());
    if js::length(first) > LONGEST {
        format!("{}…", js::slice_to(first, LONGEST - 1))
    } else {
        first.to_owned()
    }
}

/// A page's address as it is kept: where it is, without its query or fragment, which may carry a token
/// (docs/architecture/07). None where it is no address at all.
pub fn page_of(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let path = match parsed.path() {
        "/" => "",
        path => path,
    };
    Some(format!("{}{path}", parsed.origin().ascii_serialization()))
}

/// Words with every web address in them kept to where its page is (`page_of`): a fetch's title names the address it reads,
/// whose query or fragment can carry a token.
pub fn pages_in(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some((from, to)) = ADDRESS.find(rest) {
        let (before, after) = rest.split_at(from);
        let (url, after) = after.split_at(to - from);
        out.push_str(before);
        match page_of(url) {
            Some(page) => out.push_str(&page),
            None => out.push_str(url.split(['?', '#']).next().unwrap_or_default()),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn search(query: Option<&str>) -> Option<WebCall> {
    query.map(|query| WebCall::Search { query: line(query) })
}

fn fetched(url: Option<&str>) -> Option<WebCall> {
    Some(WebCall::Fetch {
        url: page_of(url?)?,
    })
}

/// Codex's web search item: a search, by its query or queries; a page it opened, or searched in, by its address.
fn codex_web(input: &Fields) -> Option<WebCall> {
    let action = fields(input.get("action"));
    let said = |key: &str| action.and_then(|action| words(action.get(key)));
    if matches!(said("type"), Some("openPage" | "findInPage")) {
        return fetched(said("url"));
    }
    if let Some(query) = said("query") {
        return search(Some(query));
    }
    let queries = action.and_then(|action| action.get("queries")?.as_array());
    let queries: Vec<&str> = queries
        .into_iter()
        .flatten()
        .filter_map(|one| words(Some(one)))
        .collect();
    if queries.is_empty() {
        search(words(input.get("query")))
    } else {
        search(Some(&queries.join(", ")))
    }
}

/// The web call a tool call is, from what it says it is and its input; none for any other.
pub fn web_call_of(
    kind: Option<ToolKind>,
    input: Option<&Value>,
    meta: Option<&Fields>,
    title: Option<&str>,
) -> Option<WebCall> {
    // Claude Code's updates after the first name the tool again without its input: what the first said stands.
    let input = fields(input)?;
    let query = || search(words(input.get("query")));
    let any = || search(Some(""));
    let url = || fetched(words(input.get("url")));
    match claude_of(meta, "toolName") {
        Some("WebSearch") => return query().or_else(any),
        Some("WebFetch") => return url(),
        _ => {}
    }
    if input.get("type").and_then(Value::as_str) == Some("webSearch") {
        return codex_web(input);
    }
    // OpenCode's search, titled by its tool and of no kind of its own; its fetch is a fetch.
    if title.is_some_and(|title| js::trim(title).to_lowercase() == "websearch") {
        return query().or_else(any);
    }
    // Any other agent's fetch, by the address it reads.
    if kind == Some(ToolKind::Fetch) {
        return url().or_else(query);
    }
    None
}

/// The sub-agent a tool call starts, from what it says it is and its input; none for any other call.
pub fn sub_agent_of(
    title: &str,
    input: Option<&Value>,
    meta: Option<&Fields>,
) -> Option<SubAgentCall> {
    let input = fields(input);
    let said = |key: &str| input.and_then(|input| words(input.get(key)));
    let guessed = |label: Option<&str>| label.is_none().then_some(true);
    let model = said("model").map(str::to_owned);
    // Codex's: the call that spawns one, with what it was asked where it says.
    if title == "spawnAgent" {
        let asked = said("prompt");
        return Some(SubAgentCall {
            label: line(asked.unwrap_or("Sub-agent")),
            guessed: guessed(asked),
            kind: None,
            model,
        });
    }
    // As for a web call: an update without its input says nothing new of what it was asked.
    input?;
    let kind = said("subagent_type");
    let label = said("description").or_else(|| said("prompt"));
    // Claude Code's Task, named Agent in later versions; and any agent's tool that names the kind of sub-agent it starts.
    let starts = matches!(claude_of(meta, "toolName"), Some("Task" | "Agent"));
    if !starts && (kind.is_none() || label.is_none()) {
        return None;
    }
    let titled = if js::trim(title).is_empty() {
        "Sub-agent"
    } else {
        title
    };
    Some(SubAgentCall {
        label: line(label.unwrap_or(titled)),
        guessed: guessed(label),
        kind: kind.map(str::to_owned),
        model,
    })
}

/// The sub-agent's call a tool call is made by, by that call's id, where the agent says (Claude Code).
pub fn parent_of(meta: Option<&Fields>) -> Option<String> {
    claude_of(meta, "parentToolUseId").map(str::to_owned)
}
