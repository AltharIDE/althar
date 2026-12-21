//! How a model is named where several agents' models meet (`@althar/contracts`' `agents/models.ts`, which the renderer
//! reads and the contract's generated types don't carry): the window's pickers, and what Althar says in a thread when
//! work moves to another agent. Each agent names its models for its own app, so a name can lean on what that app shows
//! around it.

use std::sync::OnceLock;

use althar_contract::AgentModelsModel;
use althar_words::words;
use regex::Regex;

fn pattern(cell: &'static OnceLock<Regex>, source: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(source).expect("a pattern that reads"))
}

/// An agent's own default, as it names it ("Default (recommended)"), or an agent whose models aren't known.
pub fn agent_default_name(agent: &str) -> String {
    words().errors.work.agent_default(agent)
}

/// The family a name leaves out, from the model's id: `GPT-` for gpt-6-sol, which its agent calls "6 Sol".
fn family_of(id: &str) -> Option<String> {
    static FAMILY: OnceLock<Regex> = OnceLock::new();
    let bare = id.rsplit_once('/').map_or(id, |(_, bare)| bare);
    let family = pattern(&FAMILY, r"(?i)^([a-z]+)-\d")
        .captures(bare)?
        .get(1)?
        .as_str();
    if family.chars().count() <= 3 {
        Some(format!("{}-", family.to_uppercase()))
    } else {
        let mut chars = family.chars();
        let first = chars.next()?;
        Some(format!("{}{} ", first.to_uppercase(), chars.as_str()))
    }
}

/// A model's name among every agent's models, and the provider its agent puts before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub provider: Option<String>,
}

/// An agent's own default among its models ("Default (recommended)"), which stands for another of them.
pub fn is_agent_default(name: &str) -> bool {
    static DEFAULT: OnceLock<Regex> = OnceLock::new();
    pattern(&DEFAULT, r"(?i)^default\b").is_match(name)
}

/// A model's name among every agent's models: what an agent calls its own default says whose it is, a provider before a
/// slash ("OpenCode Zen/Big Pickle") is kept apart, and a name that starts at the version has its family back.
pub fn model_name(agent_name: &str, id: &str, name: &str) -> Named {
    if is_agent_default(name) {
        return Named {
            name: agent_default_name(agent_name),
            provider: None,
        };
    }
    let slash = name.find('/');
    let provider = slash
        .filter(|at| *at > 0)
        .map(|at| name[..at].trim().to_owned());
    let name = name[slash.map_or(0, |at| at + 1)..].trim();
    let family = name
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_digit())
        .then(|| family_of(id))
        .flatten();
    Named {
        name: match family {
            Some(family) => format!("{family}{name}"),
            None => name.to_owned(),
        },
        provider,
    }
}

/// The family an agent leaves out of its models' names: Claude Code calls Claude Sonnet 5.5 "Sonnet 5.5".
fn family_left_out(agent_id: &str) -> Option<&'static str> {
    (agent_id == "claude-code").then_some("Claude")
}

/// A model as people know it, in a list of one agent's models or of every model Althar can use: its family back where
/// the agent leaves it out ("Claude Sonnet 5.5", "GPT-6 Astra"), without the provider an agent like OpenCode puts before
/// it ("GLM-5.3").
pub fn known_model_name(agent_id: &str, agent_name: &str, id: &str, name: &str) -> String {
    let name = model_name(agent_name, id, name).name;
    match family_left_out(agent_id) {
        Some(family) if !name.to_lowercase().starts_with(&family.to_lowercase()) => {
            format!("{family} {name}")
        }
        _ => name,
    }
}

/// The model an agent's own default stands for, by the name its line gives it ("Opus 5.5"); the id given where it isn't
/// the default, and None where the default names none of the agent's models.
pub fn stands_for(models: &[AgentModelsModel], id: Option<&str>) -> Option<String> {
    let Some(model) = models.iter().find(|one| Some(one.id.as_str()) == id) else {
        return id.map(str::to_owned);
    };
    if !is_agent_default(&model.name) {
        return id.map(str::to_owned);
    }
    models
        .iter()
        .find(|one| !is_agent_default(&one.name) && Some(&one.name) == model.description.as_ref())
        .map(|one| one.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_back_a_family_a_name_leaves_out() {
        assert_eq!(model_name("Codex", "gpt-6-sol", "6 Sol").name, "GPT-6 Sol");
        assert_eq!(
            model_name("OpenCode", "gemini-3-pro", "3 Pro").name,
            "Gemini 3 Pro"
        );
        assert_eq!(model_name("OpenCode", "v2", "2").name, "2");
    }

    #[test]
    fn keeps_a_provider_apart() {
        let named = model_name("OpenCode", "opencode/big-pickle", "OpenCode Zen/Big Pickle");
        assert_eq!(named.name, "Big Pickle");
        assert_eq!(named.provider.as_deref(), Some("OpenCode Zen"));
    }

    #[test]
    fn an_agents_own_default_says_whose_it_is() {
        assert!(is_agent_default("Default (recommended)"));
        assert!(!is_agent_default("Defaulted"));
        assert_eq!(
            model_name("Claude Code", "default", "Default (recommended)").name,
            "Claude Code default"
        );
        assert_eq!(
            known_model_name("claude-code", "Claude Code", "sonnet", "Sonnet"),
            "Claude Sonnet"
        );
    }
}
