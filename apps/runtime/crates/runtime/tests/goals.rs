//! A goal the person stopped, over the calls their window makes. Its thread is a coordinator's, as this runtime runs no task's
//! lead yet: that the next launch starts nothing on one paused is shown with a lead at work, below the calls
//! (crates/sessions/tests/live/goals.rs).

#![cfg(unix)]

mod support;

use std::path::Path;

use serde_json::json;
use support::{Window, profile, start, store};

const AT: &str = "2026-11-01T10:00:00.000Z";

fn ones(kind: &str) -> String {
    format!("{kind}_{}", "1".repeat(32))
}

fn goal(profile: &Path) -> (String, Option<String>) {
    let goal = "SELECT status, detail FROM thread_goals";
    let of = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
    store(profile).query_row(goal, [], of).unwrap()
}

fn open(profile: &Path) -> Window {
    let mut app = start(profile);
    app.ready();
    Window::open(app)
}

#[test]
fn a_goal_is_paused_as_the_person_stops_or_interrupts_its_thread_and_stays_so() {
    for stops in ["StopSession", "Interrupt"] {
        let profile = profile();
        let profile = profile.path();
        let (project, thread, person) = (ones("proj"), ones("thr"), ones("act"));
        let mut window = open(profile);
        let rows = format!(
            "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{project}', 'shop', 'Shop', '{person}', '{AT}');
             INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('{thread}', '{project}', 'coordinator', '{person}', '{AT}');
             INSERT INTO thread_goals (thread_id, generation, objective, status, rounds, round_limit) VALUES ('{thread}', 1, 'Ship it', 'active', 1, 20);"
        );
        store(profile).execute_batch(&rows).unwrap();
        // Nothing runs there now, which they are told; the goal is theirs to resume all the same.
        let refused = window.call(stops, json!({ "threadId": thread }));
        let refused = refused.unwrap_err();
        assert!(refused.to_string().contains("NoSession"), "{refused}");
        assert_eq!(goal(profile), ("paused".to_owned(), None));
        window.stop();
        let mut window = open(profile);
        window.call("GetHome", json!({})).unwrap();
        assert_eq!(goal(profile), ("paused".to_owned(), None));
        window.stop();
    }
}
