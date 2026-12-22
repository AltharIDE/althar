//! A helper's work under its row (the renderer's `thread/HelperWork.tsx`), and `/model` in a composer
//! (`composerCommands.ts`'s `modelCommandOf`).

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{AgentModels, AgentStatus};
use althar_window::features::task::helper_work::{HelperWork, LineKind, Shows};
use althar_window::shared::composer::composer_commands::model_command_of;
use althar_window::shared::models::Choice;
use althar_words::words;
use serde_json::{Value, json};
use support::opened;

fn head(items: Value) -> Value {
    let task = json!({
        "id": "t2", "title": "Look", "description": "", "request": null, "kind": "change",
        "slug": "look", "state": "active", "branch": null, "worktree": null, "baseRef": null,
        "phase": "running", "waits": null, "queued": null, "steps": [], "lead": null, "step": null,
        "stepAt": null, "startedAt": null, "settledAt": null, "issue": null, "changes": [],
        "files": [], "commits": 0, "here": [], "merged": [], "actions": [], "planId": null,
        "runnables": [], "launches": [], "resolveConflicts": { "task": null, "project": false },
        "allowEverything": { "task": false, "project": false },
    });
    json!({
        "threadId": "helper", "cursor": 10, "project": { "id": "p1", "name": "kestrel" },
        "host": null, "session": null, "attention": [], "items": items, "earlier": false,
        "reports": [], "task": task,
    })
}

#[test]
fn a_helpers_work_opens_under_its_row_and_is_read_only_while_it_is_open() {
    let opened = opened();
    let said = json!([{
        "id": "i1", "threadId": "helper", "sequence": 1, "createdAt": "2026-06-10T14:00:00.000Z",
        "updatedAt": "2026-06-10T14:00:00.000Z", "turnId": null, "status": "complete",
        "agentId": "claude-code", "model": null, "actor": "agent", "kind": "agent_message",
        "content": { "files": [], "pictures": [], "text": "It retries\nin two\nplaces.\nMore." },
    }]);
    let read = head(said);
    opened.calls.answer("GetThread", move |_| Ok(read.clone()));
    let helpers = HelperWork::new(opened.workspace.clone(), &opened.scope);
    assert_eq!(helpers.shows("helper"), None);
    assert_eq!(opened.calls.made_of("GetThread"), Vec::<Value>::new());
    helpers.toggle("helper");
    let loading = Shows::Line(words().app.task.helper_work.loading);
    assert_eq!(helpers.shows("helper"), Some(loading));
    opened.runtime.run();
    let asked = json!({ "threadId": "helper", "limit": 40 });
    assert_eq!(opened.calls.made_of("GetThread")[0], asked);
    let Some(Shows::Work(lines)) = helpers.shows("helper") else {
        panic!("its work, not {:?}", helpers.shows("helper"));
    };
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].kind, LineKind::Spoke);
    // Its first lines, on one.
    assert_eq!(lines[0].words, "It retries in two places.");
    helpers.toggle("helper");
    assert_eq!(helpers.shows("helper"), None);
}

fn models() -> Vec<AgentModels> {
    let model = |id: &str, name: &str| {
        json!({
            "id": id, "name": name, "description": null, "effort": "low",
            "efforts": [{ "id": "low", "name": "Low" }, { "id": "high", "name": "High" }],
        })
    };
    serde_json::from_value(json!([{
        "agentId": "claude-code", "blocked": [], "defaults": [], "effort": null, "images": null,
        "model": "small", "probing": false, "models": [model("small", "Small One"), model("large", "Large")],
    }]))
    .expect("models")
}

fn agents() -> Vec<AgentStatus> {
    serde_json::from_value(json!([{
        "id": "claude-code", "name": "Claude Code", "installed": true, "version": "1.0",
        "kept": false, "login": "", "guide": null, "problem": null, "signIn": "signed_in",
        "download": null, "addsAccounts": true, "ways": [], "accounts": [],
    }]))
    .expect("agents")
}

#[test]
fn model_offers_every_model_and_keeps_the_effort_the_one_picked_has() {
    let leads = Choice {
        agent_id: "claude-code".into(),
        model: Some("small".into()),
        effort: Some("high".into()),
    };
    let picked: Rc<RefCell<Vec<Choice>>> = Rc::default();
    let hears = picked.clone();
    let on = Rc::new(move |choice| hears.borrow_mut().push(choice));
    let command = model_command_of(&models(), "lead", &agents(), Some(&leads), on.clone())
        .expect("a command");
    assert_eq!(command.name, "model");
    let options = command.options.expect("its models");
    let large = options
        .iter()
        .find(|option| option.name.contains("large"))
        .expect("the other");
    assert_eq!(
        options.iter().filter(|option| option.now.is_some()).count(),
        1
    );
    assert_eq!(large.now, None);
    (large.run.as_ref().expect("a press"))();
    let next = Choice {
        model: Some("large".into()),
        ..leads.clone()
    };
    assert_eq!(*picked.borrow(), [next]);
    // With no lead to change, or no agent to change to, there is no such command.
    assert!(model_command_of(&models(), "lead", &agents(), None, on.clone()).is_none());
    assert!(model_command_of(&models(), "lead", &[], Some(&leads), on).is_none());
}
