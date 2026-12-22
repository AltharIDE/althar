//! Who leads a new automation's runs, to begin with (`features/automations/lead.ts`): the person's usual lead, the one
//! their latest planned task's work went to, while its agent can work; else the first agent that can, on its own model.
//! They change it on the card, as on a plan's.

use althar_contract::{AgentStatus, AutomationStep, BoardTaskPlan, PlanStepKey, ThreadItem};

fn step(agent_id: &str, model: Option<String>, effort: Option<String>) -> AutomationStep {
    AutomationStep {
        agent_id: agent_id.to_owned(),
        effort: Some(effort),
        model,
        extra: Default::default(),
    }
}

/// The lead of a plan, where its agent can work.
fn lead_of(plan: &BoardTaskPlan, agents: &[AgentStatus]) -> Option<AutomationStep> {
    let lead = plan
        .steps
        .iter()
        .find(|one| one.key == PlanStepKey::Implement)?;
    agents
        .iter()
        .any(|agent| agent.id == lead.agent_id)
        .then(|| {
            step(
                &lead.agent_id,
                lead.model.clone(),
                lead.effort.clone().flatten(),
            )
        })
}

/// The lead the person's latest task in the coordinator's thread was planned with, where its agent can work; else the
/// first agent's own.
pub fn usual_lead(items: &[ThreadItem], agents: &[AgentStatus]) -> AutomationStep {
    items
        .iter()
        .rev()
        .find_map(|item| match item {
            ThreadItem::TaskItem(task) => lead_of(task.content.plan.as_ref()?, agents),
            _ => None,
        })
        .unwrap_or_else(|| {
            let first = agents.first().map_or("claude-code", |agent| &agent.id);
            step(first, None, None)
        })
}
