//! The scripted fake agent (packages/provider-adapters/src/testing/fakeAgentMain.ts) under the registry's ids and names, a
//! process as any other, as the TypeScript's harness has it (`definition`, apps/desktop/src/runtime/fakeAgents.ts): what
//! the registry says of Claude Code and of Codex stays, but for how they are started, asked and signed in. The one there is,
//! for this crate's tests and for the conformance harness's runtime.

use std::path::Path;

use althar_agents::registry::{Agent, Entry, Registry};
use althar_agents::system::Variables;
use serde_json::{Value, json};

/// What starts the fake agent.
pub struct Program {
    pub command: String,
    pub args: Vec<String>,
    pub env: Variables,
    /// The variables it is given of this process's own.
    pub inherit: Vec<String>,
}

/// Claude Code and Codex, each `program`, with their usual folders under `homes`, so nothing of the person's is read or
/// linked.
pub fn scripted(
    registry: &Registry,
    program: &Program,
    homes: &Path,
) -> Result<Vec<Agent>, serde_json::Error> {
    let real = ["claude-code", "codex"].into_iter();
    real.filter_map(|id| registry.get(id))
        .map(|real| Ok(registry.agent(entry_of(real, program, homes)?)))
        .collect()
}

/// One of them, `program`, as the registry's entry of it is told: what the registry says of the agent but for how it is
/// started, asked and signed in.
pub fn entry_of(real: &Entry, program: &Program, homes: &Path) -> Result<Entry, serde_json::Error> {
    let mut entry = serde_json::to_value(real)?;
    let usual = homes.join(&real.id);
    let status = if cfg!(windows) {
        json!({ "command": "cmd", "args": ["/c", "exit 0"] })
    } else {
        json!({ "command": "true", "args": [] })
    };
    let said = json!({
        "launch": {
            "command": program.command,
            "args": program.args,
            "env": program.env,
            "inheritEnv": program.inherit,
        },
        "modes": { "ask": "ask", "readOnly": "read-only", "reader": "read-only" },
        "options": { "mode": "mode", "model": "model", "effort": "effort" },
        // Signed in to a plan, as a scripted agent has nothing to ask.
        "signIn": {
            "status": status,
            "read": { "always": true },
            "paidBy": { "always": "plan" },
            "login": entry["signIn"]["login"],
        },
        "home": {
            "variable": "ALTHAR_FAKE_HOME",
            "usual": { "else": usual.to_string_lossy() },
            "shared": { "only": [] },
        },
        "permissions": {
            "rejectAndContinue": ["decline"],
            "rejectAndStop": ["cancel"],
            "carryOn": "decline",
            "allowScopes": { "allow_once": "once" },
        },
        "permissionJudge": { "sessionMeta": { "fake": { "tools": [] } } },
    });
    if let (Value::Object(entry), Value::Object(said)) = (&mut entry, said) {
        // Its commands run in no sandbox, as it starts none, and its service is nobody's to ask.
        entry.remove("service");
        entry.remove("holds");
        entry.extend(said);
    }
    serde_json::from_value(entry)
}
