//! What Althar needs to know of Claude Code and Codex to say a part of the person's own setup won't load where the agent
//! doesn't say so itself (docs/decisions/the-persons-setup.md, "When part of it doesn't load"): the tool names a hook
//! matcher can name, and whether Codex can read a `config.toml`.

use std::sync::LazyLock;

use althar_kit::js;
use serde::Deserialize;

/// Claude Code's own names.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClaudeNames {
    /// Its built-in tools as hook matchers name them, those of before it still accepts among them. The list isn't complete,
    /// so a name not on it is only judged when it is close to one that is.
    pub tools: Vec<String>,
    /// The hook events whose matcher names a tool.
    pub tool_hook_events: Vec<String>,
}

/// Claude Code's own names, as `packages/provider-adapters/tests/vectors/serverVectors.test.ts` writes them.
pub static CLAUDE_NAMES: LazyLock<ClaudeNames> =
    LazyLock::new(|| serde_json::from_str(include_str!("claudeNames.json")).unwrap_or_default());

/// Why a `config.toml` can't be read, in the parser's words; none where it can.
pub fn toml_problem(text: &str) -> Option<String> {
    let error = toml::from_str::<toml::Table>(text).err()?;
    let first = error.message().split('\n').next().unwrap_or_default();
    let why = js::trim(first);
    Some(format!("Invalid TOML document: {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_claude_codes_names() {
        assert!(CLAUDE_NAMES.tools.iter().any(|name| name == "Bash"));
        assert!(!CLAUDE_NAMES.tool_hook_events.is_empty());
    }

    #[test]
    fn says_why_on_one_line() {
        assert_eq!(
            toml_problem("model = \"o3\"\n[features]\nweb = true\n"),
            None
        );
        let why = toml_problem("model = \"o3\"\n[features\n").expect("a problem");
        assert!(
            why.starts_with("Invalid TOML document: ") && !why.contains('\n'),
            "{why}"
        );
        assert!(why.len() > "Invalid TOML document: ".len());
    }
}
