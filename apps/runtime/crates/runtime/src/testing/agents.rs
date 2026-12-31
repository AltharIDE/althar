//! The harness's agents, in place of this computer's (apps/desktop/src/runtime/fakeAgents.ts): Claude Code and Codex by
//! their own ids and names, each the scripted fake agent's program (`althar_rt_sessions::testing`), which takes what it says
//! from the harness's socket.

use std::path::Path;
use std::sync::Arc;

use althar_agents::registry::{Agent, Registry};
use althar_agents::system::Variables;
use althar_agents::usage::{CredentialsRead, EndpointRead, UsageAccount, UsageRead};
use althar_rt_place::agents::accounts::usage::{Sources, UsageSources};
use althar_rt_sessions::testing::{Program, scripted};
use althar_rt_store::ReadError;
use futures_util::future::BoxFuture;

/// The harness's agents, as its environment names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fakes {
    /// The program each is (`ALTHAR_FAKE_AGENT`).
    program: String,
    /// The root its phones' attestations end in, in Google's place: a certificate's DER in base64
    /// (`ALTHAR_FAKE_ATTESTATION_ROOT`).
    pub attestation_root: Option<String>,
}

impl Fakes {
    /// Them, where the harness starts the runtime with them.
    pub fn read(text: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let faked = text("ALTHAR_FAKE_AGENTS").as_deref() == Some("1");
        let program = text("ALTHAR_FAKE_AGENT")?;
        faked.then(|| Self {
            program,
            attestation_root: text("ALTHAR_FAKE_ATTESTATION_ROOT"),
        })
    }

    /// Claude Code and Codex, as the harness's program plays them.
    pub fn agents(&self, registry: &Registry, profile: &Path) -> Result<Vec<Agent>, ReadError> {
        let program = Program {
            command: "<node>".to_owned(),
            args: vec![self.program.clone()],
            env: Variables::none(),
            inherit: [
                "ALTHAR_FAKE_SCRIPT",
                "GIT_AUTHOR_DATE",
                "GIT_COMMITTER_DATE",
            ]
            .map(str::to_owned)
            .into(),
        };
        let agents = scripted(registry, &program, &profile.join("fake-homes"));
        agents.map_err(|error| ReadError::unreadable("the harness's agents", error))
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
