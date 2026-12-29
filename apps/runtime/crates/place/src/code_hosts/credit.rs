//! Who agents are on a code host, by the names they credit themselves with (packages/runtime/src/connections/codeHosts/
//! credit.ts). So far only how an account is told an agent's; crediting commits comes with pushing them.

use althar_kit::js::{patterns, trim};

/// How agents and models name themselves in credit lines: a line's name starts with one.
const AGENT_NAMES: [&str; 27] = [
    "althar",
    "amp",
    "aider",
    "augment",
    "chatgpt",
    "claude",
    "cline",
    "codex",
    "copilot",
    "cursor",
    "devin",
    "droid",
    "gemini",
    "github copilot",
    "glm",
    "goose",
    "gpt",
    "grok",
    "jules",
    "junie",
    "kimi",
    "kiro",
    "openai",
    "opencode",
    "qwen",
    "roo",
    "windsurf",
];

/// Agents' own GitHub accounts, which aren't bots by name: Copilot's.
pub const AGENT_LOGINS: [&str; 5] = [
    "copilot",
    "claude",
    "codex",
    "cursoragent",
    "devin-ai-integration",
];

patterns! {
    BETWEEN_WORDS = new(r"[-_\s]+");
}

/// A bot named for the agent it is: `google-labs-jules[bot]`, `copilot-swe-agent[bot]`; not `campaign-roomba[bot]`.
pub fn agent_bot(name: &str) -> bool {
    let said = trim(name).to_lowercase();
    let Some(bare) = said.strip_suffix("[bot]") else {
        return false;
    };
    let words = BETWEEN_WORDS.replace_all(bare, " ");
    words.split(' ').any(|word| AGENT_NAMES.contains(&word))
}
