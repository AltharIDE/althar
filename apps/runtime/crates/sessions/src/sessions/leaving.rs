//! An agent the person turned off (`leaveAgent` and `leaveOne`, packages/runtime/src/sessions/sessions.ts): the threads its
//! sessions hold go to where its work goes now, each from its next turn.

use std::sync::Arc;

use super::Core;
use super::errors::SessionError;
use super::leading::Changing;
use super::running::Running;
use super::service::Sessions;
use super::starting::Asked;
use crate::lead_choice::LeadChoice;

impl Sessions {
    /// Hands on every thread a live session of an agent has, as the person turned it off.
    pub async fn leave_agent(&self, agent_id: &str) {
        self.0.leave_agent(agent_id).await;
    }
}

impl Core {
    /// The person turned an agent off: each session on it hands its thread to where its work goes now, from its next turn,
    /// saying so. One with nowhere to go is left as it is.
    pub(super) async fn leave_agent(self: &Arc<Self>, agent_id: &str) {
        let all: Vec<Arc<Running>> = self.running().values().cloned().collect();
        for running in all {
            let stopping = running.now().stopping;
            if running.agent.id == agent_id && !stopping {
                self.leaves(&running, false).await;
            }
        }
    }

    /// Hands one session's thread on, from its next turn, as its agent is turned off: whether it is. Where nothing can take it,
    /// and a turn `waits` on it, the thread says that instead.
    pub(super) async fn leaves(self: &Arc<Self>, running: &Arc<Running>, waits: bool) -> bool {
        self.leaves_one(running, waits)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not move a session off an agent turned off");
                false
            })
    }

    async fn leaves_one(
        self: &Arc<Self>,
        running: &Arc<Running>,
        waits: bool,
    ) -> Result<bool, SessionError> {
        let (model, _) = self.runs_on(&running.session_id).await?;
        let asked = Asked {
            thread_id: running.thread_id().to_owned(),
            agent_id: running.agent.id.clone(),
            model,
            ..Asked::default()
        };
        let (to, said) = match self.routed(asked, true).await {
            Err(SessionError::Failed(refused)) => {
                if waits {
                    self.say_handed(running, "warning", refused.summary, None)
                        .await?;
                }
                return Ok(false);
            }
            routed => routed?,
        };
        if to.agent_id == running.agent.id {
            return Ok(false);
        }
        let next = LeadChoice {
            agent_id: to.agent_id,
            model: to.model,
            effort: None,
        };
        let how = Changing {
            choice: Some(next.clone()),
            ..Changing::default()
        };
        let queued = self.change_lead(running, Some(next), how).await?;
        if let Some(said) = said.filter(|_| queued) {
            self.say_handed(running, "info", said, None).await?;
        }
        Ok(queued)
    }
}
