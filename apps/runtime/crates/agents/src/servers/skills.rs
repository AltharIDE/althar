//! The person's own skills, passed through rather than managed: each agent finds them where it always does, and Althar only
//! says what it saw (DEV-188). Claude Code's and Codex's adapters read Althar as a JetBrains AIR client, and tell one each
//! skill's `SKILL.md` among its commands, and Claude Code which one a call loads.

use althar_kit::js::{self, patterns};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::{Fields, fields, filled};

/// A skill an agent could see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenSkill {
    /// The name it goes by.
    pub name: String,
    /// Its `SKILL.md`.
    pub path: String,
}

/// One of the commands an agent says it has, as the composer's `/` lists it (DEV-276): one of the person's skills, a skill
/// an MCP server offers (`server:skill`, as the agent names it), or a command of the agent's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCommand {
    /// What the person picks it by, without the `/` or Codex's `$`.
    pub name: String,
    /// How a message names it to this agent: `/name`, or Codex's `$name` for a skill.
    pub said: String,
    /// What it does, in a line, where the agent says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// A skill, rather than a command of the agent's own.
    pub skill: bool,
}

patterns! {
    /// Codex's own, which it unpacks into its home: not the person's, nor the repository's.
    AGENTS_OWN = new(r"[/\\]skills[/\\]\.system[/\\]");
}

/// What a payload says to a JetBrains AIR client.
pub(crate) fn air_of(meta: Option<&Fields>) -> Option<&Fields> {
    fields(fields(meta?.get("jetbrains"))?.get("air"))
}

fn skill_path(meta: Option<&Fields>) -> Option<&str> {
    air_of(meta)?.get("skillPath")?.as_str()
}

/// The skills among an agent's commands, each by its name and its `_meta`, where it says which are: the name without
/// Codex's `$`. None where none says so, as for an agent that doesn't, whose commands say nothing of what it could see.
pub fn skills_among<'a>(
    commands: impl IntoIterator<Item = (&'a str, Option<&'a Fields>)>,
) -> Option<Vec<SeenSkill>> {
    let mut seen: Vec<SeenSkill> = commands
        .into_iter()
        .filter_map(|(name, meta)| {
            Some(SeenSkill {
                path: skill_path(meta)?.to_owned(),
                name: name.strip_prefix('$').unwrap_or(name).to_owned(),
            })
        })
        .collect();
    if seen.is_empty() {
        return None;
    }
    seen.retain(|skill| !AGENTS_OWN.test(&skill.path));
    Some(seen)
}

/// Every command an agent says it has, each by its name, its description and its `_meta`, skills and its own alike, as it
/// names them: a skill where it says its file or that it is one, or names it with Codex's `$`. Nothing of Althar's.
pub fn commands_among<'a>(
    commands: impl IntoIterator<Item = (&'a str, Option<&'a str>, Option<&'a Fields>)>,
) -> Vec<AgentCommand> {
    commands
        .into_iter()
        .filter_map(|(said, description, meta)| {
            let name = js::trim(said.strip_prefix(['$', '/']).unwrap_or(said));
            if name.is_empty() {
                return None;
            }
            let dollar = said.starts_with('$');
            let kind = air_of(meta).and_then(|air| air.get("kind"));
            Some(AgentCommand {
                name: name.to_owned(),
                said: format!("{}{name}", if dollar { '$' } else { '/' }),
                description: description
                    .map(js::trim)
                    .filter(|description| !description.is_empty())
                    .map(str::to_owned),
                skill: dollar
                    || skill_path(meta).is_some()
                    || kind.and_then(Value::as_str) == Some("skill"),
            })
        })
        .collect()
}

/// The skill a tool call says it loads: Claude Code's by its `_meta`; OpenCode's by its title, `name` in 1.x and `id` in
/// 2.x.
pub fn skill_loaded_by(
    title: Option<&str>,
    input: Option<&Value>,
    meta: Option<&Fields>,
) -> Option<String> {
    let named = air_of(meta).and_then(|air| fields(air.get("skill")));
    if let Some(named) = filled(named.and_then(|skill| skill.get("name"))) {
        return Some(named.to_owned());
    }
    let title = title?;
    if let Some(loaded) = title.strip_prefix("Loaded skill: ") {
        return Some(loaded.to_owned());
    }
    if title != "skill" {
        return None;
    }
    let input = fields(input)?;
    let name = input.get("name").filter(|name| !name.is_null());
    filled(name.or_else(|| input.get("id"))).map(str::to_owned)
}
