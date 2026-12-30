//! Which tasks are planned small, for the quick lane (packages/runtime/src/workflow/busy/quickLane.ts): one place beyond the
//! number, so a one-line fix never waits behind long tasks. A lead at a light effort has it, where its plan says the change is
//! small or has no review to do.

use althar_record::json::Json;

/// How many places beyond the number tasks planned small may take.
pub(super) const QUICK_LANE: i64 = 1;

/// The efforts that count as light, across agents.
const LIGHT: [&str; 2] = ["minimal", "low"];

/// Whether a run's parameters, as the store keeps them, plan a small task. What can't be read isn't small: it waits as every
/// task does.
pub(super) fn planned_small(parameters: &str) -> bool {
    let Ok(read) = Json::parse(parameters) else {
        return false;
    };
    let Some(Json::List(steps)) = read.get("steps") else {
        return false;
    };
    let of = |key: &'static str| {
        (steps.iter()).filter(move |step| step.get("key") == Some(&Json::from(key)))
    };
    let skipped = |step: &Json| step.get("skipped") == Some(&Json::Bool(true));
    let mut leads = of("implement");
    let (Some(lead), None) = (leads.next(), leads.next()) else {
        return false;
    };
    let light = |effort: Option<&Json>| matches!(effort, Some(Json::Text(effort)) if LIGHT.contains(&effort.as_str()));
    if skipped(lead) || !light(lead.get("effort")) {
        return false;
    }
    read.get("smallChange") == Some(&Json::Bool(true)) || of("review").all(skipped)
}

#[cfg(test)]
mod tests {
    use super::planned_small;

    const LEAD: &str = r#"{"key":"implement","effort":"low","skipped":false}"#;
    const REVIEW: &str = r#"{"key":"review","effort":"low","skipped":false}"#;
    const NO_REVIEW: &str = r#"{"key":"review","effort":"low","skipped":true}"#;

    fn plan(steps: &[&str]) -> bool {
        planned_small(&format!(r#"{{"steps":[{}]}}"#, steps.join(",")))
    }

    #[test]
    fn a_light_lead_with_no_review_to_do_is_small() {
        assert!(plan(&[LEAD]));
        assert!(plan(&[&LEAD.replace("low", "minimal")]));
        assert!(plan(&[LEAD, NO_REVIEW]));
        assert!(!plan(&[LEAD, REVIEW]));
        assert!(!plan(&[LEAD, NO_REVIEW, REVIEW]));
    }

    #[test]
    fn one_said_to_be_small_keeps_its_review() {
        let said = |lead: &str| {
            planned_small(&format!(
                r#"{{"smallChange":true,"steps":[{lead},{REVIEW}]}}"#
            ))
        };
        assert!(said(LEAD));
        assert!(!said(&LEAD.replace("low", "high")));
    }

    #[test]
    fn one_whose_lead_works_harder_or_isnt_one_is_not() {
        for effort in ["\"medium\"", "\"high\"", "\"max\"", "null"] {
            assert!(!plan(&[&LEAD.replace("\"low\"", effort)]), "{effort}");
        }
        assert!(!plan(&[r#"{"key":"implement","skipped":false}"#]));
        assert!(!plan(&[]));
        assert!(!plan(&[NO_REVIEW]));
        assert!(!plan(&[&LEAD.replace("false", "true")]));
        assert!(!plan(&[LEAD, LEAD]));
    }

    #[test]
    fn what_cant_be_read_is_not() {
        let odd = [
            "",
            "{",
            "null",
            "[]",
            "{}",
            r#"{"steps":{}}"#,
            r#"{"steps":[null,1,"implement"]}"#,
        ];
        for parameters in odd {
            assert!(!planned_small(parameters), "{parameters}");
        }
    }
}
