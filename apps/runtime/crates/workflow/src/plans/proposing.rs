//! A task's plan proposed (`propose`, packages/runtime/src/workflow/plans/plans.ts): it starts by itself after the countdown,
//! at once, or once someone starts it.

use std::time::Duration;

use althar_domain::{PlanState, kinds};
use althar_kit::clock::iso_of_millis;
use althar_kit::js;
use althar_record::json::Json;
use althar_record::rusqlite::Row;
use althar_record::states::Move;
use althar_record::states::plans::{PlanFact, propose_plan};
use althar_record::{Writing, fields, set};
use althar_rt_place::settings::plans_and_reviews;
use althar_rt_store::cards::post_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance};

use super::changing::FromPreset;
use super::placing::hold_if_unfit;
use super::record::Plan;
use crate::runs::record::workflow_version;

/// A plan for a task. What isn't said is as it is without it.
#[derive(Clone, Debug, Default)]
pub struct Proposal {
    pub project_id: String,
    pub task_id: String,
    /// Its steps, each as a plan keeps one.
    pub steps: Vec<Json>,
    /// Why its lead was chosen.
    pub reason: Option<String>,
    pub actor_id: String,
    /// How soon it starts by itself, rather than as the person's setting says.
    pub starts_in: Option<Duration>,
    /// What happens when the work is done: a pull request, the branch pushed, or nothing outside (`here`).
    pub end: Option<String>,
    /// The ending is the person's own choice, rather than the project's setting.
    pub end_chosen: bool,
    /// It waits until someone starts it, with no countdown.
    pub held: bool,
    /// Nothing of it leaves this computer when it is done, whatever the project's host.
    pub here: bool,
    /// Whether it runs only on this workspace, where that isn't as `here` says.
    pub workspace_only: Option<bool>,
    /// A review of someone else's pull request, its one step its lead.
    pub reads: bool,
    /// An aside the person started: no card in the coordinator's conversation.
    pub aside: bool,
    /// Its review reads the work once it merged.
    pub review_after_merge: bool,
    pub small_change: Option<bool>,
    /// Where it works (ADR-091), and why, where that isn't the project's default.
    pub works_in: Option<String>,
    pub works_in_why: Option<String>,
    /// What the proposing call was, as the coordinator made it, so a repeat of the call is known for one.
    pub proposal: Option<String>,
    /// Where it runs once it starts: a worker, any with room (`auto`), or the workspace. Not said, a plan it replaces keeps
    /// where it was placed.
    pub runs_on: Option<Option<String>>,
    /// The preset it is planned from, in the plan as it is proposed, so it can't start without it. One that can't be used
    /// proposes nothing.
    pub preset: Option<AsPreset>,
}

/// A preset a plan is planned from, by its id or name, with the project's ending for one that has none.
#[derive(Clone, Debug)]
pub struct AsPreset {
    pub named: String,
    pub project_end: Option<String>,
}

/// A task's plan waiting to start that is the person's now, which a proposal wasn't to replace: held, whoever held it for
/// them, or changed by anyone but Althar's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theirs {
    pub held: bool,
}

/// The plan of the task that is the person's now.
pub(super) fn theirs(
    writing: &Writing<'_>,
    task_id: &str,
    instance: &Instance,
) -> Result<Option<Theirs>, ActError> {
    let theirs = "SELECT p.starts_at IS NULL FROM task_plans p
      WHERE p.task_id = ?1 AND p.state = 'proposed' AND (p.starts_at IS NULL OR EXISTS (
        SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task_plan' AND e.aggregate_id = p.id AND e.type = 'task_plan.changed'
          AND e.actor_id NOT IN (?2, ?3)))
      LIMIT 1";
    let by = [task_id, &instance.coordinator_id, &instance.system_id];
    let read = |row: &Row<'_>| Ok(Theirs { held: row.get(0)? });
    writing.read(|connection| first(connection, theirs, by, read).map_err(ActError::from))
}

impl Proposal {
    /// Its steps as the plan holds them: its review left out of the run where it reads the work once it merged.
    fn steps(&self) -> Vec<Json> {
        let mut steps = self.steps.clone();
        for step in &mut steps {
            if self.review_after_merge && step.text_of("key") == Some("review") {
                step.set_before("skipped", true, &[]);
            }
        }
        steps
    }

    /// Its ending: kept on this computer is `here`, as a quick task's is, and nothing goes up until the person ships it.
    fn ending(&self) -> Option<&str> {
        self.end.as_deref().filter(|end| *end != "here")
    }

    pub(super) fn parameters(&self, runs_on: Option<&str>) -> Json {
        let flag = |on: bool| on.then_some(true);
        let small = self
            .small_change
            .or(self.review_after_merge.then_some(false));
        let why = self.works_in_why.as_deref().map(js::trim);
        fields! {
            "steps" => self.steps(),
            "reason" => self.reason.clone(),
            "end" => self.ending(),
            "endChosen" if flag(self.end_chosen),
            "here" if flag(self.here || self.end.as_deref() == Some("here")),
            "workspaceOnly" if self.workspace_only,
            "aside" if flag(self.aside),
            "reads" if flag(self.reads),
            "reviewAfterMerge" if flag(self.review_after_merge),
            "smallChange" if small,
            "worksIn" if self.works_in.as_deref(),
            "worksInWhy" if why.filter(|why| !why.is_empty()),
            "proposal" if self.proposal.as_deref(),
            "runsOn" if runs_on,
        }
    }
}

/// A plan still waiting, which another takes the place of.
struct Earlier {
    id: String,
    held: bool,
    runs_on: Option<String>,
}

/// Proposes a plan, in place of the one its task has waiting: its id.
pub(super) fn propose(
    writing: &Writing<'_>,
    proposal: &Proposal,
    preset: Option<&FromPreset>,
) -> Result<String, ActError> {
    let plan_id = writing.id::<kinds::TaskPlan>()?;
    let version = workflow_version(writing)?;
    let at = writing.timestamp()?;
    let (task, actor_id) = (&proposal.task_id, &proposal.actor_id);
    let (countdown, earlier) = writing.read(|connection| {
        let earlier = rows(
            connection,
            "SELECT id, starts_at IS NULL, json_extract(parameters, '$.runsOn') FROM task_plans
              WHERE task_id = ?1 AND state = 'proposed'",
            [task],
            |row| {
                Ok(Earlier {
                    id: row.get(0)?,
                    held: row.get(1)?,
                    runs_on: row.get(2)?,
                })
            },
        )?;
        let seconds = plans_and_reviews(connection)?.countdown;
        Ok::<_, ActError>((Duration::from_secs(seconds.into()), earlier))
    })?;
    let starts_in = proposal.starts_in.unwrap_or(countdown);
    let starts_at = iso_of_millis(writing.millis() + starts_in.as_millis() as i64);
    // Where it runs: as asked now, else where the plan it replaces was placed.
    let runs_on = match &proposal.runs_on {
        Some(asked) => asked.clone(),
        None => earlier.iter().find_map(|plan| plan.runs_on.clone()),
    };
    // A plan the person held stays held when it is re-planned, unless this one is to start at once or says how soon.
    let keeps_hold = proposal.starts_in.is_none() && earlier.iter().any(|plan| plan.held);
    let starts_at = (!proposal.held && !keeps_hold).then_some(starts_at);
    for plan in &earlier {
        let replaced = Move {
            to: PlanState::Replaced,
            set: set!("task_plans"; "decided_at" => at.clone()),
            by: "Plans.propose",
        };
        let before = Plan::now(writing, &plan.id)?;
        before.moves(writing, replaced, "task_plan.replaced", actor_id)?;
    }
    let given = proposal.parameters(runs_on.as_deref());
    let (parameters, steps) = match preset {
        None => (given, Json::List(proposal.steps.clone())),
        Some(preset) => {
            let end = proposal
                .preset
                .as_ref()
                .map(|as_preset| as_preset.project_end.as_deref());
            let parameters = preset.over(&given, end)?;
            let steps = parameters.get("steps").cloned().unwrap_or(Json::Null);
            (parameters, steps)
        }
    };
    let columns = set!("task_plans";
        "project_id" => proposal.project_id.clone(),
        "task_id" => task.clone(),
        "workflow_version_id" => version,
        "parameters" => parameters.text(),
        "proposed_by_actor_id" => actor_id.clone(),
        "proposed_at" => at,
        "starts_at" => starts_at.clone(),
    );
    let fact = PlanFact {
        project_id: &proposal.project_id,
        kind: "task_plan.proposed",
        actor_id,
        command_id: None,
    };
    let payload = fields! {
        "steps" => steps,
        "reason" => proposal.reason.clone(),
        "end" => parameters.get("end").cloned().unwrap_or(Json::Null),
        "startsAt" => starts_at,
    };
    propose_plan(writing, &plan_id, columns, fact, payload)?;
    if let Some(preset) = preset {
        preset.seats(writing, (&proposal.project_id, task), actor_id)?;
    }
    if !proposal.aside {
        post_card(writing, &proposal.project_id, task)?;
    }
    // Placed where it can't start now, it waits for the person, as a place chosen on its card does.
    if runs_on.is_some() {
        hold_if_unfit(writing, &plan_id, actor_id)?;
    }
    Ok(plan_id)
}
