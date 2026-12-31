//! A plan with a preset's parts (a task is a conversation plus parts): picking another preset on the plan card changes the
//! plan's parts to match. A plan is its parameters, as its row keeps them.

use althar_record::fields;
use althar_record::json::Json;
use althar_wire::generated::{PresetParts, PresetPartsChecked, PresetPartsFolder};

use super::choice::{ModelPick, PresetModels, ReviewerPick};
use super::pick_of;

fn step<'a>(plan: &'a Json, key: &str) -> Option<&'a Json> {
    match plan.get("steps") {
        Some(Json::List(steps)) => steps.iter().find(|step| step.text_of("key") == Some(key)),
        _ => None,
    }
}

fn on(step: &Json) -> ModelPick {
    ModelPick {
        agent_id: step.text_of("agentId").unwrap_or_default().to_owned(),
        model: step.text_of("model").map(str::to_owned),
    }
}

/// What a named model is: as its agent lists it, where the models usable now are known.
fn listed(models: Option<&PresetModels<'_>>, pick: ModelPick) -> ModelPick {
    models.map_or(pick.clone(), |models| models.named(&pick))
}

/// The reviewer a preset's plan takes: none where nothing checks the work; the preset's own, else the plan's, whatever its
/// maker, else one picked as `reviewer_for` picks one, with why where it isn't the plan's. None too where a review is needed
/// and nobody but the lead's own model can give it: `plan_from_preset` then leaves its row skipped, and applying the preset
/// refuses.
pub fn reviewer_of_preset(
    before: &Json,
    parts: &PresetParts,
    models: Option<&PresetModels<'_>>,
) -> Option<ReviewerPick> {
    if parts.checked == PresetPartsChecked::None {
        return None;
    }
    if let Some(reviewer) = &parts.reviewer {
        return Some(listed(models, pick_of(reviewer)).into());
    }
    let review = step(before, "review").map(on);
    let lead = step(before, "implement").map(|lead| match &parts.lead {
        None => on(lead),
        Some(lead) => listed(models, pick_of(lead)),
    });
    match lead.zip(models) {
        None => review.map(ReviewerPick::from),
        Some((lead, models)) => models.reviewer_for(&lead, review.as_ref()),
    }
}

/// Sets a field where it is, or after the rest.
fn set(json: &mut Json, name: &str, value: impl Into<Json>) {
    json.set_before(name, value, &[]);
}

fn put(step: &mut Json, pick: &ModelPick) {
    set(step, "agentId", pick.agent_id.as_str());
    set(step, "model", pick.model.clone());
}

fn effort(effort: &Option<Option<String>>) -> Option<&str> {
    effort.as_ref()?.as_deref()
}

/// A plan with a preset's parts: its lead and reviewer where the preset names them, its review kept, run after the merge or
/// skipped as Checked by says, its ending (the preset's own where it has one, else the project's, `project_end`, where that
/// is known, else the plan's as it was), and where it works, a copy being a quick task's place. A preset that checks nothing
/// leaves no review step.
pub fn plan_from_preset(
    before: &Json,
    parts: &PresetParts,
    models: Option<&PresetModels<'_>>,
    project_end: Option<Option<&str>>,
) -> Json {
    let implement = step(before, "implement").map(|lead| {
        let was = on(lead);
        let tuned = parts
            .lead
            .as_ref()
            .map(|named| listed(models, pick_of(named)));
        let mut lead = lead.clone();
        if let Some(tuned) = &tuned {
            put(&mut lead, tuned);
        }
        // The person's effort for its lead, where they tuned one; none tuned, an effort for another model than it had goes,
        // so the new one runs at the person's or its own default.
        if let Some(effort) = effort(&parts.effort) {
            set(&mut lead, "effort", effort);
        } else if lead.text_of("effort").is_some() && tuned.is_some_and(|tuned| tuned != was) {
            set(&mut lead, "effort", Json::Null);
        }
        set(&mut lead, "skipped", false);
        lead
    });
    let review = step(before, "review");
    let picked = reviewer_of_preset(before, parts, models);
    let reviewing = match &picked {
        // Nothing checks the work, so no review row to add back; a review of a pull request keeps its own second row,
        // skipped.
        _ if parts.checked == PresetPartsChecked::None => {
            let kept = review.filter(|_| parts.reviews == Some(true));
            kept.map(|review| {
                let mut review = review.clone();
                set(&mut review, "skipped", true);
                review
            })
        }
        // Nobody to review it: its row is there to add back.
        None => {
            let none = || fields! { "agentId" => "claude-code", "model" => Json::Null };
            let mut review = review.cloned().unwrap_or_else(none);
            set(&mut review, "key", "review");
            set(&mut review, "skipped", true);
            Some(review)
        }
        Some(ReviewerPick { pick, .. }) => {
            // Its effort was for the model it had.
            let same = review.filter(|review| on(review) == *pick);
            let mut review = same.cloned().unwrap_or_else(|| fields! {});
            put(&mut review, pick);
            if let Some(effort) = effort(&parts.reviewer_effort) {
                set(&mut review, "effort", effort);
            }
            set(&mut review, "key", "review");
            // After the merge, nothing waits on it before: skipped in the run, read once the work merged.
            set(
                &mut review,
                "skipped",
                parts.checked == PresetPartsChecked::After,
            );
            Some(review)
        }
    };
    let mut plan = before.clone();
    let leaves = [
        "reviewAfterMerge",
        "smallChange",
        "here",
        "worksIn",
        "endChosen",
        "reviewerNote",
    ];
    for field in leaves {
        plan.remove(field);
    }
    let steps: Vec<Json> = implement.into_iter().chain(reviewing).collect();
    set(&mut plan, "steps", steps);
    // An ending the preset has is the person's own; without one, the project's, else the plan's as it was. Kept on this Mac
    // is `here`, below.
    let own = parts.end.as_ref().map(|end| end.as_str());
    let was = before.get("end").map(|_| before.text_of("end"));
    let ending = own.map(Some).or(project_end).or(was);
    match ending {
        None => drop(plan.remove("end")),
        Some(ending) => set(&mut plan, "end", ending.filter(|ending| *ending != "here")),
    }
    // Only a preset's own ending is chosen; one taken from the project follows it again when saved.
    if own.is_some() {
        set(&mut plan, "endChosen", true);
    }
    if parts.checked == PresetPartsChecked::After {
        set(&mut plan, "reviewAfterMerge", true);
    }
    // A line for its card while the reviewer it is about stays (`reviewerNote` names it); one from before stays with it.
    if let Some(ReviewerPick { pick, note }) = &picked {
        let kept = before.get("reviewerNote").filter(|note| on(note) == *pick);
        let note = note.as_deref().map(|why| {
            fields! {
                "agentId" => pick.agent_id.as_str(),
                "model" => pick.model.clone(),
                "why" => why,
            }
        });
        if let Some(note) = note.or_else(|| kept.cloned()) {
            set(&mut plan, "reviewerNote", note);
        }
    }
    let here = ending == Some(Some("here"));
    if parts.folder == PresetPartsFolder::Copy || here {
        set(&mut plan, "here", true);
    }
    if parts.folder != PresetPartsFolder::Copy {
        let local = parts.folder == PresetPartsFolder::Local;
        set(
            &mut plan,
            "worksIn",
            if local { "checkout" } else { "worktree" },
        );
    }
    plan
}
