//! Where an account's usage is read: its agent's own channel, its provider's usage endpoint, and OpenCode's commands. What
//! each answers is `althar_agents::usage`'s to know; here is only that they are asked.

use std::sync::Arc;

use althar_agents::processes::Processes;
use althar_agents::programs::version::version_said;
use althar_agents::registry::Agent;
use althar_agents::system::Variables;
use althar_agents::usage::{
    Asking, CredentialsRead, EndpointRead, UsageAccount, UsageRead, UsageReader, read_agent_usage,
    read_opencode_credentials, read_opencode_go_usage,
};
use althar_kit::background::Background;
use althar_kit::clock::SharedClock;
use althar_kit::machine::spawner::Spawner;
use althar_web::Web;
use futures_util::future::BoxFuture;

/// What is asked for an account's usage.
pub trait UsageSources: Send + Sync {
    /// An agent's version, as its command says it.
    fn version(&self, agent: Arc<Agent>) -> BoxFuture<'_, Option<String>>;
    /// An agent's own channel (Codex's app-server, the server Copilot's SDK drives), in an account's home.
    fn channel(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead>;
    /// A provider's usage endpoint, with an account's own sign-in (ADR-062). `after_limit` asks past what was just read.
    fn endpoint(
        &self,
        source: String,
        account: UsageAccount,
        after_limit: bool,
    ) -> BoxFuture<'_, EndpointRead>;
    /// An OpenCode account's sign-ins, as it lists them.
    fn credentials(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, CredentialsRead>;
    /// An account's OpenCode Go limits, from OpenCode's own server.
    fn go(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead>;
}

/// Them as they are.
pub struct Sources {
    processes: Processes,
    reader: UsageReader,
    spawner: Arc<dyn Spawner>,
    clock: SharedClock,
}

impl Sources {
    /// Asked over the network, and with the agents' own programs.
    pub fn new(
        background: &Background,
        web: &Web,
        processes: &Processes,
        spawner: Arc<dyn Spawner>,
    ) -> Self {
        Self {
            processes: processes.clone(),
            reader: UsageReader::new(background, web, spawner.clone()),
            spawner,
            clock: background.clock().clone(),
        }
    }
}

impl UsageSources for Sources {
    fn version(&self, agent: Arc<Agent>) -> BoxFuture<'_, Option<String>> {
        Box::pin(async move {
            let spec = agent.version().ok().flatten()?;
            version_said(&spec, &agent.computer().env, self.spawner.as_ref()).await
        })
    }

    fn channel(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead> {
        Box::pin(async move {
            let asking = Asking {
                home,
                ..Asking::default()
            };
            read_agent_usage(&agent, &self.processes, &asking).await
        })
    }

    fn endpoint(
        &self,
        source: String,
        account: UsageAccount,
        after_limit: bool,
    ) -> BoxFuture<'_, EndpointRead> {
        Box::pin(async move { self.reader.read(&source, &account, after_limit).await })
    }

    fn credentials(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, CredentialsRead> {
        Box::pin(
            async move { read_opencode_credentials(&agent, &home, self.spawner.as_ref()).await },
        )
    }

    fn go(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead> {
        Box::pin(async move {
            let now = || self.clock.now_millis();
            read_opencode_go_usage(&agent, &home, self.spawner.as_ref(), now).await
        })
    }
}
