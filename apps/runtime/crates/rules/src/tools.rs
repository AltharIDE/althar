//! What a tool call says to the person (packages/contracts/src/words/toolWords.ts): an agent names an MCP tool
//! `mcp__<server>__<tool>` or `mcp.<server>.<tool>`, a name for the agent, never for the screen. Althar's own tools read
//! from a table, `toolNames.json`, which the TypeScript writes from @althar/words' (apps/runtime/compare/vectors.test.ts);
//! any other's reads from its own name.

use std::collections::HashMap;
use std::sync::LazyLock;

use althar_kit::js;

#[derive(serde::Deserialize)]
struct Named {
    name: String,
    output: String,
}

static ALTHAR: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let named: Vec<Named> = serde_json::from_str(include_str!("toolNames.json"))
        .unwrap_or_else(|error| panic!("the table of tools isn't JSON: {error}"));
    named
        .into_iter()
        .map(|one| (one.name, one.output))
        .collect()
});

/// An MCP tool's server and tool, from the name an agent gives it (`mcpNameOf`); none for any other name.
pub fn mcp_name_of(name: &str) -> Option<(&str, &str)> {
    let trimmed = js::trim(name);
    let (server, tool) = if let Some(rest) = trimmed.strip_prefix("mcp__") {
        // Past the first character, so a server's own leading `__` isn't the end of its name.
        let from = rest.chars().next()?.len_utf8();
        let at = from + rest.get(from..)?.find("__")?;
        (&rest[..at], &rest[at + 2..])
    } else {
        trimmed.strip_prefix("mcp.")?.split_once('.')?
    };
    let made_of = |text: &str, also: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || also.contains(c))
    };
    (made_of(server, "_-") && made_of(tool, "_.-")).then_some((server, tool))
}

/// A tool's own name as a phrase: `create_pull_request_review` is "Create pull request review".
fn phrase_of_name(tool: &str) -> String {
    let mut spaced = String::with_capacity(tool.len());
    let mut before = None;
    for character in tool.chars() {
        let lower = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        if character.is_ascii_uppercase() && before.is_some_and(lower) {
            spaced.push(' ');
        }
        spaced.push(character);
        before = Some(character);
    }
    let lowered = spaced.to_lowercase();
    let parts: Vec<&str> = lowered
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|part| !part.is_empty())
        .collect();
    let mut phrase = parts.join(" ");
    match phrase.get_mut(..1) {
        Some(first) => first.make_ascii_uppercase(),
        None => return "Use a tool".to_owned(),
    }
    phrase
}

/// The phrase for a tool of a server: Althar's own from its table, any other from its name.
pub fn phrase_of(server: &str, tool: &str) -> String {
    let own = server
        .eq_ignore_ascii_case("althar")
        .then(|| ALTHAR.get(tool))
        .flatten();
    own.cloned().unwrap_or_else(|| phrase_of_name(tool))
}

/// A title that is an MCP tool's raw name, said in plain words; any other title, as it is (`plainTitle`).
pub fn plain_title(title: &str) -> String {
    if let Some((server, tool)) = mcp_name_of(title) {
        return phrase_of(server, tool);
    }
    // Codex says Althar's own tools by the server, `althar.propose_plan`; OpenCode as `althar_propose_plan`.
    let trimmed = js::trim(title);
    let own = trimmed
        .get(..6)
        .filter(|start| start.eq_ignore_ascii_case("althar"))
        .and_then(|_| trimmed[6..].strip_prefix(['.', ':', '/', '_']))
        .filter(|tool| !tool.is_empty() && !tool.contains(['\n', '\r', '\u{2028}', '\u{2029}']));
    match own {
        Some(tool) => phrase_of("althar", tool),
        None => title.to_owned(),
    }
}
