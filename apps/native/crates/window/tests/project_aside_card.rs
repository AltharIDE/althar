#![cfg(feature = "wip-project")]
//! An aside the coordinator started (a quick job on Scratch, off the board), in its thread (`tests/renderer/features/
//! project/asideCard.test.tsx`): its own card, which never shows a task's steps or lead, says it is an aside on Scratch,
//! puts its result first, and opens beside the coordinator. Only where an aside stands, which its card says in a word
//! (`asideStateOf`), is a rule of its own: the cases render the card (`Card`), so the rest is the view's.

mod board_fixtures;

use althar_contract::TaskCard;
use althar_window::features::project::card::{AsideState, aside_state_of};
use board_fixtures::{decoded, over, task_json};
use serde_json::{Value, json};

fn aside(with: Value) -> TaskCard {
    decoded(over(
        task_json(json!({
            "scratch": true,
            "plan": { "id": "pln1", "steps": [], "startsAt": null, "reason": "It knows the code.", "end": null, "preset": "Chat" },
        })),
        with,
    ))
}

#[test]
fn says_it_is_an_aside_on_scratch_with_no_steps_and_no_lead_and_opens_beside_the_coordinator() {
    let card = aside(json!({
        "phase": "running",
        "latest": { "at": "2026-11-18T19:30:00.000Z", "by": "lead", "said": "Reading scripts/release.ts" },
    }));
    assert_eq!(aside_state_of(&card), AsideState::Running);
}

#[test]
fn puts_its_result_first_once_it_is_ready() {
    let card =
        aside(json!({ "phase": "ready", "answer": "It tags from the version.\nMore after." }));
    assert_eq!(aside_state_of(&card), AsideState::Ready);
}

#[test]
fn says_it_failed_where_its_lead_ended_unasked_and_the_person_stopping_it_is_a_stop() {
    let failed = aside(json!({ "phase": "stopped", "stopped": { "by": "althar", "at": null } }));
    assert_eq!(aside_state_of(&failed), AsideState::Failed);
    let stopped =
        aside(json!({ "phase": "stopped", "stopped": { "by": "interrupted", "at": null } }));
    assert_eq!(aside_state_of(&stopped), AsideState::Stopped);
}

#[test]
fn waits_for_its_checkout_as_an_aside_never_as_a_plan_with_its_steps() {
    let card = aside(json!({
        "phase": "running",
        "planWaits": true,
        "waitsForCheckout": { "why": "taken", "by": { "taskId": "t9", "title": "Fix the login loop" } },
    }));
    assert_eq!(aside_state_of(&card), AsideState::Waiting);
}

#[test]
fn shows_its_answer_not_the_words_its_lead_added_after_reporting_it() {
    let card = aside(json!({
        "phase": "ready",
        "summary": "It tags from the version.",
        "answer": "It tags from the version.",
        "latest": { "at": "2026-11-18T19:40:00.000Z", "by": "lead", "said": "Althar has your summary. Nothing was built." },
    }));
    assert_eq!(aside_state_of(&card), AsideState::Ready);
}

#[test]
fn keeps_its_result_when_the_person_keeps_it_for_later() {
    let card = aside(json!({ "phase": "kept", "answer": "It tags from the version." }));
    assert_eq!(aside_state_of(&card), AsideState::Kept);
}

#[test]
fn says_it_waits_for_the_connection_and_when_it_tries_again() {
    let card = aside(json!({
        "phase": "running",
        "reconnects": {
            "agentId": "claude-code", "service": "Anthropic", "offline": false,
            "next": "2026-11-18T19:45:00.000Z", "failure": null,
        },
        "latest": { "at": "2026-11-18T19:30:00.000Z", "by": "lead", "said": "Reading scripts/release.ts" },
    }));
    assert_eq!(aside_state_of(&card), AsideState::Paused);
}
