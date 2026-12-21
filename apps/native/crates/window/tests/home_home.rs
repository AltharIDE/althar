//! What the home's screen lists (`features/home/HomeView.tsx`, its part that isn't drawing; the renderer's
//! `home.test.tsx`, its cases of the lines alone: the screen as it is drawn is the view's).
#![cfg(feature = "wip-home")]

mod board_fixtures;

use std::collections::HashMap;

use althar_contract::{HomeEvent, ProjectInk};
use althar_window::features::home::needs::ProjectRef;
use althar_window::features::home::screen::{Line, LineIcon, line_of};
use board_fixtures::{change_json, decoded, over};
use jiff::Timestamp;
use serde_json::{Value, json};

const AT: &str = "2026-10-07T09:20:00.000Z";

fn about() -> Value {
    json!({ "id": "t5", "threadId": "th5", "slug": "name-it", "title": "Name it better" })
}

fn step(with: Value) -> HomeEvent {
    decoded(json!({
        "kind": "step", "id": "e", "at": AT, "projectId": "p1", "task": about(),
        "result": over(
            json!({
                "step": "implement", "round": 0, "summary": "Did the task.\nAnd more.", "change": null,
                "verdict": null, "findings": [], "built": null, "evidence": [], "unverified": null, "agentId": null,
            }),
            with,
        ),
    }))
}

fn line(event: &HomeEvent) -> Option<Line> {
    let projects = HashMap::from([(
        "p1".to_owned(),
        ProjectRef {
            seed: "p1".to_owned(),
            ink: ProjectInk::Teal,
            name: "kestrel".to_owned(),
        },
    )]);
    let now: Timestamp = "2026-10-07T12:00:00.000Z"
        .parse()
        .unwrap_or_else(|error| panic!("a time: {error}"));
    line_of(event, &projects, now)
}

fn said(event: &HomeEvent) -> Line {
    line(event).unwrap_or_else(|| panic!("a line"))
}

#[test]
fn says_what_the_loop_did_in_a_line_each() {
    let opened = said(&step(
        json!({ "step": "publish", "change": change_json(json!({})) }),
    ));
    assert_eq!(opened.icon, LineIcon::Pr);
    assert_eq!(opened.what, "Pull request #12 opened");
    assert_eq!(opened.detail.as_deref(), Some("Name it better"));
    let pushed = said(&step(
        json!({ "step": "publish", "summary": "Pushed the branch." }),
    ));
    assert_eq!(pushed.icon, LineIcon::Pr);
    assert_eq!(pushed.what, "Pushed the branch.");
    assert_eq!(
        said(&step(json!({ "step": "review", "verdict": "pass" }))).what,
        "Review passed"
    );
    let finding = json!({ "severity": "major", "file": null, "line": null, "claim": "Wrong." });
    assert_eq!(
        said(&step(
            json!({ "step": "review", "verdict": "changes_requested", "findings": [finding] })
        ))
        .what,
        "Review found 1 issue"
    );
    assert_eq!(
        said(&step(
            json!({ "step": "review", "verdict": "changes_requested", "findings": [finding, finding] })
        ))
        .what,
        "Review found 2 issues"
    );
    assert_eq!(
        said(&step(
            json!({ "step": "review", "verdict": "changes_requested" })
        ))
        .what,
        "Review asked for changes"
    );
    let implemented = said(&step(json!({})));
    assert_eq!(implemented.what, "Implement finished");
    assert_eq!(implemented.detail.as_deref(), Some("Name it better"));
    assert_eq!(implemented.thread_id.as_deref(), Some("th5"));
    let dealt = json!({
        "kind": "dealt", "id": "d", "at": AT, "projectId": "p1", "task": about(), "about": "stall",
        "title": "Went quiet.", "description": "Started afresh.",
    });
    let quiet = said(&decoded(dealt.clone()));
    assert_eq!(quiet.icon, LineIcon::Clock);
    assert_eq!(quiet.what, "Went quiet.");
    assert_eq!(quiet.detail.as_deref(), Some("Name it better"));
    assert_eq!(
        line(&decoded(over(dealt, json!({ "projectId": "gone" })))),
        None
    );
    let answered = |with: Value| {
        said(&decoded(over(
            json!({ "kind": "answered", "id": "a", "at": AT, "count": 1 }),
            with,
        )))
        .what
    };
    assert_eq!(answered(json!({})), "Answered 1 permission ask");
    assert_eq!(
        answered(json!({ "by": "coordinator" })),
        "Coordinator answered 1 permission ask"
    );
    assert_eq!(
        answered(json!({ "count": 3, "by": "coordinator" })),
        "Coordinator answered 3 permission asks"
    );
}
