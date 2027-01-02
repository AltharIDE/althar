//! An agent the person has here whose program an update of Althar left behind (packages/runtime/src/agents/installs/
//! outgrown.ts): its adapter drives the version pinned now, so the copy before counts as none. A session's start brings the
//! one pinned, but no picker offers the models of an agent that isn't here, so nobody would start one. It is brought as
//! Althar opens, as it once came inside Althar's own update.

use std::sync::Arc;
use std::time::Duration;

use althar_agents::registry::Agent;
use althar_kit::clock::SharedClock;

use super::Installs;
use crate::agents::off_thread;

/// How long after one that failed, as with the computer offline, it is tried again; then it is left to its first use, or the
/// person.
const AGAIN: [Duration; 3] = [
    Duration::from_secs(60),
    Duration::from_secs(600),
    Duration::from_secs(3600),
];

impl Installs {
    async fn is_outgrown(&self, agent: &Arc<Agent>) -> bool {
        let (installs, agent) = (self.clone(), agent.clone());
        off_thread(move || installs.outgrown(&agent)).await
    }

    /// Brings each of `agents` outgrown, one after another, and says each brought through `came`.
    pub async fn bring_outgrown<F: Future<Output = ()> + Send>(
        &self,
        clock: &SharedClock,
        agents: &[Arc<Agent>],
        came: impl Fn(String) -> F + Send + Sync,
    ) {
        for wait in std::iter::once(None).chain(AGAIN.map(Some)) {
            let mut left = Vec::new();
            for agent in agents {
                if self.is_outgrown(agent).await {
                    left.push(agent);
                }
            }
            if left.is_empty() {
                return;
            }
            if let Some(wait) = wait {
                clock.sleep(wait).await;
            }
            for agent in left {
                // Brought meanwhile, by a session's start or the person's press.
                if !self.is_outgrown(agent).await {
                    continue;
                }
                let id = agent.id.as_str();
                tracing::info!(
                    agent = id,
                    "Downloading the version of an agent that Althar needs now"
                );
                match self.install(agent, None).await {
                    Ok(()) => came(agent.id.clone()).await,
                    Err(failed) => tracing::warn!(
                        agent = id,
                        reason = failed.reason,
                        "An agent's new version couldn't be downloaded"
                    ),
                }
            }
        }
    }
}
