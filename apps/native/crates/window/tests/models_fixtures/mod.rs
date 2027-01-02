//! What the models' tests stand on: the agents and the models they offer, as the renderer's `tests/fixtures.ts` has them.

#![allow(dead_code)]

use althar_contract::{AgentModels, AgentStatus};
use serde_json::{Value, json};

pub fn status(id: &str, name: &str, sign_in: &str, installed: bool) -> AgentStatus {
    serde_json::from_value(json!({
        "id": id, "name": name, "signIn": sign_in, "login": format!("{id} login"), "version": null,
        "ways": [], "accounts": [], "addsAccounts": true, "guide": null, "installed": installed,
        "kept": false, "download": null, "problem": null
    }))
    .unwrap()
}

/// The agents the fixtures have: Claude Code signed in, Codex not known, OpenCode signed out.
pub fn agents() -> Vec<AgentStatus> {
    vec![
        status("claude-code", "Claude Code", "signed_in", true),
        status("codex", "Codex", "unknown", true),
        status("opencode", "OpenCode", "signed_out", true),
    ]
}

/// Whether the person can pick the agent for work: it is installed here, and not signed out.
pub fn can_pick(agent: &AgentStatus) -> bool {
    agent.installed && agent.sign_in != althar_contract::SignIn::SignedOut
}

pub fn signed_in() -> Vec<AgentStatus> {
    agents().into_iter().filter(can_pick).collect()
}

pub fn efforts(names: &[&str]) -> Vec<Value> {
    names
        .iter()
        .map(|name| json!({ "id": name.to_lowercase().replace(' ', "-"), "name": name }))
        .collect()
}

pub fn plain(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "description": null, "efforts": [], "effort": null })
}

pub fn offering(id: &str, name: &str, description: Option<&str>, levels: &[&str]) -> Value {
    json!({ "id": id, "name": name, "description": description, "efforts": efforts(levels), "effort": "medium" })
}

pub fn offered(value: Value) -> AgentModels {
    serde_json::from_value(value).unwrap()
}

/// What the agents offer: Claude Code's own default first, Codex's models by id, OpenCode still being asked.
pub fn models() -> Vec<AgentModels> {
    let levels = ["Low", "Medium", "High"];
    vec![
        offered(json!({
            "agentId": "claude-code",
            "models": [
                offering("default", "Default (recommended)", Some("Opus for complex work"), &levels),
                offering("opus", "Opus", None, &levels),
                offering("sonnet", "Sonnet", Some("For everyday tasks"), &levels),
            ],
            "model": "default", "effort": "medium", "defaults": [], "blocked": [], "probing": false, "images": true
        })),
        offered(json!({
            "agentId": "codex",
            "models": [
                offering("gpt-5.2-codex", "gpt-5.2-codex", None, &["Low", "Medium", "High", "Extra high"]),
                offering("gpt-5.2", "gpt-5.2", None, &["Low", "Medium", "High", "Extra high"]),
            ],
            "model": "gpt-5.2-codex", "effort": "medium", "defaults": [], "blocked": [], "probing": false, "images": false
        })),
        offered(json!({
            "agentId": "opencode", "models": [], "model": null, "effort": null, "defaults": [],
            "blocked": [], "probing": true, "images": null
        })),
    ]
}

pub fn opencode_models(list: Vec<Value>) -> AgentModels {
    offered(json!({
        "agentId": "opencode", "models": list, "model": null, "effort": null, "defaults": [],
        "blocked": [], "probing": false, "images": true
    }))
}

pub fn with(first: &[AgentModels], more: AgentModels) -> Vec<AgentModels> {
    first.iter().cloned().chain([more]).collect()
}
