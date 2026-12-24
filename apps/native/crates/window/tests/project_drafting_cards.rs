//! A task's card while the coordinator drafts it (`tests/renderer/features/project/draftingCards.test.tsx`): what drafting
//! is at (`phaseOf`), and a card read as being drafted. The cases that run `useDraftingCards` or draw `DraftingCard` are
//! the view model's and the view's.

mod board_fixtures;

use std::collections::HashMap;
use std::rc::Rc;

use althar_contract::{Draft, DraftStep, TaskCard, ThreadItem};
use althar_window::features::project::drafting_card::{
    Ended, LaunchPhase, being_drafted, draft_of_card, ended_of, phase_of, place, stand_in_id,
};
use althar_window::shared::cards::holders::newest_waiting;
use althar_window::shared::items::model::id_of;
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

fn said(id: &str, at: &str) -> Value {
    json!({
        "id": id, "sequence": 1, "createdAt": at, "agentId": null, "kind": "user_message",
        "content": { "text": "Add a retry", "links": [], "pictures": [], "files": [] },
    })
}

fn task_item(id: &str, with: Value) -> Value {
    json!({
        "id": id, "sequence": 2, "createdAt": "2026-10-01T10:01:00.000Z", "agentId": null, "kind": "task",
        "content": over(task_json(json!({})), with),
    })
}

fn items(all: Vec<Value>) -> Rc<Vec<ThreadItem>> {
    Rc::new(serde_json::from_value(Value::Array(all)).unwrap_or_else(|failed| panic!("{failed}")))
}

fn ids(items: &[ThreadItem]) -> Vec<&str> {
    items.iter().map(id_of).collect()
}

fn of_task(task: &str) -> Draft {
    draft(|draft| {
        draft.key = format!("draft_{task}");
        draft.task_id = Some(task.to_owned());
        draft.title = Some("Add a retry".to_owned());
        draft.slug = Some("add-a-retry".to_owned());
    })
}

#[test]
fn a_draft_not_yet_a_task_shows_after_the_thread() {
    let thread = items(vec![said("i1", "2026-10-01T10:00:00.000Z")]);
    let placed = place(&thread, &[draft(|_| {})], &mut HashMap::new());
    assert_eq!(placed.shown.len(), 1);
    assert_eq!(ids(&placed.items), ["i1"]);
}

#[test]
fn a_draft_that_is_a_task_stands_where_the_thread_was_until_its_card_is_read_there() {
    let mut heard = HashMap::new();
    let first = said("i1", "2026-10-01T10:00:00.000Z");
    let second = said("i2", "2026-10-01T10:02:00.000Z");
    let drafts = [of_task("t9")];
    place(&items(vec![first.clone()]), &drafts, &mut heard);
    // What the person says from then on comes after it.
    let placed = place(
        &items(vec![first.clone(), second.clone()]),
        &drafts,
        &mut heard,
    );
    assert_eq!(ids(&placed.items), ["i1", &stand_in_id("t9"), "i2"]);
    assert!(placed.shown.is_empty());
    let ThreadItem::TaskItem(stands) = &placed.items[1] else {
        panic!("a task's card stands there");
    };
    let filled = placed
        .in_place(&stands.content)
        .expect("its draft fills it");
    assert_eq!(filled.key, "draft_t9");
    // Its card read, that is where it shows.
    let card = task_item(
        "i3",
        json!({ "taskId": "t9", "phase": "drafting", "plan": null }),
    );
    let placed = place(&items(vec![first, card, second]), &drafts, &mut heard);
    assert_eq!(ids(&placed.items), ["i1", "i3", "i2"]);
}

#[test]
fn a_plan_that_is_in_is_the_threads_card() {
    let mut planned = of_task("t1");
    planned.planned = true;
    let thread = items(vec![task_item("i1", json!({}))]);
    let placed = place(&thread, &[planned], &mut HashMap::new());
    assert!(placed.in_place(&card(json!({}))).is_none());
}

#[test]
fn a_card_read_before_its_draft_is_heard_to_be_its_task_is_filled_by_the_draft_of_its_title() {
    let thread = items(vec![task_item(
        "i1",
        json!({ "phase": "drafting", "plan": null }),
    )]);
    let live = draft(|draft| draft.title = Some("Add a retry".to_owned()));
    let placed = place(&thread, &[live], &mut HashMap::new());
    assert!(placed.shown.is_empty());
    let read = card(json!({ "phase": "drafting", "plan": null }));
    assert_eq!(placed.in_place(&read).unwrap().key, "draft_1");
    // With nothing live to fill it, it says it is being drafted all the same.
    let placed = place(&thread, &[], &mut HashMap::new());
    assert_eq!(placed.in_place(&read).unwrap().key, "task:t1");
}

#[test]
fn a_draft_is_over_only_where_it_says_so_not_where_it_says_it_isnt() {
    let said = |discarded, unplanned| {
        draft(|d| {
            d.discarded = discarded;
            d.unplanned = unplanned;
        })
    };
    // As the runtime sends one being written.
    assert_eq!(ended_of(&said(Some(false), Some(false)), false), None);
    assert_eq!(ended_of(&said(None, None), false), None);
    assert_eq!(
        ended_of(&said(Some(false), Some(true)), false),
        Some(Ended::Unplanned)
    );
    assert_eq!(
        ended_of(&said(Some(true), Some(true)), false),
        Some(Ended::Discarded)
    );
    assert_eq!(ended_of(&said(None, None), true), Some(Ended::Discarded));
}

#[test]
fn what_keeps_a_place_shows_under_the_newest_card_that_waits_for_one() {
    let queued = json!({ "atOnce": 1, "busy": 1 });
    let waits =
        |id: &str, thread: &str| task_item(id, json!({ "threadId": thread, "queued": queued }));
    let runs = task_item("i3", json!({ "threadId": "th3" }));
    let last = said("i4", "2026-10-01T10:02:00.000Z");
    assert_eq!(
        newest_waiting(&items(vec![
            waits("i1", "th1"),
            waits("i2", "th2"),
            runs.clone(),
            last
        ])),
        Some("th2".to_owned())
    );
    assert_eq!(newest_waiting(&items(vec![runs])), None);
}
