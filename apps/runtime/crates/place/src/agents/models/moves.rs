//! Auto's move to a lighter model (packages/runtime/src/agents/models/modelMoves.ts): when a task's lead is on a heavy model
//! and its plan is nearly out, Auto moves the next step to the lightest model of the same agent that would still do the work,
//! and says so in the thread: from and to which model, how much of the plan is used, and when it resets. The person can keep
//! the heavy model for that task, and Undo the keep; Auto keeps to it.
//!
//! A move is never made on a plan with room to spare, nor where the model is the agent's own default (nothing is known to be
//! lighter), nor where the person kept the model. The account's own window counts too: Claude Code reads Opus's week apart
//! from the plan's.

use althar_agents::registry::Agent;
use althar_agents::usage::WindowKind;
use althar_record::Lane;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

use super::facts::fact_for;
use super::names::model_name;
use super::offered::takes_work;
use crate::agents::accounts::limits::{Choice, Limits, Pick, Ranking, named};

/// The share of a plan's window used at which the next step moves to a lighter model.
pub const MOVE_AT: f64 = 90.0;

/// One of an agent's models, as the choice weighs them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighter<'a> {
    /// The agent's id for it.
    pub id: &'a str,
    /// Its score where the model list knows it.
    pub intelligence: Option<f64>,
    /// It is switched off.
    pub blocked: bool,
}

/// The model to move to: the best-scoring one of the agent's that scores below the current, not switched off. None where
/// none does, or where the current model has no score to compare.
pub fn lighter_of<'a>(current: Option<f64>, models: &[Lighter<'a>]) -> Option<Lighter<'a>> {
    let current = current?;
    let mut best: Option<(f64, Lighter<'a>)> = None;
    for model in models.iter().filter(|model| !model.blocked) {
        let Some(scores) = model.intelligence.filter(|scores| *scores < current) else {
            continue;
        };
        if best.is_none_or(|(most, _)| scores > most) {
            best = Some((scores, *model));
        }
    }
    best.map(|(_, model)| model)
}

/// What the thread says of the plan's window: "the week", from the window's length.
pub fn window_name(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::FiveHour => "five hours",
        WindowKind::Weekly => "the week",
        WindowKind::Monthly => "the month",
        WindowKind::Other => "the plan",
    }
}

/// The plan's own name, as the line says it and its agent's strategy names it: Claude for Claude Code, ChatGPT for Codex.
pub fn plan_name(agent: &Agent) -> &str {
    agent.strategy.plan.as_deref().unwrap_or(&agent.id)
}

/// How much of the plan is used, rounded down to the percent its line says: "92%".
pub fn used_percent(left_percent: f64) -> f64 {
    (100.0 - left_percent).floor().clamp(0.0, 100.0)
}

/// A task's step, about to start.
#[derive(Clone, Copy, Default)]
pub struct Step<'a> {
    /// The task.
    pub task_id: &'a str,
    /// Its project.
    pub project_id: &'a str,
    /// Its thread.
    pub thread_id: &'a str,
    /// The agent the step planned.
    pub agent_id: &'a str,
    /// The model it planned, as the agent's id for it; none for the agent's own.
    pub model: Option<&'a str>,
    /// What its worker can start, where it runs on one: it moves to nothing else, and says nothing of it.
    pub accepts: Option<&'a (dyn Fn(Choice<'_>) -> bool + Send + Sync)>,
}

/// What a step moves to.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    /// The model.
    pub model: String,
    /// The account.
    pub account_id: String,
    /// The line its thread says of it, a `model_move` item's content, with the way back; none where the thread already says
    /// it, or only the account changes.
    pub said: Option<Json>,
}

/// The model a task's step should move to, where the plan is nearly out and a lighter one of the agent's would do. None
/// where it stays where it is, or where the person kept the model for this task. Whoever starts the step says the line in
/// the task's thread.
pub async fn lighter(limits: &Limits, step: Step<'_>) -> Result<Option<Moved>, ActError> {
    let (base, parts) = (limits.base(), limits.parts());
    let Some(model) = step.model else {
        return Ok(None);
    };
    let [task, agent_id, thread] = [step.task_id, step.agent_id, step.thread_id].map(str::to_owned);
    let read = base.reads.run(Lane::Interactive, move |connection| {
        // The model the person kept for this task is the one it stays on.
        let kept = "SELECT 1 FROM task_model_keeps WHERE task_id = ?1 AND agent_id = ?2";
        let kept = first(connection, kept, [&task, &agent_id], |_| Ok(()))?;
        let said = "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'model_move'
            ORDER BY sequence DESC LIMIT 1";
        let said = first(connection, said, [&thread], |row| row.get::<_, String>(0))?;
        Ok((kept.is_some(), said))
    });
    let (kept, said) = read.await?;
    let catalog = parts.models.catalog().await?;
    let offered = catalog.iter().find(|one| one.agent_id == step.agent_id);
    // Turned off, its step goes elsewhere as it starts (`Limits::route`): no lighter model of its own is one to move to.
    let found = base
        .agents
        .find(step.agent_id)
        .zip(offered.filter(|one| !one.off));
    let Some((agent, offered)) = found else {
        return Ok(None);
    };
    let Some(current) = offered.models.iter().find(|one| one.id == model) else {
        return Ok(None);
    };
    // A model's own window counts beside the plan's, by its id or its name.
    let called = format!(
        "{} {}",
        current.id,
        model_name(&agent.name, current.named())
    );
    let pick = |reserve: Option<f64>| {
        limits.pick(Pick {
            agent_id: step.agent_id,
            project_id: Some(step.project_id),
            thread_id: Some(step.thread_id),
            model: Some(&called),
            reserve,
            ..Pick::default()
        })
    };
    let previous = pick(None).await.ok();
    let Ok(account) = pick(Some(100.0 - MOVE_AT)).await else {
        return Ok(None);
    };
    let moves_to = |model: &str, said: Option<Json>| Moved {
        model: model.to_owned(),
        account_id: account.id.clone(),
        said,
    };
    let is_another = previous.is_some_and(|previous| previous.id != account.id);
    let switched = is_another.then(|| moves_to(model, None));
    // Another allowed account's quota is spent before the requested model is lowered. Keep also preserves the model without
    // pinning it to a depleted account.
    if kept {
        return Ok(switched);
    }
    let room = limits.room(&account.id, Some(&called)).await?;
    let Some(room) = room.filter(|room| room.left_percent <= 100.0 - MOVE_AT) else {
        return Ok(switched);
    };
    let facts = parts.facts.all();
    let lacks = |model: &str| {
        let choice = Choice {
            agent_id: step.agent_id,
            model: Some(model),
        };
        step.accepts.is_some_and(|accepts| !accepts(choice))
    };
    let models: Vec<_> = (offered.models.iter())
        .map(|one| Lighter {
            id: &one.id,
            intelligence: fact_for(&facts, named(&agent), one.named())
                .and_then(|fact| fact.intelligence),
            blocked: !takes_work(Some(offered), Some(&one.id)) || lacks(&one.id),
        })
        .collect();
    let scores = models.iter().find(|one| one.id == current.id);
    let Some(lighter) = lighter_of(scores.and_then(|one| one.intelligence), &models) else {
        return Ok(switched);
    };
    // The same model on another agent with room comes before a lighter one: the step stays on its model here, and goes to
    // that agent once this plan is nearly out, as Limits ranks the same model first.
    let besides = [step.agent_id.to_owned()];
    let elsewhere = limits.free(Ranking {
        besides: &besides,
        project_id: Some(step.project_id),
        with_room: true,
        planned: Some(Choice {
            agent_id: step.agent_id,
            model: step.model,
        }),
        accepts: step.accepts,
        ..Ranking::default()
    });
    if matches!(elsewhere.await, Ok(Some(to)) if !to.other_model) {
        return Ok(switched);
    }
    // One line a move: a step after it on the same two models says nothing new.
    let said = said.and_then(|said| Json::parse(&said).ok());
    let was = |end: &str| said.as_ref()?.get(end)?.text_of("model");
    if was("from") == Some(model) && was("to") == Some(lighter.id) {
        return Ok(Some(moves_to(lighter.id, None)));
    }
    let line = fields! {
        "taskId" => step.task_id,
        "from" => fields! { "agentId" => step.agent_id, "model" => model },
        "to" => fields! { "agentId" => step.agent_id, "model" => lighter.id },
        "why" => fields! {
            "percent" => used_percent(room.left_percent),
            "plan" => plan_name(&agent),
            "window" => window_name(room.kind),
            "resetsAt" => room.resets_at.clone(),
        },
        "kept" => false,
    };
    Ok(Some(moves_to(lighter.id, Some(line))))
}
