//! Turning an agent off as a whole, or on again, as Settings › Agents' switch and the coordinator's settings do
//! (packages/runtime/src/sessions/turningOff.ts).

use futures_util::future::BoxFuture;

/// What turning an agent off reaches: the person's preferences, the sessions, and the plan's view.
pub trait AgentSwitch: Send + Sync {
    /// Why one of them couldn't.
    type Error;

    /// Keeps whether the agent is off (`Models.setAgentOff`).
    fn set_off<'a>(
        &'a self,
        agent_id: &'a str,
        off: bool,
    ) -> BoxFuture<'a, Result<(), Self::Error>>;

    /// Hands on every thread a live session of the agent has, from its next turn (`Sessions.leaveAgent`).
    fn leave<'a>(&'a self, agent_id: &'a str) -> BoxFuture<'a, Result<(), Self::Error>>;

    /// Tells the plan's view again (`PlanUsage.retell`): that wakes what waits on the agent's reset to go where its work goes
    /// now, and takes a warning to sign in to it from the window's bar.
    fn retell(&self) -> BoxFuture<'_, Result<(), Self::Error>>;
}

/// Turns an agent off, or on again.
pub async fn turn_agent_off<S: AgentSwitch + ?Sized>(
    over: &S,
    agent_id: &str,
    off: bool,
) -> Result<(), S::Error> {
    over.set_off(agent_id, off).await?;
    if off {
        over.leave(agent_id).await?;
    }
    over.retell().await
}
