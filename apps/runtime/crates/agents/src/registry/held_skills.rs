//! The person's own skills a session isn't given: those the person turned off for its role or its project. Each agent
//! loads them from its own folders, its plugins and the repository, so each is held back in the agent itself, the way that
//! agent documents, as its session starts (`servers/heldSkills.ts` says which version of each was read for it).

use serde_json::{Value, json};

use super::session::HeldSkill;
use crate::json::{Fields, entries};

/// A plugin's skill is Claude Code's: no other agent has one by that name.
fn is_plugins(skill: &HeldSkill) -> bool {
    skill.name.contains(':')
}

/// Each once, in the order it first came.
pub(super) fn once<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut kept: Vec<&str> = Vec::new();
    for name in names {
        if !kept.contains(&name) {
            kept.push(name);
        }
    }
    kept
}

fn fields_of(value: Option<&Value>) -> Fields {
    match value {
        Some(Value::Object(fields)) => fields.clone(),
        // `{ ...list }` is its places' fields.
        Some(Value::Array(all)) => all
            .iter()
            .enumerate()
            .map(|(at, one)| (at.to_string(), one.clone()))
            .collect(),
        _ => Fields::new(),
    }
}

/// Claude Code's session settings with each held skill denied, and those of its own folders off its list.
pub(super) fn claude_holding(settings: &mut Fields, held: &[HeldSkill]) {
    if held.is_empty() {
        return;
    }
    let names = once(held.iter().flat_map(|skill| {
        [Some(skill.name.as_str()), skill.called.as_deref()]
            .into_iter()
            .flatten()
    }));
    if let Some(Value::Array(deny)) = settings
        .get_mut("permissions")
        .and_then(|permissions| permissions.get_mut("deny"))
    {
        deny.extend(names.iter().map(|name| json!(format!("Skill({name})"))));
    }
    let off: Fields = names
        .iter()
        .filter(|name| !name.contains(':'))
        .map(|name| ((*name).to_owned(), json!("off")))
        .collect();
    if !off.is_empty() {
        settings.insert("skillOverrides".to_owned(), Value::Object(off));
    }
}

/// Codex's `CODEX_CONFIG` with each held skill switched off by name, beside what it already says of skills.
pub(super) fn codex_holding(config: &mut Fields, held: &[HeldSkill]) {
    if held.is_empty() {
        return;
    }
    let mut skills = fields_of(config.get("skills"));
    let mut rules = match skills.get("config") {
        Some(Value::Array(rules)) => rules.clone(),
        _ => Vec::new(),
    };
    let names = once(
        held.iter()
            .filter(|skill| !is_plugins(skill))
            .flat_map(|skill| [skill.called.as_deref().unwrap_or(&skill.name), &skill.name]),
    );
    rules.extend(
        names
            .iter()
            .map(|name| json!({ "name": name, "enabled": false })),
    );
    skills.insert("config".to_owned(), Value::Array(rules));
    config.insert("skills".to_owned(), Value::Object(skills));
}

/// OpenCode's config with each held skill denied, globally and for its built-in agents, whose own rules come after.
/// Whether it changed anything.
pub(super) fn open_code_holding(config: &mut Fields, held: &[HeldSkill]) -> bool {
    let ids: Vec<&str> = held
        .iter()
        .filter(|skill| !is_plugins(skill))
        .map(|skill| skill.name.as_str())
        .collect();
    if ids.is_empty() {
        return false;
    }
    let with_skill = |permission: Option<&Value>| {
        let mut own = fields_of(permission);
        // A single word for every skill stays as the first rule, the held ones after it.
        let mut rules = match own.get("skill") {
            Some(word @ Value::String(_)) => Fields::from_iter([("*".to_owned(), word.clone())]),
            others => fields_of(others),
        };
        for id in &ids {
            rules.insert((*id).to_owned(), json!("deny"));
        }
        own.insert("skill".to_owned(), Value::Object(rules));
        Value::Object(own)
    };
    let permission = with_skill(config.get("permission"));
    config.insert("permission".to_owned(), permission);
    let agents = fields_of(config.get("agent"));
    let agents = entries(&agents)
        .into_iter()
        .map(|(name, one)| {
            let mut fields = fields_of(Some(one));
            let permission = with_skill(fields.get("permission"));
            fields.insert("permission".to_owned(), permission);
            (name.to_owned(), Value::Object(fields))
        })
        .collect();
    config.insert("agent".to_owned(), Value::Object(agents));
    true
}
