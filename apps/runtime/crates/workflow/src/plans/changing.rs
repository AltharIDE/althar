//! A plan changed before it begins (`change`, `applyPreset` and `reshape`, packages/runtime/src/workflow/plans/plans.ts):
//! proposed, or started with its first step waiting for a place, its run with it.

use std::sync::Arc;

use althar_domain::{AggregateType, PlanState};
use althar_kit::errors::{ChangeRefusedWhy, ErrorCode};
use althar_kit::js;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::agents::models::preferences::agents_off;
use althar_rt_place::agents::models::presets::plan::{plan_from_preset, reviewer_of_preset};
use althar_rt_place::agents::models::presets::{Preset, PresetModels, presets_in};
use althar_rt_place::agents::models::usable::{UsableModel, usable_models};
use althar_rt_place::projects::towards::set_toward;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane};
use althar_wire::generated::{PresetPartsChecked, PresetPartsShelf};

use super::placing::{On, hold_if_unfit, placement};
use super::record::{Plan, said, says};
use super::{Inner, Plans, Whose};
use crate::course::shelve;
use crate::runs::record::is_skipped;
use crate::runs::untouched::change_waiting;

/// What the person changes of a plan.
#[derive(Clone, Debug)]
pub struct Reshaped {
    /// Its steps, each as a plan keeps one.
    pub steps: Vec<Json>,
    /// What happens when the work is done, or nothing for the host to be given; as it was where it isn't said. Kept on this
    /// computer is `here`.
    pub end: Option<Option<String>>,
    /// Where it works (ADR-091).
    pub works_in: Option<String>,
    /// The branch it works toward (ADR-093), or its default branch.
    pub toward: Option<Option<String>>,
}

impl Reshaped {
    /// A plan's parameters, with the changes in them.
    fn over(&self, before: &Json) -> Json {
        let works_in = self.works_in.as_deref();
        let worked_in = before.text_of("worksIn");
        // The person's choice of where it works is theirs: the coordinator's reason for its own no longer says why.
        let why = works_in
            .is_none_or(|works_in| Some(works_in) == worked_in)
            .then(|| said(before, "worksInWhy").cloned());
        // Kept on this computer is `here`; another ending for its host takes it off again, but for an aside, whose work never
        // leaves.
        let was_here = says(before, "here");
        let ended = before.text_of("end");
        let was = ended.or(was_here.then_some("here"));
        let asked = self.end.as_ref().map(Option::as_deref);
        let here = match asked.flatten() {
            None => was_here,
            Some(end) => end == "here" || says(before, "aside"),
        };
        let end = match asked {
            None => ended,
            Some(end) => end.filter(|end| *end != "here"),
        };
        // A card sends the ending it shows with every change: only another one than the plan had is the person's choice.
        let chosen = asked.is_some_and(|asked| asked.or(here.then_some("here")) != was)
            || says(before, "endChosen");
        let flag = |on: bool| on.then_some(true);
        let kept = |name: &str| before.get(name).cloned();
        fields! {
            "steps" => self.steps.clone(),
            "reason" => kept("reason"),
            "end" => end,
            "endChosen" if flag(chosen),
            "here" if flag(here),
            "workspaceOnly" if kept("workspaceOnly"),
            "aside" if flag(says(before, "aside")),
            "reads" if flag(says(before, "reads")),
            "worksIn" if works_in.or(worked_in),
            "worksInWhy" if why.flatten(),
            "proposal" if kept("proposal"),
            "reviewAfterMerge" if flag(says(before, "reviewAfterMerge")),
            "smallChange" if kept("smallChange"),
            "workerId" if kept("workerId"),
            "runsOn" if kept("runsOn"),
            "runsOnChosenAt" if kept("runsOnChosenAt"),
            // The preset it was planned from: its card names it while its parts still have that preset's shape.
            "preset" if kept("preset"),
        }
    }
}

fn change_refused(why: ChangeRefusedWhy, name: Option<&str>) -> ActError {
    ErrorCode::ChangeRefused {
        why,
        name: name.map(str::to_owned),
        repository: None,
        repositories: None,
        branch: None,
        count: None,
        most: None,
    }
    .into()
}

impl Plans {
    /// Changes a plan's steps, who does them or which are skipped, what happens when the work is done, and where it works.
    pub async fn change(
        &self,
        plan_id: &str,
        actor_id: &str,
        change: Reshaped,
    ) -> Result<(), ActError> {
        let plan = self.0.load(plan_id).await?;
        if plan.says("reads") {
            self.0.can_lead(&change.steps)?;
        }
        let change = Change {
            toward: change.toward.clone(),
            moved: change.works_in.is_some(),
            parameters: Box::new(move |before| Ok(change.over(before))),
            also: Box::new(|_, _| Ok(())),
        };
        self.0.reshape(&plan, actor_id, change).await.map(drop)
    }

    /// Picks another preset for a plan before it starts (a task is a conversation plus parts, "How a task starts"): its parts
    /// change to match, by the preset's id or name, and its brief is added to the task's description. A preset with no ending
    /// of its own ends the plan as `project_end` says, the project's, where that is known. The preset's name.
    pub async fn apply_preset(
        &self,
        plan_id: &str,
        actor_id: &str,
        asked: &str,
        project_end: Option<Option<String>>,
    ) -> Result<String, ActError> {
        let plan = self.0.load(plan_id).await?;
        let from = self
            .0
            .preset_for(&plan.project, asked, &plan.parameters)
            .await?;
        let name = from.preset.name.clone();
        let (from, by) = (Arc::new(from), actor_id.to_owned());
        let over = from.clone();
        let change = Change {
            toward: None,
            moved: true,
            // Its lead may be another by now.
            parameters: Box::new(move |before| {
                over.over(before, project_end.as_ref().map(Option::as_deref))
            }),
            also: Box::new(move |writing, plan| {
                from.seats(writing, (&plan.project, &plan.task), &by)?;
                touch_card(writing, &plan.task)
            }),
        };
        self.0.reshape(&plan, actor_id, change).await?;
        Ok(name)
    }
}

/// A preset a plan is planned from, with the models it picks from.
pub(super) struct FromPreset {
    preset: Preset,
    models: Usable,
}

impl FromPreset {
    /// A plan's parameters, as the preset has them; refused where nobody can give the review it promises. A preset with no
    /// ending of its own ends as `project_end` says.
    pub(super) fn over(
        &self,
        before: &Json,
        project_end: Option<Option<&str>>,
    ) -> Result<Json, ActError> {
        let preset = &self.preset;
        has_reviewer(before, preset, &self.models)?;
        let known = self.models.known();
        let mut plan = plan_from_preset(before, &preset.parts, Some(&known), project_end);
        plan.set_before("smallChange", preset.id == "builtin:small-change", &[]);
        // Its card names the preset it was planned from, rather than guessing it from the parts.
        plan.set_before("preset", preset.name.as_str(), &[]);
        Ok(plan)
    }

    /// Where a task planned from it sits, and a few lines for its lead, as the preset has them.
    pub(super) fn seats(
        &self,
        writing: &Writing<'_>,
        (project_id, task_id): (&str, &str),
        actor_id: &str,
    ) -> Result<(), ActError> {
        let on_scratch = self.preset.parts.shelf == PresetPartsShelf::Scratch;
        shelve(writing, task_id, on_scratch, actor_id)?;
        adds_brief(writing, (project_id, task_id), &self.preset, actor_id)
    }
}

/// How a plan's parameters read once changed, from what they are where it is written.
type Rewrites = Box<dyn FnOnce(&Json) -> Result<Json, ActError> + Send>;

/// What follows a change of a plan, in the transaction that makes it.
type Follows = Box<dyn FnOnce(&Writing<'_>, &Plan) -> Result<(), ActError> + Send>;

/// A change of a plan that hasn't begun.
struct Change {
    parameters: Rewrites,
    /// The branch it works toward, or its default branch with none.
    toward: Option<Option<String>>,
    /// Whether it may work elsewhere now, a worktree or its checkout.
    moved: bool,
    also: Follows,
}

/// Its review is what the preset promises: with no model but the lead's own to give it, nothing changes.
fn has_reviewer(plan: &Json, preset: &Preset, models: &Usable) -> Result<(), ActError> {
    let reviewer = reviewer_of_preset(plan, &preset.parts, Some(&models.known()));
    match preset.parts.checked != PresetPartsChecked::None && reviewer.is_none() {
        true => Err(change_refused(
            ChangeRefusedWhy::NoReviewerModel,
            Some(&preset.name),
        )),
        false => Ok(()),
    }
}

/// Adds a preset's brief to the task's description, unless it is in it.
fn adds_brief(
    writing: &Writing<'_>,
    (project_id, task_id): (&str, &str),
    preset: &Preset,
    actor_id: &str,
) -> Result<(), ActError> {
    let brief = js::trim(&preset.parts.brief);
    if brief.is_empty() {
        return Ok(());
    }
    let task: Option<String> = writing.read(|connection| {
        let task = "SELECT description FROM tasks WHERE id = ?1";
        first(connection, task, [task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    let Some(description) = task.filter(|description| !description.contains(brief)) else {
        return Ok(());
    };
    let before = js::trim(&description);
    let description = match before {
        "" => brief.to_owned(),
        before => format!("{before}\n\n{brief}"),
    };
    let revision = writing.change(task_id, &set!("tasks"; "description" => description))?;
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.described",
        payload: fields! { "preset" => preset.name.as_str() },
        actor_id,
        command_id: None,
    })?;
    Ok(())
}

/// The models a plan can be given now, as its agents list them.
pub(super) struct Usable {
    usable: Vec<UsableModel>,
    off: Vec<String>,
}

impl Usable {
    fn known(&self) -> PresetModels<'_> {
        PresetModels::new(&self.usable, &self.off)
    }
}

impl Inner {
    async fn load(&self, plan_id: &str) -> Result<Plan, ActError> {
        let id = plan_id.to_owned();
        let load = move |connection: &Connection| Plan::load(connection, &id);
        Ok(self.reads.run(Lane::Interactive, load).await?)
    }

    /// Any agent Althar has may lead a review.
    fn can_lead(&self, steps: &[Json]) -> Result<(), ActError> {
        for step in steps.iter().filter(|step| !is_skipped(step)) {
            self.may_lead(step.text_of("agentId").unwrap_or_default())?;
        }
        Ok(())
    }

    /// A preset by its id or name, for a plan with these parameters; refused where it can't be one's.
    pub(super) async fn preset_for(
        &self,
        project_id: &str,
        asked: &str,
        before: &Json,
    ) -> Result<FromPreset, ActError> {
        let project = project_id.to_owned();
        let presets = move |connection: &Connection| presets_in(connection, Some(&project));
        let presets = self.reads.run(Lane::Interactive, presets).await?;
        let named = js::trim(asked).to_lowercase();
        let is_asked = |one: &Preset| one.id == asked || one.name.to_lowercase() == named;
        let preset = (presets.into_iter())
            .find(is_asked)
            .ok_or_else(|| ActError::not_found("preset", asked))?;
        // A review of someone's pull request is its own: a plan of work doesn't become one, nor one of those work.
        let reads = says(before, "reads");
        if (preset.parts.reviews == Some(true)) != reads {
            let why = match reads {
                true => ChangeRefusedWhy::ReviewStays,
                false => ChangeRefusedWhy::ReviewFromPullRequest,
            };
            return Err(change_refused(why, None));
        }
        let models = self.models(project_id).await?;
        let from = FromPreset { preset, models };
        let planned = from.over(before, None)?;
        if reads && let Some(Json::List(steps)) = planned.get("steps") {
            self.can_lead(steps)?;
        }
        Ok(from)
    }

    async fn models(&self, project_id: &str) -> Result<Usable, ActError> {
        let usable = usable_models(&self.limits, &self.plan_usage, Some(project_id)).await;
        let off = self.reads.run(Lane::Interactive, agents_off).await?;
        Ok(Usable {
            usable: usable.unwrap_or_default(),
            off,
        })
    }

    /// Rewrites a plan's parameters before it starts: proposed, or started with its first step waiting for a place, whose run
    /// is changed with it. One that has begun stays as it is, and so does the branch it works toward. Whether it changed. How
    /// it stands is read where it is written: it may start, or be held, while git or the agents are asked.
    async fn reshape(&self, plan: &Plan, actor_id: &str, change: Change) -> Result<bool, ActError> {
        if !matches!(plan.state, PlanState::Proposed | PlanState::Accepted) {
            return Ok(false);
        }
        // Asked of git before anything is written: a branch the remote doesn't have changes nothing of the plan.
        let toward = match &change.toward {
            Some(toward) => {
                let pointed = self.local.pointed_at(&plan.task, toward.as_deref());
                Some(pointed.await)
            }
            None => None,
        };
        let (id, by) = (plan.id.clone(), actor_id.to_owned());
        let system = self.instance.system_id.clone();
        let (moved, changed, also) = (change.moved, change.parameters, change.also);
        let there = self.there(Whose::Project(&plan.project)).await?;
        let written = self.ledger.write(None, move |writing| {
            let now = Plan::now(writing, &id)?;
            let waits = match now.state {
                PlanState::Proposed => false,
                PlanState::Accepted => true,
                _ => return Ok(None),
            };
            let parameters = changed(&now.parameters)?;
            // Started, it can still be changed while its first step waits for a place, nothing of it begun: its run with it.
            if waits {
                if let Some(worker) = now.parameters.text_of("workerId") {
                    placement(writing, &now, &parameters, (On::Worker(worker), &there))?;
                }
                if !change_waiting(writing, &now.task, &parameters, &by)? {
                    return Ok(None);
                }
            }
            if let Some(toward) = toward {
                set_toward(writing, &system, &toward?)?;
            }
            now.holds(writing, &parameters, &by)?;
            if !waits {
                // Changed so that the place chosen for it can't take it, its countdown stops.
                hold_if_unfit(writing, (&id, &by), &there)?;
            }
            also(writing, &now)?;
            Ok::<_, ActError>(Some(waits))
        });
        let Some(waits) = written.await? else {
            return Ok(false);
        };
        if !waits {
            self.wake();
        } else if moved {
            // Moved between a worktree and its checkout as it waits: placed again now (ADR-091).
            self.checkouts.moved();
        }
        Ok(true)
    }
}
