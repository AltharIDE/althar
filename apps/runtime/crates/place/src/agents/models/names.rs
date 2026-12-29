//! How a model is named where several agents' models meet (packages/contracts/src/agents/models.ts): the window's pickers, and
//! what Althar says in a thread when work moves to another agent. Each agent names its models for its own app, so a name can
//! lean on what that app shows around it.

use althar_kit::js;

/// One of an agent's models, by its id there and the agent's name for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Named<'a> {
    /// The agent's id for it.
    pub id: &'a str,
    /// The agent's name for it.
    pub name: &'a str,
}

/// The id's last part, without the provider before it: `opencode-go/glm-5.3` is `glm-5.3`.
pub fn tail_of(id: &str) -> &str {
    id.rsplit_once('/').map_or(id, |(_, tail)| tail)
}

/// An agent's own default among its models ("Default (recommended)"), which stands for another of them.
pub fn is_agent_default(name: &str) -> bool {
    let opens = name
        .get(..7)
        .is_some_and(|word| word.eq_ignore_ascii_case("default"));
    let after = name.as_bytes().get(7);
    opens && after.is_none_or(|next| !next.is_ascii_alphanumeric() && *next != b'_')
}

/// The family a name leaves out, from the model's id: `GPT-` for gpt-6-sol, which its agent calls "6 Sol".
fn family_of(id: &str) -> Option<String> {
    let tail = tail_of(id);
    let (family, version) = tail.split_once('-')?;
    let letters = !family.is_empty() && family.bytes().all(|byte| byte.is_ascii_alphabetic());
    if !letters || !version.starts_with(|first: char| first.is_ascii_digit()) {
        return None;
    }
    Some(if family.len() <= 3 {
        format!("{}-", family.to_ascii_uppercase())
    } else {
        format!("{}{} ", family[..1].to_ascii_uppercase(), &family[1..])
    })
}

/// A model's name among every agent's models: what an agent calls its own default says whose it is, a provider before a slash
/// ("OpenCode Zen/Big Pickle") is left out, and a name that starts at the version has its family back.
pub fn model_name(agent_name: &str, model: Named<'_>) -> String {
    if is_agent_default(model.name) {
        return format!("{agent_name} default");
    }
    let name = model
        .name
        .split_once('/')
        .map_or(model.name, |(_, name)| name);
    let name = js::trim(name);
    let versioned = name.starts_with(|first: char| first.is_ascii_digit());
    let family = versioned.then(|| family_of(model.id)).flatten();
    format!("{}{name}", family.unwrap_or_default())
}

/// A model as people know it, in a list of one agent's models or of every model Althar can use: its family back where the
/// agent leaves it out ("Claude Sonnet 5.5", "GPT-6 Astra"), without the provider an agent like OpenCode puts before it
/// ("GLM-5.3").
pub fn known_model_name(agent: Named<'_>, model: Named<'_>) -> String {
    let name = model_name(agent.name, model);
    // The family Claude Code leaves out of its models' names: it calls Claude Sonnet 5.5 "Sonnet 5.5".
    let family = (agent.id == "claude-code").then_some("Claude");
    match family {
        Some(family) if !name.to_lowercase().starts_with(&family.to_lowercase()) => {
            format!("{family} {name}")
        }
        _ => name,
    }
}
