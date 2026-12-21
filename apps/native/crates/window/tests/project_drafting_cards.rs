#![cfg(feature = "wip-project")]
//! A task's card while the coordinator drafts it (`tests/renderer/features/project/draftingCards.test.tsx`): what drafting
//! is at (`phaseOf`), and a card read as being drafted. The cases that run `useDraftingCards` or draw `DraftingCard` are
//! the view model's and the view's.

mod board_fixtures;

use althar_contract::{Draft, DraftStep, TaskCard};
use althar_window::features::project::drafting_card::{
    LaunchPhase, being_drafted, draft_of_card, phase_of,
};
use board_fixtures::{decoded, over, task_json};
use serde_json::{Value, json};

fn step(agent_id: &str, model: Option<&str>) -> DraftStep {
    DraftStep {
        agent_id: agent_id.to_owned(),
        model: model.map(str::to_owned),
        effort: None,
        ..DraftStep::default()
    }
}

fn draft(more: impl FnOnce(&mut Draft)) -> Draft {
    let mut draft = Draft {
        key: "draft_1".to_owned(),
        ..Draft::default()
    };
    more(&mut draft);
    draft
}

fn card(with: Value) -> TaskCard {
    decoded(over(task_json(json!({})), with))
}

#[test]
fn describes_the_incoming_draft_through_its_brief_sizing_team_and_completed_plan() {
    let lead = step("claude-code", None);
    let review = step("codex", None);
    assert_eq!(phase_of(&draft(|_| {})), LaunchPhase::Writing);
    assert_eq!(phase_of(&draft(|d| d.brief = true)), LaunchPhase::Sizing);
    assert_eq!(
        phase_of(&draft(|d| {
            d.brief = true;
            d.planning = true;
        })),
        LaunchPhase::Lead
    );
    assert_eq!(
        phase_of(&draft(|d| {
            d.brief = true;
            d.planning = true;
            d.lead = Some(lead.clone());
        })),
        LaunchPhase::Review
    );
    assert_eq!(
        phase_of(&draft(|d| {
            d.brief = true;
            d.planned = true;
            d.lead = Some(lead.clone());
        })),
        LaunchPhase::End
    );
    assert_eq!(
        phase_of(&draft(|d| {
            d.brief = true;
            d.planning = true;
            d.lead = Some(lead.clone());
            d.no_review = true;
        })),
        LaunchPhase::End
    );
    assert_eq!(
        phase_of(&draft(|d| {
            d.brief = true;
            d.planning = true;
            d.lead = Some(lead.clone());
            d.review = Some(review.clone());
        })),
        LaunchPhase::End
    );
}

#[test]
fn says_a_card_read_as_being_drafted_with_nothing_live_to_fill_it_is_being_drafted_and_holds_it_by_its_task()
 {
    let drafting = card(json!({
        "taskId": "t1", "slug": "explore", "title": "Explore", "phase": "drafting", "plan": null,
    }));
    assert!(being_drafted(&drafting));
    let draft = draft_of_card(&drafting);
    assert_eq!(draft.key, "task:t1");
    assert_eq!(draft.task_id.as_deref(), Some("t1"));
    assert_eq!(draft.title.as_deref(), Some("Explore"));
    assert!(draft.brief);
    assert!(!draft.planned);
    assert_eq!(phase_of(&draft), LaunchPhase::Sizing);
    // No plan came, or discarded: the card says so itself.
    assert!(!being_drafted(&card(
        json!({ "taskId": "t1", "phase": "drafting", "unplanned": true })
    )));
    assert!(!being_drafted(&card(
        json!({ "taskId": "t1", "phase": "settled", "discarded": true })
    )));
}

#[test]
fn follows_drafting_through_brief_sizing_lead_review_and_ending_allowing_review_to_be_omitted() {
    let lead = step("claude-code", Some("claude-opus-5-5"));
    let base = draft(|d| d.key = "draft".to_owned());
    let with = |more: &dyn Fn(&mut Draft)| {
        let mut one = base.clone();
        more(&mut one);
        one
    };
    assert_eq!(phase_of(&base), LaunchPhase::Writing);
    assert_eq!(phase_of(&with(&|d| d.brief = true)), LaunchPhase::Sizing);
    assert_eq!(
        phase_of(&with(&|d| {
            d.brief = true;
            d.planning = true;
        })),
        LaunchPhase::Lead
    );
    assert_eq!(
        phase_of(&with(&|d| {
            d.brief = true;
            d.planning = true;
            d.lead = Some(lead.clone());
        })),
        LaunchPhase::Review
    );
    assert_eq!(
        phase_of(&with(&|d| {
            d.brief = true;
            d.planning = true;
            d.lead = Some(lead.clone());
            d.no_review = true;
        })),
        LaunchPhase::End
    );
    assert_eq!(
        phase_of(&with(&|d| {
            d.brief = true;
            d.planned = true;
            d.lead = Some(lead.clone());
        })),
        LaunchPhase::End
    );
    assert_eq!(
        phase_of(&with(&|d| {
            d.brief = true;
            d.planning = true;
            d.lead = Some(lead.clone());
            d.review = Some(lead.clone());
        })),
        LaunchPhase::End
    );
}
