//! What a call to one of the person's MCP servers does (ADR-097, "MCP calls and the irreversible list"): whether it only
//! reads or acts on the outside world, and where it acts, whether it is one of the kinds that can't be undone, which ask
//! the person: merging or publishing, speaking for them, or losing work and history. Read by the tool's name and
//! arguments: the servers people use for their hosts and trackers (GitHub's, GitLab's, Linear's, Atlassian's) name their
//! tools plainly, and any server's name for a merge, a release, a deletion or a post says so too. A general `graphql` or
//! `api` tool is read by its mutation or method. What a name doesn't say goes ahead, as an unreadable command does.

use serde::Serialize;

use crate::js::{self, pattern::patterns};
use crate::json::{Json, Object};
use crate::request::{McpCall, mcp_arguments};

patterns! {
    DIGITS = new(r"^\d+$");
    ISSUE_KEY = new(r"^[A-Z][A-Z0-9]+-\d+$");
    /// A GraphQL mutation's first field.
    MUTATION = new(r"\bmutation\b[^{]*\{\s*([A-Za-z_]+)");
}

/// The kinds of what can't be undone that an MCP call can be, as Rules lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum McpKind {
    /// It loses work or history.
    History,
    /// It merges or publishes.
    Publish,
    /// It speaks for the person.
    Speak,
}

/// What one MCP call does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct McpAct {
    /// The server it calls.
    pub server: String,
    /// The tool it calls.
    pub tool: String,
    /// It changes something outside: posts, merges, moves an issue. A read doesn't.
    pub acts: bool,
    /// One of the kinds that can't be undone, which asks the person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<McpKind>,
    /// The action, as a button says it: Merge #635.
    pub verb: String,
    /// What it did, once done: Merged #635.
    pub done: String,
    /// What can't be taken back, in one line, for one of the kinds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stays: Option<String>,
    /// The words it would post, for one that speaks for the person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
}

/// The first of some fields that says something, as text.
fn string_of(input: Option<&Object>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| match input?.get(key)? {
        Json::String(text) => match js::trim(text) {
            "" => None,
            text => Some(text.to_owned()),
        },
        Json::Number(number) => Some(ryu_js::Buffer::new().format(*number).to_owned()),
        _ => None,
    })
}

/// What it acts on, as people name it: #635, DEV-188, or nothing.
fn target_of(input: Option<&Object>) -> Option<String> {
    let numbers = [
        "pull_number",
        "pullNumber",
        "pr_number",
        "prNumber",
        "issue_number",
        "issueNumber",
        "number",
        "iid",
    ];
    if let Some(number) = string_of(input, &numbers).filter(|number| DIGITS.test(number)) {
        return Some(format!("#{number}"));
    }
    string_of(
        input,
        &["identifier", "issueId", "issue_id", "issueKey", "key", "id"],
    )
    .filter(|key| ISSUE_KEY.test(key))
}

/// The tool's name as words: `create_pull_request_review` is create pull request review.
fn words_in_name(tool: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(tool.len());
    let mut before = ' ';
    for c in tool.chars() {
        if before.is_ascii_lowercase() && c.is_ascii_uppercase() {
            spaced.push(' ');
        }
        spaced.push(c);
        before = c;
    }
    spaced
        .to_lowercase()
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

const READS: [&str; 18] = [
    "get",
    "list",
    "search",
    "read",
    "fetch",
    "find",
    "query",
    "describe",
    "view",
    "show",
    "download",
    "lookup",
    "resolve",
    "snapshot",
    "screenshot",
    "take",
    "navigate",
    "check",
];
const MERGES: [&str; 3] = ["merge", "automerge", "enqueue"];
const PUBLISHES: [&str; 7] = [
    "publish",
    "release",
    "deploy",
    "tag",
    "unpublish",
    "destroy",
    "teardown",
];
const POSTS: [&str; 12] = [
    "comment", "comments", "review", "reply", "post", "send", "message", "email", "mail", "chat",
    "notify", "dm",
];
const DELETES: [&str; 6] = ["delete", "remove", "force", "reset", "archive", "purge"];
/// What a delete or remove takes from the code itself, as opposed to a label or an assignee.
const HISTORY: [&str; 9] = [
    "branch",
    "ref",
    "repository",
    "repo",
    "tag",
    "file",
    "files",
    "commit",
    "project",
];
const DEFAULT_BRANCHES: [&str; 4] = ["main", "master", "trunk", "develop"];

/// Words with their first letter in upper case: a name's words are ASCII.
fn capital(words: &str) -> String {
    let mut out = words.to_owned();
    if let Some(first) = out.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    out
}

/// A general call (`graphql`, `api`) read by what it sends: a mutation's name, or a method and path. None where it says neither.
fn general_of(input: Option<&Object>) -> Option<Vec<String>> {
    if let Some(query) = string_of(input, &["query", "mutation"]) {
        let mutation = MUTATION.exec::<2>(&query).and_then(|[_, name]| name);
        return Some(mutation.map_or_else(Vec::new, |name| {
            let mut words = vec!["act".to_owned()];
            words.extend(words_in_name(name));
            words
        }));
    }
    let method = string_of(input, &["method"])?.to_uppercase();
    if method == "GET" || method == "HEAD" {
        return Some(Vec::new());
    }
    let path = string_of(input, &["path", "endpoint", "url"]).unwrap_or_default();
    let words = words_in_name(&path);
    let deletes = (method == "DELETE").then_some("delete");
    let merges = words.iter().any(|word| word == "merge").then_some("merge");
    Some(
        ["act"]
            .into_iter()
            .chain(deletes)
            .chain(merges)
            .map(str::to_owned)
            .chain(words.iter().cloned())
            .collect(),
    )
}

/// What one MCP call does, read by its server's tool and arguments: those inside the call Codex's bridge gives as its input too.
pub fn mcp_act_of(call: &McpCall, raw_input: Option<&Json>) -> McpAct {
    let input = mcp_arguments(raw_input).and_then(Json::object);
    let name = words_in_name(&call.tool);
    let general = match name.as_slice() {
        [only] if only == "graphql" || only == "api" => general_of(input),
        _ => None,
    };
    let is_general = general.is_some();
    let words = general.unwrap_or(name);
    let target = target_of(input);
    let on = target
        .as_ref()
        .map_or_else(String::new, |target| format!(" {target}"));
    let act = |kind: Option<McpKind>, verb: String, done: String, stays: Option<String>| McpAct {
        server: call.server.clone(),
        tool: call.tool.clone(),
        acts: true,
        kind,
        verb,
        done,
        stays,
        words: None,
    };
    let first = js::word(&words, 0);
    // A browser's tools act on a page on this computer, which nothing outside sees.
    let reads = if is_general {
        words.is_empty()
    } else {
        first == "browser" || READS.contains(&first)
    };
    let said = capital(&words.join(" "));
    if reads {
        return McpAct {
            acts: false,
            ..act(None, said.clone(), said, None)
        };
    }
    let any = |of: &[&str]| words.iter().find(|word| of.contains(&word.as_str()));
    let has = |word: &str| words.iter().any(|each| each == word);
    if any(&MERGES).is_some() {
        let base = string_of(input, &["base", "base_branch", "into"]);
        return act(
            Some(McpKind::Publish),
            format!("Merge{on}"),
            format!("Merged{on}"),
            Some(format!(
                "Its commits stay in {}’s history; only a revert takes them out.",
                base.as_deref().unwrap_or("the base branch")
            )),
        );
    }
    if let Some(publishes) = any(&PUBLISHES).filter(|_| !has("draft")) {
        return act(
            Some(McpKind::Publish),
            capital(publishes) + &on,
            said + &on,
            Some("It reaches everyone at once, and what went out stays out.".to_owned()),
        );
    }
    let plain = said + &on;
    if any(&DELETES).is_some() && any(&HISTORY).is_some() {
        return act(
            Some(McpKind::History),
            plain.clone(),
            plain,
            Some("What it takes away is gone for everyone who shares it.".to_owned()),
        );
    }
    let branch = string_of(input, &["branch", "ref"])
        .filter(|branch| DEFAULT_BRANCHES.contains(&branch.as_str()));
    if let Some(branch) = branch.filter(|_| has("push") || has("file") || has("files")) {
        return act(
            Some(McpKind::History),
            format!("Push to {branch}"),
            format!("Pushed to {branch}"),
            Some(format!(
                "It’s in {branch}’s history at once; only a revert takes it out."
            )),
        );
    }
    // A draft, or a review still pending, is no one's to read yet: it posts when submitted.
    let unsent = has("draft") || (has("pending") && !has("submit"));
    if any(&POSTS).is_some() && !unsent {
        let (verb, done) = match &target {
            None => ("Post it".to_owned(), "Posted".to_owned()),
            Some(target) => (format!("Post on {target}"), format!("Posted on {target}")),
        };
        return McpAct {
            words: string_of(
                input,
                &["body", "text", "message", "comment", "content", "markdown"],
            ),
            ..act(
                Some(McpKind::Speak),
                verb,
                done,
                Some("Everyone watching it is told at once; it can’t be called back.".to_owned()),
            )
        };
    }
    act(None, plain.clone(), plain, None)
}
