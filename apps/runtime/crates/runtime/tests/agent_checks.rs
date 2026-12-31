//! An agent that can't be looked at: said on its own, and heard by the app, which sends a crash report of it where the
//! person lets it (packages/runtime/src/api/workspace.ts, `Status.agent`).

#![cfg(all(unix, feature = "testing"))]

mod support;

use serde_json::{Value, json};
use support::{Window, profile, start_with, store};

#[test]
fn an_agent_that_cant_be_looked_at_is_reported_by_its_name_alone() {
    let profile = profile();
    let mut app = start_with(profile.path(), &[("ALTHAR_FAKE_AGENTS", "1")]);
    app.ready();
    let mut window = Window::open(app);
    let status = |window: &mut Window| window.call("Status", json!({})).unwrap();
    let problems = |status: &Value| -> Vec<bool> {
        let agents = status["agents"].as_array().unwrap().iter();
        agents.map(|agent| agent["problem"].is_string()).collect()
    };
    assert_eq!(problems(&status(&mut window)), [false, false]);
    let broken = "ALTER TABLE agent_accounts RENAME TO agent_accounts_away";
    store(profile.path()).execute_batch(broken).unwrap();
    assert_eq!(problems(&status(&mut window)), [true, true]);
    // What the runtime tells the app apart from its answers comes on its own.
    window.call("GetMachine", json!({})).unwrap();
    let told = window.told.iter().filter(|said| said["type"] == "crash");
    let crashes = told.map(|said| &said["crash"]);
    let mut of: Vec<_> = crashes
        .filter(|crash| crash["where"] == "Status.agent")
        .map(|crash| (crash["agent"].as_str().unwrap(), &crash["how"]))
        .collect();
    of.sort_by_key(|(agent, _)| *agent);
    let handled = json!("handled");
    assert_eq!(of, [("claude-code", &handled), ("codex", &handled)]);
    window.stop();
}
