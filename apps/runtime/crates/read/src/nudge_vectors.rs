//! What a ready task's word is and what waits on the person, held to what the TypeScript says of the same
//! (`apps/runtime/compare/nudgeVectors.test.ts`).

use althar_wire::generated::HomeTask;
use serde_json::{Value, json};

use crate::attention::waiting_on;
use crate::calls::CallRow;
use crate::ready::{ReadyKind, ready_kind_of};

/// `over` with what it doesn't say as `base` has it.
fn with(base: Value, over: &Value) -> Value {
    let Value::Object(mut whole) = base else {
        panic!("a card is an object");
    };
    whole.extend(over.as_object().unwrap().clone());
    Value::Object(whole)
}

/// A card the vector gives in part.
fn task(given: &Value) -> HomeTask {
    let change = json!({
        "product": "github", "number": 113, "title": "Add a retry", "url": "https://github.com/acme/app/pull/113",
        "noun": "pull request", "short": "PR", "prefix": "#", "repository": "acme/app", "slug": null, "additions": null,
        "deletions": null, "changedFiles": null, "listening": true,
    });
    let reviewing = json!({
        "additions": null, "deletions": null, "blocking": 0, "findings": 0, "outside": false, "product": "github",
        "repository": "acme/app", "title": "Round", "url": "https://github.com/acme/app/pull/12", "verdict": null,
    });
    let base = json!({
        "taskId": "t", "threadId": "thread", "projectId": "p1", "title": "Round", "slug": "round", "state": "running",
        "kind": "change", "phase": "ready", "createdAt": "2026-11-12T09:00:00.000Z", "here": [], "branch": null,
        "change": null, "changed": null, "issue": null, "lead": null, "plan": null, "step": null, "summary": null,
        "waits": null, "queued": null,
    });
    let mut whole = with(base, given);
    for (part, rest) in [("change", change), ("reviewing", reviewing)] {
        if whole.get(part).is_some_and(Value::is_object) {
            whole[part] = with(rest, &whole[part]);
        }
    }
    serde_json::from_value(whole).unwrap()
}

fn vectors(kept: &str) -> Vec<Value> {
    let kept: Vec<Value> = serde_json::from_str(kept).unwrap();
    assert!(kept.len() > 100);
    kept
}

#[test]
fn a_ready_task_is_in_the_word_the_typescript_says() {
    for vector in vectors(include_str!("../tests/vectors/readyWords.json")) {
        let kind = ready_kind_of(&task(&vector["input"]));
        let findings = match kind {
            ReadyKind::Found(findings) => Some(findings),
            _ => None,
        };
        assert_eq!(vector["output"]["key"], kind.as_str(), "{vector}");
        assert_eq!(vector["output"]["findings"].as_f64(), findings, "{vector}");
    }
}

#[test]
fn what_waits_on_the_person_is_placed_as_the_typescript_places_it() {
    for vector in vectors(include_str!("../tests/vectors/waitingOn.json")) {
        let given = |of: &str| vector["input"][of].as_array().unwrap().clone();
        let tasks: Vec<HomeTask> = given("tasks").iter().map(task).collect();
        let own = |of: &Value, name: &str| of[name].as_str().map(str::to_owned);
        let call = |of: &Value| CallRow {
            id: own(of, "id").unwrap(),
            kind: "permission".to_owned(),
            payload: "{}".to_owned(),
            created_at: own(of, "createdAt").unwrap(),
            project_id: "p1".to_owned(),
            task_id: own(of, "taskId"),
            thread_id: "thread".to_owned(),
            task_title: None,
            task_slug: None,
            project_name: "App".to_owned(),
            asker_agent_id: None,
            asker_model: None,
        };
        let calls: Vec<CallRow> = given("calls").iter().map(call).collect();
        let on = waiting_on(&tasks, &calls.iter().collect::<Vec<_>>());
        let ids = |of: &[&HomeTask]| {
            of.iter()
                .map(|task| task.task_id.clone())
                .collect::<Vec<_>>()
        };
        let ours = json!({
            "issues": ids(&on.issues),
            "ready": ids(&on.ready),
            "abandoned": ids(&on.abandoned),
            "count": on.count(),
        });
        assert_eq!(vector["output"], ours, "{vector}");
    }
}
