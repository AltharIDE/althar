//! `tune_preset`: one of the built-in presets tuned as the person's own, on their word, as Settings does (`tune_preset`,
//! packages/runtime/src/coordinator/coordinator.ts): who leads it and who reviews it, at what effort, and its brief. What a call
//! leaves out stays as they had it; null puts that part back to the built-in's.

use althar_kit::js;
use althar_rt_place::agents::models::preferences::agents_off;
use althar_rt_place::agents::models::presets::{Preset, PresetModels, describe, presets_in};
use althar_rt_place::agents::models::usable::usable_models;
use althar_rt_place::presets::{reset, tune};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};
use althar_wire::generated::PresetTuning;

use super::planner::{Planner, Planning, text};
use crate::picks::{Asked, Pick};

/// Who a step of a preset is: `agent/model`, and its effort; none of either is picked as for any step.
#[derive(Default)]
struct Tuned {
    named: Option<String>,
    effort: Option<String>,
}

/// A built-in preset, by its id or its name.
fn built_in(presets: Vec<Preset>, named: &str) -> Option<Preset> {
    let lower = js::trim(named).to_lowercase();
    let is = |one: &Preset| one.builtin && (one.id == named || one.name.to_lowercase() == lower);
    presets.into_iter().find(is)
}

impl Planner {
    async fn preset(&self, access: &Access, named: &str) -> Result<Preset, Failure> {
        let (project, id) = (access.project_id.clone(), named.to_owned());
        let preset =
            self.read(move |connection| Ok(built_in(presets_in(connection, Some(&project))?, &id)));
        preset.await?.ok_or_else(|| {
            Failure::Refused(format!(
                "“{named}” isn’t a built-in preset: Chat, Change, Small change, Review a PR or Prototype. The person changes their own in Settings."
            ))
        })
    }

    /// A step as said now, `was` where nothing was said of it.
    async fn tuned(
        &self,
        access: &Access,
        (said, name): (Option<&Json>, &str),
        was: Tuned,
    ) -> Result<Tuned, Failure> {
        let step = match said {
            None => return Ok(was),
            Some(Json::Null) => return Ok(Tuned::default()),
            Some(step) => Pick::of(step),
        };
        let asked = Asked {
            used: Some(name),
            ..Asked::default()
        };
        let step = (self.picks.step_of(&access.project_id, &step, asked)).await?;
        let model = step.model.as_deref().unwrap_or("default");
        Ok(Tuned {
            named: Some(format!("{}/{model}", step.agent_id)),
            effort: step.effort,
        })
    }

    async fn tunes(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let named = text(&given, "preset").unwrap_or_default();
        let now = self.preset(&access, named).await?;
        let resets = matches!(given.field("reset"), Some(Json::Bool(true)));
        let id = now.id.clone();
        if resets {
            self.write(move |writing| reset(writing, &id)).await?;
        } else {
            // Each part as the person had it, unless named here.
            let parts = now.parts;
            let was = Tuned {
                named: parts.lead,
                effort: parts.effort.flatten(),
            };
            let lead = self.tuned(&access, (given.field("lead"), "its lead"), was);
            let lead = lead.await?;
            let was = Tuned {
                named: parts.reviewer,
                effort: parts.reviewer_effort.flatten(),
            };
            let review = self.tuned(&access, (given.field("review"), "its review"), was);
            let review = review.await?;
            let tuning = PresetTuning {
                lead: Some(lead.named),
                effort: Some(lead.effort),
                reviewer: Some(review.named),
                reviewer_effort: Some(review.effort),
                brief: match given.field("brief") {
                    None => Some(parts.brief),
                    Some(brief) => brief.text().map(str::to_owned),
                },
                ..PresetTuning::default()
            };
            self.write(move |writing| tune(writing, &id, &tuning))
                .await?;
        }
        let tuned = self.preset(&access, &now.id).await?;
        let (parts, project) = (&self.parts, Some(access.project_id.as_str()));
        let usable = usable_models(&parts.limits, &parts.plan_usage, project).await;
        let usable = usable.unwrap_or_default();
        let said = self.read(move |connection| {
            let off = agents_off(connection)?;
            Ok(describe(&tuned.parts, &PresetModels::new(&usable, &off)))
        });
        let (said, name) = (said.await?, tuned.name);
        let how = match (resets, tuned.tuned) {
            (true, _) => "is back to the built-in",
            (false, true) => "is tuned as theirs",
            (false, false) => "is as built in",
        };
        Ok(Answer::Text(format!("{name} {how}: {said}.")))
    }
}

/// `tune_preset`.
pub(super) async fn tune_preset(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.tunes(call).await
}
