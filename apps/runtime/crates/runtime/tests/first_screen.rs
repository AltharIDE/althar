//! What the window's first screen is drawn from is answered before it shows: nothing it asks for waits on what only starts
//! once it has, as an agent's sign-in check does.

#![cfg(unix)]

mod support;

use serde_json::json;
use support::{Window, profile, start, store};

const AT: &str = "2026-11-01T10:00:00.000Z";

#[test]
fn a_thread_and_a_coordinators_screen_open_before_the_first_screen_shows() {
    let ones = |kind: &str| format!("{kind}_{}", "1".repeat(32));
    let (project, thread, person) = (ones("proj"), ones("thr"), ones("act"));
    let (task, lead) = (ones("task"), format!("thr_{}", "2".repeat(32)));
    // Its coordinator last ran on one whose sign-in its own command says.
    let session = ones("sess");
    let profile = profile();
    let rows = format!(
        "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{project}', 'shop', 'Shop', '{person}', '{AT}');
         INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('{thread}', '{project}', 'coordinator', '{person}', '{AT}');
         INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at) VALUES ('{task}', '{project}', 'Pay', 'pay', 'open', '{person}', '{AT}');
         INSERT INTO threads (id, project_id, task_id, kind, created_at) VALUES ('{lead}', '{project}', '{task}', 'task', '{AT}');
         INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, state, started_at, ended_at) VALUES ('{session}', '{project}', '{thread}', 'claude-code', 'completed', '{AT}', '{AT}');"
    );
    store(profile.path()).execute_batch(&rows).unwrap();
    let mut app = start(profile.path());
    app.ready();
    let mut window = Window::drawing(app);
    let of_thread = window.call("GetThread", json!({ "threadId": lead }));
    of_thread.unwrap();
    let coordinator = window.call("GetCoordinator", json!({ "projectId": project }));
    let suggested = &coordinator.unwrap()["suggested"];
    // Its sign-in is checked later: until then it is taken to be there.
    assert_eq!(suggested["available"], true, "{suggested}");
    window.stop();
}
