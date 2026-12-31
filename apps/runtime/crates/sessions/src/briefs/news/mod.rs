//! What became of the coordinator's plans and issues while it wasn't speaking (packages/runtime/src/sessions/briefs/
//! coordinatorNews.ts): the person changed who does a task's steps or how it ends, held it, started or declined it, or its
//! time came and it started; changed, filed or discarded an issue it drafted; Althar moved a task's issue as it started;
//! and quick tasks the person had their leads make changes. The coordinator proposed each plan and drafted each issue and
//! moved on; the cards are the person's, and nothing else tells it. Read before what the person says next, it speaks of
//! each as it now is, not as it proposed or drafted it.
//!
//! What it has been told is counted by the ledger's order, not by the clock: the news is everything after the record of the
//! turn before, read in the same transaction that records this turn, so nothing lands between what it is told now and where
//! the next turn's news starts. A turn before that failed or compacted its context doesn't count: what it carried, if any,
//! the agent may never have read.

mod issues;
mod plans;
mod pulls;

use althar_record::rusqlite::{Connection, params};
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::agents::models::names::{Named, known_model_name};
use althar_rt_store::plan_parameters::{PlanParameters, PlanStep, StepKey, TaskEnd};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, ReadError};
use serde_json::Value;

use super::compact::COMPACT;

/// The agents by name and the models each offers, as people know them.
#[derive(Clone, Debug, Default)]
pub struct ModelNames(pub Vec<AgentModels>);

/// One agent's.
#[derive(Clone, Debug, Default)]
pub struct AgentModels {
    pub id: String,
    pub name: String,
    /// Each model's id, and what the agent calls it.
    pub models: Vec<(String, String)>,
}

impl ModelNames {
    /// The agents by name, each with the models it offers.
    pub async fn read(limits: &Limits) -> Result<Self, ActError> {
        let mut offered = limits.catalog().await?;
        let named = limits.base().agents.all().into_iter().map(|agent| {
            let its = offered.iter_mut().find(|one| one.agent_id == agent.id);
            let models = its.map(|its| std::mem::take(&mut its.models));
            let models = models.unwrap_or_default().into_iter();
            AgentModels {
                id: agent.id.clone(),
                name: agent.name.clone(),
                models: models.map(|model| (model.id, model.name)).collect(),
            }
        });
        Ok(Self(named.collect()))
    }

    /// A model as people know it, from what its agent offers; its id where the agent doesn't say.
    pub fn of(&self, agent_id: &str, model: Option<&str>) -> String {
        let agent = self.0.iter().find(|agent| agent.id == agent_id);
        let name = agent.map_or(agent_id, |agent| agent.name.as_str());
        let Some(model) = model else {
            return format!("{name}'s default model");
        };
        let offered = agent.and_then(|agent| agent.models.iter().find(|(id, _)| id == model));
        offered.map_or_else(
            || model.to_owned(),
            |(id, called)| {
                known_model_name(Named { id: agent_id, name }, Named { id, name: called })
            },
        )
    }

    /// A step's model.
    pub fn of_step(&self, step: &PlanStep) -> String {
        self.of(&step.agent_id, step.model.as_deref())
    }

    /// A step's model, and its effort where it has one: how a plan is told to a coordinator taking it over.
    pub fn with_effort(&self, step: &PlanStep) -> String {
        match &step.effort {
            None => self.of_step(step),
            Some(_) => format!("{} ({})", self.of_step(step), effort_words(step)),
        }
    }
}

/// A step's effort, by the id the coordinator's tools take; without one, it starts at the person's default for its model,
/// or the model's own.
fn effort_words(step: &PlanStep) -> String {
    match &step.effort {
        None => "default effort".to_owned(),
        Some(effort) => format!("effort {effort}"),
    }
}

/// What a plan does when its steps are done, in words.
pub fn end_words(end: Option<TaskEnd>) -> &'static str {
    match end {
        Some(TaskEnd::Draft) => "it ends as a draft pull request",
        Some(TaskEnd::Ready) => "it ends as a pull request ready for review",
        Some(TaskEnd::None) => "it ends with its branch pushed",
        None => "it ends on its branch, with nothing sent to the host",
    }
}

/// Who does a plan's steps, in words: its lead, and its reviewer or no review, each named as `named` says.
pub fn team_of(parameters: &PlanParameters, named: impl Fn(&PlanStep) -> String) -> String {
    // Every plan has its lead; a review may be left out, or skipped.
    let review =
        (parameters.steps.iter()).find(|step| step.key == StepKey::Review && !step.skipped);
    let mut said: Vec<String> = (parameters.steps.iter())
        .filter(|step| step.key == StepKey::Implement)
        .map(|lead| format!("{} leads", named(lead)))
        .collect();
    said.push(review.map_or_else(
        || "no review".to_owned(),
        |review| format!("{} reviews", named(review)),
    ));
    said.join(", ")
}

/// Where the news is read from: a project's events after a place in the ledger.
#[derive(Clone, Copy)]
struct Since<'a> {
    connection: &'a Connection,
    instance: &'a Instance,
    project_id: &'a str,
    sequence: i64,
}

fn read_json(what: &str, kept: &str) -> Result<Value, ReadError> {
    serde_json::from_str(kept).map_err(|error| ReadError::unreadable(what, error))
}

/// A text field of a payload; empty where it has none.
fn text<'v>(payload: &'v Value, key: &str) -> Option<&'v str> {
    payload.get(key).and_then(Value::as_str)
}

/// Each id once, in the order it was first heard of.
fn each_once<'e>(ids: impl Iterator<Item = &'e str>) -> Vec<&'e str> {
    let mut each = Vec::new();
    for id in ids {
        if !each.contains(&id) {
            each.push(id);
        }
    }
    each
}

/// Whose news is told, and how it is worded.
#[derive(Clone, Copy)]
pub struct Told<'a> {
    pub instance: &'a Instance,
    pub models: &'a ModelNames,
    /// A tracker's name as people know it, by its product: `linear`, Linear.
    pub tracker: &'a (dyn Fn(&str) -> String + Sync),
}

/// The coordinator's news since its last turn on the thread, or none: nothing changed, or it has never spoken. Read in the
/// transaction that records the turn it goes with.
pub fn coordinator_news(
    connection: &Connection,
    thread_id: &str,
    project_id: &str,
    told: Told<'_>,
) -> Result<Option<String>, ReadError> {
    // Where the turn before that carried its news was recorded, in the ledger's order. A turn that failed may never have
    // reached the agent (its service, a usage limit, a refused prompt), so what it carried is told again; a compaction
    // carries none. A failed turn the agent did read is told twice, which is better than not at all. One the person stopped
    // was read: it counts, as one still under way does. A turn with no prompt kept (before migration 0003) counts too.
    // Where every turn before failed or compacted, the news is told since its first: what came before, its brief says.
    // Never having spoken, it has none: its brief says it all.
    let last: Option<(Option<i64>, Option<i64>)> = first(
        connection,
        "SELECT max(CASE WHEN d.state <> 'failed' AND d.prompt IS NOT ?1 THEN e.sequence END) AS read,
        min(e.sequence) AS first
      FROM record_events e JOIN turn_deliveries d ON d.id = e.aggregate_id
      WHERE e.aggregate_type = 'turn_delivery' AND e.type = 'turn_delivery.requested' AND d.thread_id = ?2",
        params![COMPACT, thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some(sequence) = last.and_then(|(read, first)| read.or(first)) else {
        return Ok(None);
    };
    let since = Since {
        connection,
        instance: told.instance,
        project_id,
        sequence,
    };
    let planned = plans::changed(since, told.models)?;
    let started = issues::started(since, told.tracker)?;
    let made = plans::made(since, told.models)?;
    // What became of its issue drafts, and of changes to issues in its thread, are told together.
    let mut drafts = issues::drafted(since)?;
    drafts.extend(issues::changed(since)?);
    // What the person answered on its cards asking to move a task on is told with the pull requests' news: a line each,
    // nothing to close.
    let mut pulls = pulls::news(since)?;
    pulls.extend(pulls::followed(since)?);
    pulls.extend(plans::asked(since)?);
    let close = match (planned.is_empty(), drafts.is_empty()) {
        (true, true) if started.is_empty() => None,
        (true, true) => Some("Speak of these issues as they are now."),
        (false, true) => Some("Speak of these plans as they are now, not as they were proposed."),
        (true, false) => Some("Speak of these issues as they are now, not as you drafted them."),
        (false, false) => Some(
            "Speak of these plans and issues as they are now, not as you proposed or drafted them.",
        ),
    };
    let lines: Vec<String> = [planned, started, made, drafts, pulls].concat();
    if lines.is_empty() {
        return Ok(None);
    }
    let mut said = lines.join("\n");
    if let Some(close) = close {
        said.push('\n');
        said.push_str(close);
    }
    Ok(Some(format!("Since you last spoke, in Althar:\n{said}")))
}
