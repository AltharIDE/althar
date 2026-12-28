//! What a preset holds of a task: its starting parts (packages/runtime/src/agents/models/presets.ts, `PresetParts`,
//! `partsOfPlan`), as they are kept, and as a task's plan has them.

use althar_kit::js;
use althar_record::fields;
use althar_record::json::Json;
use althar_wire::generated::{
    PresetParts, PresetPartsChecked, PresetPartsFolder, PresetPartsShelf, TaskEnd,
};

/// A preset's parts, as their row keeps them.
pub fn parts_json(parts: &PresetParts) -> Json {
    fields! {
        "folder" => parts.folder.as_str(),
        "checked" => parts.checked.as_str(),
        "end" if parts.end.as_ref().map(|end| end.as_str()),
        "shelf" => parts.shelf.as_str(),
        "lead" => parts.lead.clone(),
        "reviewer" => parts.reviewer.clone(),
        "effort" if parts.effort.clone(),
        "reviewerEffort" if parts.reviewer_effort.clone(),
        "brief" => parts.brief.as_str(),
        "reviews" if parts.reviews,
    }
}

/// The parts of a plan, as a preset holds them. Its ending goes in only where the person chose it, so one that took the
/// project's follows the project later.
pub fn of_plan(plan: &Json, shelf: Option<&str>, brief: &str) -> PresetParts {
    let is = |field: &str| plan.get(field) == Some(&Json::Bool(true));
    let (here, reads, after) = (is("here"), is("reads"), is("reviewAfterMerge"));
    let step = |key: &str| match plan.get("steps") {
        Some(Json::List(steps)) => (steps.iter()).find(|step| step.text_of("key") == Some(key)),
        _ => None,
    };
    let named = |step: &Json| {
        let agent = step.text_of("agentId").unwrap_or("undefined");
        format!("{agent}/{}", step.text_of("model").unwrap_or("default"))
    };
    let review = step("review");
    let skipped = |step: &Json| step.get("skipped") == Some(&Json::Bool(true)) && !after;
    let first_lines: Vec<&str> = brief.split('\n').take(3).collect();
    PresetParts {
        folder: match plan.text_of("worksIn") {
            _ if reads || here => PresetPartsFolder::Copy,
            Some("checkout") => PresetPartsFolder::Local,
            _ => PresetPartsFolder::Worktree,
        },
        checked: match review {
            None => PresetPartsChecked::None,
            Some(step) if skipped(step) => PresetPartsChecked::None,
            Some(_) if after => PresetPartsChecked::After,
            Some(_) => PresetPartsChecked::Before,
        },
        end: is("endChosen").then(|| match plan.text_of("end") {
            Some("draft") => TaskEnd::Draft,
            Some("ready") => TaskEnd::Ready,
            None if here => TaskEnd::Here,
            _ => TaskEnd::None,
        }),
        shelf: match shelf {
            Some("scratch") => PresetPartsShelf::Scratch,
            _ => PresetPartsShelf::Board,
        },
        lead: step("implement").map(named),
        reviewer: review.map(named),
        effort: None,
        reviewer_effort: None,
        brief: js::trim(&first_lines.join("\n")).to_owned(),
        reviews: reads.then_some(true),
        extra: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(plan: &str, shelf: Option<&str>) -> String {
        let plan = Json::parse(plan).expect("a plan");
        parts_json(&of_plan(&plan, shelf, " One\ntwo \nthree\nfour")).text()
    }

    #[test]
    fn a_plan_with_no_parts_said_is_a_change_nothing_checks() {
        assert_eq!(
            parts(r#"{"steps":[]}"#, None),
            r#"{"folder":"worktree","checked":"none","shelf":"board","lead":null,"reviewer":null,"brief":"One\ntwo \nthree"}"#
        );
    }

    #[test]
    fn its_ending_is_a_presets_only_where_the_person_chose_it() {
        let plan = r#"{"steps":[{"key":"implement","agentId":"codex","model":null},{"key":"review","agentId":"claude","model":"opus","skipped":true}],"end":null,"here":true"#;
        assert_eq!(
            parts(&format!("{plan}}}"), Some("scratch")),
            r#"{"folder":"copy","checked":"none","shelf":"scratch","lead":"codex/default","reviewer":"claude/opus","brief":"One\ntwo \nthree"}"#
        );
        let chosen = parts(
            &format!(r#"{plan},"endChosen":true,"reviewAfterMerge":true}}"#),
            None,
        );
        assert!(
            chosen
                .starts_with(r#"{"folder":"copy","checked":"after","end":"here","shelf":"board""#)
        );
    }
}
