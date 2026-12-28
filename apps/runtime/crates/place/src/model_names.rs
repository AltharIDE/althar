//! How a model is named where several agents' models meet (packages/contracts/src/agents/models.ts): each agent names its
//! models for its own app, so a name can lean on what that app shows around it.

use althar_kit::js::{patterns, slice_to, trim};

patterns! {
    DEFAULT = any_case(r"^default\b");
    FAMILY = any_case(r"^([a-z]+)-\d");
    STARTS_AT_A_VERSION = new(r"^\d");
}

/// The family an agent leaves out of its models' names.
fn left_out(agent_id: &str) -> Option<&'static str> {
    (agent_id == "claude-code").then_some("Claude")
}

/// The family a name leaves out, from the model's id, with what stands between them: three letters are its initials.
fn family_of(id: &str) -> Option<String> {
    let last = id.rsplit('/').next().unwrap_or(id);
    let [_, family] = FAMILY.exec::<2>(last)?;
    let family = family?;
    if family.len() <= 3 {
        return Some(format!("{}-", family.to_uppercase()));
    }
    let (first, rest) = family.split_at(1);
    Some(format!("{}{rest} ", first.to_uppercase()))
}

/// A model as people know it, in a list of one agent's models or of every model Althar can use: its family back where the
/// agent leaves it out, without the provider an agent puts before it, and an agent's own default by whose it is.
pub fn known_model_name(agent: (&str, &str), model: (&str, &str)) -> String {
    let (agent_id, agent_name) = agent;
    let (id, called) = model;
    let name = if DEFAULT.test(called) {
        format!("{agent_name} default")
    } else {
        let name = trim(called.split_once('/').map_or(called, |(_, name)| name));
        let family = STARTS_AT_A_VERSION.test(name).then(|| family_of(id));
        format!("{}{name}", family.flatten().unwrap_or_default())
    };
    match left_out(agent_id) {
        Some(family) if !starts_with(&name, family) => format!("{family} {name}"),
        _ => name,
    }
}

fn starts_with(name: &str, family: &str) -> bool {
    slice_to(name, family.len()).eq_ignore_ascii_case(family)
}
