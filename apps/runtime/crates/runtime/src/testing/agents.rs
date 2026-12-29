//! The harness's agents, in place of this computer's (apps/desktop/src/runtime/fakeAgents.ts): Claude Code and Codex by
//! their own ids and names, each the scripted fake agent's program, which takes what it says from the harness's socket.
//! Whatever else the registry says of them stays, so what is shown of them is what is shown of the real ones.

use std::path::Path;
use std::sync::Arc;

use althar_agents::registry::{Agent, Registry};
use althar_agents::system::Variables;
use althar_agents::usage::{CredentialsRead, EndpointRead, UsageAccount, UsageRead};
use althar_rt_place::agents::accounts::usage::{Sources, UsageSources};
use althar_rt_store::ReadError;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

/// The harness's agents, as its environment names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fakes {
    /// The program each is (`ALTHAR_FAKE_AGENT`).
    program: String,
}

impl Fakes {
    /// Them, where the harness starts the runtime with them.
    pub fn read(text: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let faked = text("ALTHAR_FAKE_AGENTS").as_deref() == Some("1");
        let program = text("ALTHAR_FAKE_AGENT")?;
        faked.then_some(Self { program })
    }

    /// Claude Code and Codex, as the harness's program plays them. Their usual folder is the harness's, so nothing of the
    /// person's is read or linked; their commands run in no sandbox, as a scripted agent starts none.
    pub fn agents(&self, registry: &Registry, profile: &Path) -> Result<Vec<Agent>, ReadError> {
        let unreadable = |error| ReadError::unreadable("the harness's agents", error);
        let mut agents = Vec::new();
        for id in ["claude-code", "codex"] {
            let Some(real) = registry.get(id) else {
                continue;
            };
            let mut entry = serde_json::to_value(real.entry()).map_err(unreadable)?;
            self.play(&mut entry, id, profile);
            agents.push(registry.agent(serde_json::from_value(entry).map_err(unreadable)?));
        }
        Ok(agents)
    }

    fn play(&self, entry: &mut Value, id: &str, profile: &Path) {
        let usual = profile.join("fake-homes").join(id);
        let status = if cfg!(windows) {
            json!({ "command": "cmd", "args": ["/c", "exit 0"] })
        } else {
            json!({ "command": "true", "args": [] })
        };
        let sign_in = json!({
            "status": status,
            "read": { "always": true },
            "paidBy": { "always": "plan" },
            "login": entry["signIn"]["login"],
        });
        let given = json!({
            "launch": {
                "command": "<node>",
                "args": [self.program],
                "inheritEnv": ["ALTHAR_FAKE_SCRIPT", "GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"],
            },
            "modes": { "ask": "ask", "readOnly": "read-only", "reader": "read-only" },
            "options": { "mode": "mode", "model": "model", "effort": "effort" },
            "signIn": sign_in,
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
        if let (Value::Object(entry), Value::Object(given)) = (entry, given) {
            entry.remove("service");
            entry.remove("holds");
            entry.extend(given);
        }
    }
}

/// Plan usage as the harness has it: no sign-in of the person's is read for it, so every provider's endpoint answers that
/// there is none.
pub struct NoEndpoint(pub Sources);

impl UsageSources for NoEndpoint {
    fn version(&self, agent: Arc<Agent>) -> BoxFuture<'_, Option<String>> {
        self.0.version(agent)
    }

    fn channel(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead> {
        self.0.channel(agent, home)
    }

    fn endpoint(&self, _: String, _: UsageAccount, _: bool) -> BoxFuture<'_, EndpointRead> {
        Box::pin(async { EndpointRead::None })
    }

    fn credentials(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, CredentialsRead> {
        self.0.credentials(agent, home)
    }

    fn go(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead> {
        self.0.go(agent, home)
    }
}
