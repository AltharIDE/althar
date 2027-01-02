//! Where a task stands, as its header says it, in the cases its screen's tests don't reach: a lead following up, a held
//! step whose agent isn't named, a stop with nothing said, a merge waiting on checks (`taskStanding.test.ts`);
//! and what opens the thread.

use althar_contract::ThreadSnapshot;
use althar_window::features::task::opening::{REQUEST, opening_of};
use althar_window::features::task::standing::{StandingBy, elapsed_of, status_of, waits_as_read};
use althar_window::shared::thread::blocks::Block;
use althar_window::shared::thread::rounds::RoundBlock;
use serde_json::{Value, json};

/// `fixtures.snapshot`, its task and its head with `task` and `over` laid over them.
fn snapshot(task: Value, over: Value) -> ThreadSnapshot {
    let mut base = json!({
        "threadId": "th1", "cursor": 10,
        "project": { "id": "p1", "name": "kestrel" },
        "host": { "product": "github", "name": "GitHub", "webUrl": "https://github.com", "connected": true },
        "task": {
            "id": "t1", "title": "Add a retry", "description": "", "request": null,
            "slug": "add-a-retry", "state": "active", "branch": "althar/add-a-retry",
            "worktree": "/w/kestrel", "baseRef": "main", "phase": "running", "waits": null,
            "queued": null, "steps": [], "lead": null, "step": null, "stepAt": null,
            "startedAt": null, "settledAt": null, "issue": null, "changes": [], "files": [],
            "commits": 0, "here": [], "merged": [], "actions": ["stop", "abandon"],
            "planId": null, "runnables": [], "launches": [],
            "resolveConflicts": { "task": null, "project": false },
            "allowEverything": { "task": false, "project": false },
        },
        "session": {
            "id": "s1", "agentId": "claude-code", "agentName": "Claude Code", "state": "active",
            "model": "opus", "account": null, "effort": "high", "models": ["opus", "sonnet"],
            "turnRunning": false, "turnStartedAt": null, "turnEndedAt": null, "held": true,
            "context": null, "background": [],
        },
        "attention": [], "items": [], "earlier": false, "reports": [],
    });
    lay(&mut base["task"], task);
    for (key, value) in over.as_object().unwrap() {
        if key == "session" && value.is_object() {
            lay(&mut base["session"], value.clone());
        } else {
            base[key] = value.clone();
        }
    }
    serde_json::from_value(base).unwrap()
}

fn lay(base: &mut Value, over: Value) {
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
}

fn stands(snapshot: &ThreadSnapshot) -> String {
    status_of(
        snapshot,
        &[],
        &StandingBy {
            agent_name: &|id| id.to_owned(),
            place: "This Mac",
            merge_waits: &waits_as_read,
            clock: &|at| format!("<{at}>"),
        },
    )
    .state
}

#[test]
fn says_its_lead_is_following_up_on_a_round_of_work_after_its_plan() {
    let following = snapshot(
        json!({ "step": "implement", "followUp": true }),
        json!({ "session": { "turnRunning": true } }),
    );
    assert_eq!(stands(&following), "Following up");
}

#[test]
fn names_the_agent_a_held_step_waits_for_by_its_id_where_it_isnt_told_the_agents_name() {
    let until = "2026-10-03T15:40:00.000Z";
    let held = snapshot(
        json!({ "waits": { "agentId": "codex", "until": until } }),
        json!({}),
    );
    assert_eq!(
        stands(&held),
        format!("The work waits: codex is out of usage until <{until}>")
    );
}

#[test]
fn counts_a_stopped_task_with_nothing_in_its_thread_until_now() {
    let stopped = snapshot(
        json!({ "phase": "stopped", "startedAt": "2026-10-07T09:00:00.000Z" }),
        json!({ "session": null }),
    );
    assert_eq!(
        elapsed_of(&stopped, &[], "2026-10-07T09:12:00.000Z").as_deref(),
        Some("12m")
    );
}

#[test]
fn says_a_merge_waiting_on_checks_in_the_same_words_whether_its_ship_or_its_line_waits() {
    let shipping = |far: &str| {
        snapshot(
            json!({
                "step": "publish",
                "shipping": { "route": { "review": true, "far": far }, "at": "merge" },
            }),
            json!({ "session": null }),
        )
    };
    assert_eq!(stands(&shipping("merge")), "Merges once checks pass");
    let line = snapshot(
        json!({
            "step": "checks_running",
            "changes": [{
                "product": "github", "number": 12, "title": "Add a retry",
                "url": "https://github.com/kestrel/api/pull/12", "state": "open", "draft": false,
                "noun": "pull request", "short": "PR", "prefix": "#",
                "repository": "kestrel/api", "slug": null, "additions": 12, "deletions": 3,
                "changedFiles": 2, "head": "abc123",
                "checks": {
                    "outcome": "failed", "passed": 1, "failed": 1, "running": 0, "total": 2,
                    "failing": ["test"],
                    "list": [
                        { "name": "test", "state": "failed", "summary": "2 failed" },
                        { "name": "lint", "state": "passed", "summary": null },
                    ],
                },
                "listening": true, "localHead": null, "unpushed": 0, "diverged": null,
                "whenGreen": { "state": "waiting" },
            }],
        }),
        json!({ "session": null }),
    );
    assert_eq!(stands(&line), "Merges once checks pass");
    // Called off, it no longer says it merges.
    assert_ne!(stands(&shipping("ready")), "Merges once checks pass");
}

#[test]
fn opens_with_what_was_asked_once_the_threads_start_is_held() {
    let now = "2026-10-07T09:12:00Z".parse().unwrap();
    let asked = snapshot(json!({ "request": "Retry the refunds" }), json!({}));
    let Some(RoundBlock::Block(Block::You(you))) = opening_of(&asked, false, now) else {
        panic!("it opens with nothing");
    };
    assert_eq!(
        (you.id.as_str(), you.text.as_str()),
        (REQUEST, "Retry the refunds")
    );
    assert!(opening_of(&asked, true, now).is_none());
    assert!(opening_of(&snapshot(json!({}), json!({})), false, now).is_none());
}

#[test]
fn a_reviews_thread_opens_with_the_pull_request_it_reviews() {
    let now = "2026-10-07T09:12:00Z".parse().unwrap();
    let opened = |product: &str| {
        let review = json!({
            "additions": 3, "author": "mira", "blocking": 0, "deletions": 1, "findings": 0, "number": 12,
            "outside": false, "posted": null, "product": product, "repository": "kestrel/api",
            "title": "Retry the refunds", "url": "https://code.test/12", "verdict": null,
        });
        let asked = snapshot(
            json!({ "request": "Review it", "review": review }),
            json!({}),
        );
        let Some(RoundBlock::Block(Block::You(you))) = opening_of(&asked, false, now) else {
            panic!("it opens with nothing");
        };
        serde_json::to_value(you.links).unwrap()
    };
    assert_eq!(
        opened("github"),
        json!([{
            "kind": "change", "product": "github", "key": "PR #12", "title": "Retry the refunds",
            "url": "https://code.test/12", "state": "open", "repository": "kestrel/api",
        }])
    );
    assert_eq!(opened("gitlab")[0]["key"], "PR !12");
}
