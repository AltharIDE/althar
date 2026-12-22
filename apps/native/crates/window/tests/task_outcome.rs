//! What a task came to (the renderer's `shared/tasks/outcome.ts`, on the contract's `pictures/screenshots.ts`): its story, its
//! persistent collection of pictures, what was checked, and the issues it came from.

use althar_contract::{ThreadItem, ThreadSnapshot};
use althar_window::features::task::issues::{issues_of, merges, waiting_issues};
use althar_window::features::task::outcome::{Outcome, outcome_of};
use serde_json::{Value, json};

fn lay(mut base: Value, over: Value) -> Value {
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn snapshot(task: Value, reports: Vec<Value>) -> ThreadSnapshot {
    let base = json!({
        "id": "t1", "title": "Add a retry", "description": "", "request": null, "kind": "change",
        "slug": "add-a-retry", "state": "active", "branch": "althar/add-a-retry",
        "worktree": "/w/kestrel", "baseRef": "main", "phase": "ready", "waits": null,
        "queued": null, "steps": [], "lead": null, "step": null, "stepAt": null,
        "startedAt": null, "settledAt": null, "issue": null, "changes": [], "files": [],
        "commits": 0, "here": [], "merged": [], "actions": [], "planId": null, "runnables": [],
        "launches": [], "resolveConflicts": { "task": null, "project": false },
        "allowEverything": { "task": false, "project": false },
    });
    serde_json::from_value(json!({
        "threadId": "th1", "cursor": 10, "project": { "id": "p1", "name": "kestrel" }, "host": null,
        "task": lay(base, task), "session": null, "attention": [], "items": [], "earlier": false,
        "reports": reports,
    }))
    .unwrap_or_else(|failed| panic!("a thread: {failed}"))
}

fn shot(view: &str, over: Value) -> Value {
    lay(
        json!({
            "kind": "screenshot", "view": view, "caption": view, "command": null, "exit": null,
            "text": null, "dropped": 0,
            "picture": {
                "digest": view, "mediaType": "image/png", "bytes": 1, "width": 1, "height": 1,
                "name": null, "unkept": null,
            },
        }),
        over,
    )
}

fn failed(view: &str) -> Value {
    let picture = json!({
        "digest": null, "mediaType": "image/gif", "bytes": 1, "width": null, "height": null,
        "name": null, "unkept": "too_large",
    });
    shot(view, json!({ "picture": picture }))
}

fn report(sequence: u32, evidence: Vec<Value>, over: Value) -> Value {
    let content = json!({
        "step": "implement", "round": 1, "summary": format!("Round {sequence}"), "built": null,
        "evidence": evidence, "findings": [], "unverified": null, "verdict": null, "change": null,
        "gallery": { "mode": "patch" },
    });
    json!({
        "id": format!("r{sequence}"), "sequence": sequence, "kind": "step_result", "agentId": "codex",
        "createdAt": "2026-11-01T10:00:00.000Z", "content": lay(content, over),
    })
}

fn made(reports: Vec<Value>) -> Outcome {
    outcome_of(&snapshot(json!({}), reports), &[])
}

fn keys(outcome: &Outcome) -> Vec<&str> {
    outcome.shots.iter().map(|one| one.key.as_str()).collect()
}

fn original() -> Value {
    let twelve = (1..=12).map(|n| shot(&format!("Screen {n}"), json!({})));
    report(1, twelve.collect(), json!({}))
}

#[test]
fn keeps_all_twelve_screens_when_an_amendment_adds_three_button_details() {
    let details = ["Hover", "Focus", "Pressed"].map(|view| shot(view, json!({})));
    let now = made(vec![original(), report(2, details.to_vec(), json!({}))]);
    assert_eq!(now.shots.len(), 15);
    assert_eq!(keys(&now)[..2], ["Screen 1", "Screen 2"]);
    assert_eq!(keys(&now)[12..], ["Hover", "Focus", "Pressed"]);
}

#[test]
fn updates_stable_views_in_place_even_when_captions_change() {
    let again = shot(
        "Screen 1",
        json!({ "caption": "Panel with the new button" }),
    );
    let now = made(vec![
        original(),
        report(2, vec![again, shot("Button detail", json!({}))], json!({})),
    ]);
    assert_eq!(now.shots.len(), 13);
    let first = &now.shots[0];
    assert_eq!(
        (
            first.key.as_str(),
            first.id.as_str(),
            first.caption.as_str()
        ),
        ("Screen 1", "r2:0", "Panel with the new button")
    );
    assert_eq!(now.shots[1].id, "r1:1");
}

#[test]
fn retires_and_invalidates_only_explicitly_named_views() {
    let before = report(
        1,
        vec![
            shot("Panel", json!({ "before": true })),
            shot("Panel", json!({})),
            shot("Other", json!({})),
        ],
        json!({}),
    );
    let gallery = |gallery: Value| json!({ "gallery": gallery });
    let invalid = report(
        2,
        vec![],
        gallery(json!({ "mode": "patch", "invalidate": ["Panel"] })),
    );
    let now = made(vec![before.clone(), invalid.clone()]);
    let stale: Vec<&str> = now
        .shots
        .iter()
        .filter(|one| one.note.is_some())
        .map(|one| one.key.as_str())
        .collect();
    assert_eq!(stale, ["Panel:before", "Panel"]);
    let gone = report(
        3,
        vec![],
        gallery(json!({ "mode": "patch", "remove": ["Panel"] })),
    );
    let now = made(vec![before.clone(), invalid.clone(), gone]);
    assert_eq!(keys(&now), ["Other"]);
    let retaken = report(3, vec![shot("Panel", json!({}))], json!({}));
    let now = made(vec![before, invalid, retaken]);
    let panel = now.shots.iter().find(|one| one.key == "Panel").unwrap();
    assert_eq!(panel.note, None);
}

#[test]
fn starts_a_different_selection_only_on_explicit_replacement() {
    let replace = json!({ "gallery": { "mode": "replace" } });
    let redesigned = vec![shot("Redesigned panel", json!({}))];
    let now = made(vec![original(), report(2, redesigned, replace.clone())]);
    assert_eq!(keys(&now), ["Redesigned panel"]);
    assert!(
        made(vec![original(), report(2, vec![], replace)])
            .shots
            .is_empty()
    );
    assert_eq!(
        made(vec![original(), report(2, vec![], json!({}))])
            .shots
            .len(),
        12
    );
}

#[test]
fn keeps_usable_evidence_when_a_retake_or_an_entire_replacement_fails() {
    for mode in ["patch", "replace"] {
        let retake = report(
            2,
            vec![failed("Screen 1")],
            json!({ "gallery": { "mode": mode } }),
        );
        let now = made(vec![original(), retake]);
        assert_eq!(now.shots.len(), 12, "{mode}");
        assert_eq!(now.shots[0].id, "r1:0");
        assert!(now.shots[0].note.is_some());
    }
}

#[test]
fn says_what_it_is_in_the_words_its_lead_last_gave_it() {
    let note = json!({
        "kind": "note", "caption": "Tests pass", "picture": null, "command": null, "exit": null,
        "text": "All 12", "dropped": 0,
    });
    let first = report(
        1,
        vec![note],
        json!({ "built": "A retry.\n\nIt waits twice.", "unverified": ["On Windows"] }),
    );
    let last = report(2, vec![], json!({ "unverified": [] }));
    let now = made(vec![first.clone(), last]);
    let story = now.story.clone().unwrap();
    assert_eq!(
        (story.lede.as_str(), story.rest.as_str()),
        ("A retry.", "It waits twice.")
    );
    assert_eq!(now.checked.len(), 1);
    assert!(
        now.unverified.is_empty(),
        "the last list it said, even empty"
    );
    // In several repositories, each description follows under its name.
    let several = report(
        3,
        vec![],
        json!({ "descriptions": { "api": "The API waits.", "web": "The page says so." } }),
    );
    let story = made(vec![first, several]).story.unwrap();
    assert_eq!(story.lede, "A retry.");
    assert_eq!(
        story.rest,
        "# api\n\nThe API waits.\n\n# web\n\nThe page says so."
    );
    assert!(!made(vec![]).tells());
}

#[test]
fn a_task_from_a_runtime_before_has_its_one_issue_and_one_with_no_merge_offers_none() {
    let issue = json!({
        "key": "KES-1", "ref": "KES-1", "product": "linear", "title": "Retry", "url": "https://linear.app/1",
        "status": { "name": "Todo", "category": "todo" }, "priority": null, "container": null,
    });
    let task = snapshot(json!({ "issue": issue, "issuePartOf": true }), vec![]).task;
    let issues = issues_of(&task);
    assert_eq!(issues.len(), 1);
    assert_eq!(
        (issues[0].key.as_str(), issues[0].part_of),
        ("KES-1", Some(true))
    );
    assert!(merges(&task));
    assert!(!merges(&snapshot(json!({ "end": "none" }), vec![]).task));
    assert!(!merges(&snapshot(json!({ "kind": "plain" }), vec![]).task));
}

#[test]
fn files_all_only_the_issues_still_waiting() {
    let draft = |id: &str, state: &str| -> ThreadItem {
        serde_json::from_value(json!({
            "id": id, "sequence": 1, "kind": "issue_draft", "agentId": null,
            "createdAt": "2026-11-01T10:00:00.000Z",
            "content": {
                "draftId": id, "title": format!("Issue {id}"), "body": "", "container": "KES",
                "tracker": "Linear", "product": "linear", "labels": [], "priority": null, "issue": null,
                "error": null, "state": state, "revision": 2,
            },
        }))
        .unwrap()
    };
    let waiting = waiting_issues(&[
        draft("a", "pending"),
        draft("b", "filed"),
        draft("c", "pending"),
    ]);
    let ids: Vec<&str> = waiting.iter().map(|one| one.draft_id.as_str()).collect();
    assert_eq!(ids, ["a", "c"]);
    assert_eq!(waiting[0].revision, Some(2));
}
