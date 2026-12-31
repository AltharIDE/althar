//! What a change of a task's team says in its thread, after who made it: "changed the review to" a model
//! (packages/runtime/src/workflow/plans/teamWords.ts). A caller puts You, The coordinator or the lead before each.

use althar_rt_sessions::sessions::leading::Leads;

use crate::runs::record::Planned;
use crate::runs::team::{Reviews, TeamChanged};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamLine {
    /// Whether what it was done to came off, rather than changed.
    pub removed: bool,
    /// What it was done to: the lead or the review to a model, the review.
    pub thing: String,
    /// When it takes effect, where that isn't at once.
    pub note: Option<&'static str>,
}

/// Each change, in the order the dialog lists them: the lead, then the review. `named` says a choice's model as people know it.
pub fn team_changes(changed: &TeamChanged, named: impl Fn(&Planned) -> String) -> Vec<TeamLine> {
    let lead = changed.lead.as_ref().map(|changed| {
        let (lead, was) = (&changed.lead, &changed.was);
        // Only its effort moved: the model it is on is the one it had.
        let same_model = lead.agent_id == was.agent_id && lead.model == was.model;
        TeamLine {
            removed: false,
            thing: match same_model {
                true => format!(
                    "the lead’s effort to {}",
                    lead.effort.as_deref().unwrap_or("its default")
                ),
                false => format!("the lead to {}", named(lead)),
            },
            note: (changed.when == Leads::Next).then_some("It takes over from its next turn."),
        }
    });
    let review = changed
        .review
        .as_ref()
        .map(|changed| match &changed.reviewer {
            None => TeamLine {
                removed: true,
                thing: "the review".to_owned(),
                note: None,
            },
            Some(reviewer) => TeamLine {
                removed: false,
                thing: format!("the review to {}", named(reviewer)),
                note: match changed.when {
                    Reviews::Now => None,
                    Reviews::NextRound => Some("It starts from the next round."),
                    Reviews::NextShip => Some("It reads what ships next."),
                },
            },
        });
    lead.into_iter().chain(review).collect()
}

impl TeamLine {
    pub fn verb(&self) -> &'static str {
        match self.removed {
            true => "removed",
            false => "changed",
        }
    }

    /// As a sentence after its subject: "changed the review to" a model ". It starts from the next round."
    pub fn said(&self) -> String {
        let note = self
            .note
            .map(|note| format!(". {note}"))
            .unwrap_or_default();
        format!("{} {}{note}", self.verb(), self.thing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::team::{LeadChanged, ReviewChanged};

    fn step(agent_id: &str, model: Option<&str>, effort: Option<&str>) -> Planned {
        Planned {
            agent_id: agent_id.to_owned(),
            model: model.map(str::to_owned),
            effort: effort.map(str::to_owned),
        }
    }

    fn named(step: &Planned) -> String {
        format!(
            "{}/{}",
            step.agent_id,
            step.model.as_deref().unwrap_or("own")
        )
    }

    fn lead(lead: Planned, was: Planned, when: Leads) -> Vec<String> {
        let changed = TeamChanged {
            lead: Some(LeadChanged { lead, was, when }),
            review: None,
        };
        said(&changed)
    }

    fn review(model: Option<&str>, when: Reviews) -> Vec<String> {
        let changed = TeamChanged {
            lead: None,
            review: Some(ReviewChanged {
                reviewer: model.map(|model| step("claude-code", Some(model), None)),
                when,
            }),
        };
        said(&changed)
    }

    fn said(changed: &TeamChanged) -> Vec<String> {
        let lines = team_changes(changed, named);
        lines.iter().map(TeamLine::said).collect()
    }

    #[test]
    fn an_effort_alone_is_said_as_one_and_another_model_or_agent_as_the_lead() {
        let (now, large) = (Leads::Now, Some("large"));
        let on = |model, effort| step("claude-code", model, effort);
        assert_eq!(
            lead(on(large, Some("high")), on(large, None), now),
            ["changed the lead’s effort to high"]
        );
        assert_eq!(
            lead(on(large, None), on(large, Some("high")), now),
            ["changed the lead’s effort to its default"]
        );
        let small = on(Some("small"), None);
        assert_eq!(
            lead(small, on(large, Some("high")), Leads::Next),
            ["changed the lead to claude-code/small. It takes over from its next turn."]
        );
        assert_eq!(
            lead(step("codex", large, None), on(large, None), now),
            ["changed the lead to codex/large"]
        );
        assert_eq!(
            lead(on(None, None), on(large, None), now),
            ["changed the lead to claude-code/own"]
        );
        assert_eq!(
            lead(on(large, None), on(None, None), now),
            ["changed the lead to claude-code/large"]
        );
    }

    #[test]
    fn a_review_says_whether_it_came_off_and_when_another_reads() {
        assert_eq!(review(None, Reviews::Now), ["removed the review"]);
        let changed = "changed the review to claude-code/small";
        assert_eq!(review(Some("small"), Reviews::Now), [changed]);
        assert_eq!(
            review(Some("small"), Reviews::NextRound),
            [format!("{changed}. It starts from the next round.")]
        );
        assert_eq!(
            review(Some("small"), Reviews::NextShip),
            [format!("{changed}. It reads what ships next.")]
        );
    }
}
