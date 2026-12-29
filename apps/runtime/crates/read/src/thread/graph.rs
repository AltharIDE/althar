//! A task's rounds of work as its graph had them, for its Graph face (packages/runtime/src/read/queries/graph.ts): each
//! run, its plan's then each follow-up, with its steps in the order they ran, then what its plan still has to come.
//!
//! A step is a node, however many times it was tried: where it stands and who made it are its last try's. What is still to
//! come is only what the plan has and hasn't started: a review's settling and the review after it start the moment the
//! step before reports, so they show as they happen and are never guessed.

use serde_json::{Value, json};

use crate::json::{is_true, text, text_or_none};

/// A try at a step, with the agent and model of the session it ran in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Try {
    pub state: String,
    pub hold: Option<String>,
    pub agent_id: Option<String>,
    pub model: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
}

/// A step of a run, with its tries in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub id: String,
    pub key: String,
    pub iteration: i64,
    pub state: String,
    pub tries: Vec<Try>,
}

/// A run, with what was read of it: its steps, its plan's, how it ends, and what started it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub id: String,
    /// None for a round of work after the plan.
    pub plan_id: Option<String>,
    pub created_at: String,
    pub ended_at: Option<String>,
    /// Its plan's steps, as its parameters have them.
    pub planned: Vec<Value>,
    /// Whether it ends in publishing, as its end would decide now.
    pub publishes: bool,
    /// A Ship's run: no work step, its review if the plan has one, then what waited goes up.
    pub ships: bool,
    /// The steps its graph had as it began.
    pub began: Vec<String>,
    /// When a change to its steps added to them.
    pub changed_at: Option<String>,
    pub said: Value,
    pub steps: Vec<Step>,
}

/// The steps a graph shows.
pub const KEYS: [&str; 4] = ["implement", "review", "settle", "publish"];
const HOLDS: [&str; 3] = ["usage_limit", "agent_unavailable", "machine_busy"];

/// Where a step stands: as its last try does; with none yet, to come, or cut short where the node was.
fn state_of(step: &Step) -> &'static str {
    let Some(last) = step.tries.last() else {
        let cut = ["skipped", "cancelled"].contains(&step.state.as_str());
        return if cut { "cancelled" } else { "next" };
    };
    match last.state.as_str() {
        "succeeded" => "done",
        "waiting_attention" => "waiting",
        "held" => "held",
        "failed" => "failed",
        "cancelled" | "cancelling" | "superseded" => "cancelled",
        // One still being admitted, verified or reconciled among them.
        _ => "running",
    }
}

impl Run {
    /// Whether a step was put in by a change to the run's steps: the run began without its kind.
    fn was_added(&self, key: &str) -> bool {
        // A settling belongs to its review; publishing is never one of a graph's steps, so a change that came put it in.
        self.changed_at.is_some()
            && key != "implement"
            && (key == "publish" || !self.began.iter().any(|began| began == "review"))
    }

    /// Who the plan names for a kind of step: its lead for the work and the settling, its reviewer, none for publishing.
    fn planned_for(&self, key: &str) -> Option<(&str, Option<&str>)> {
        let of = match key {
            "implement" | "settle" => "implement",
            "review" => "review",
            _ => return None,
        };
        let step = self.planned.iter().find(|step| text(step, "key") == of)?;
        Some((text(step, "agentId"), text_or_none(step, "model")))
    }

    fn step(&self, step: &Step) -> Value {
        let last = step.tries.last();
        let state = state_of(step);
        // Before any try reached an agent, as one held for a place hasn't, it is who its plan names.
        let who = last
            .and_then(|last| Some((last.agent_id.as_deref()?, last.model.as_deref())))
            .or_else(|| self.planned_for(&step.key));
        let hold = last
            .and_then(|last| last.hold.as_deref())
            .filter(|hold| state == "held" && HOLDS.contains(hold));
        let over = ["done", "failed", "cancelled"].contains(&state);
        let ended = last.filter(|_| over);
        json!({
            "id": step.id,
            "key": step.key,
            "iteration": step.iteration,
            "state": state,
            "hold": hold,
            "agentId": who.map(|(agent, _)| agent),
            "model": who.and_then(|(_, model)| model),
            "startedAt": step.tries.iter().find_map(|one| one.started_at.as_deref()),
            "endedAt": ended.and_then(|last| last.ended_at.as_deref()),
            "added": self.was_added(&step.key),
        })
    }

    fn to_come(&self, key: &str) -> Value {
        let who = self.planned_for(key);
        json!({
            "id": format!("{}:{key}:0", self.id),
            "key": key,
            "iteration": 0,
            "state": "next",
            "hold": null,
            "agentId": who.map(|(agent, _)| agent),
            "model": who.and_then(|(_, model)| model),
            "startedAt": null,
            "endedAt": null,
            "added": self.was_added(key),
        })
    }

    /// What a run under way still has to come, by its plan: its work, its first review, its pull request.
    fn still_to_come(&self) -> Vec<Value> {
        if self.ended_at.is_some() {
            return Vec::new();
        }
        let has = |key: &str| self.steps.iter().any(|step| step.key == key);
        let reviews = (self.planned.iter())
            .any(|step| text(step, "key") == "review" && !is_true(step, "skipped"));
        // What a Ship ships was done in the conversation.
        [
            ("implement", !self.ships),
            ("review", reviews),
            ("publish", self.publishes),
        ]
        .into_iter()
        .filter(|(key, comes)| *comes && !has(key))
        .map(|(key, _)| self.to_come(key))
        .collect()
    }

    /// The run as a round of the task's graph.
    pub fn round(&self) -> Value {
        let mut steps: Vec<Value> = self.steps.iter().map(|step| self.step(step)).collect();
        steps.extend(self.still_to_come());
        let mut round = json!({
            "id": self.id,
            "followUp": self.plan_id.is_none(),
            "createdAt": self.created_at,
            "endedAt": self.ended_at,
            "said": self.said,
            "changedAt": self.changed_at,
            "steps": steps,
        });
        if self.ships {
            round["ships"] = true.into();
        }
        round
    }
}
