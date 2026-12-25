//! The person's MCP servers and skills, as Settings changes them (the renderer's `useAgentTools.ts` and `useSkills.ts`).

mod support;

use std::rc::Rc;

use althar_window::features::settings::agent_tools::{AgentToolsModel, Tool};
use althar_window::features::settings::skills::{SkillsModel, installs_over};
use serde_json::{Value, json};

use support::{Opened, opened};

fn row(name: &str) -> Value {
    json!({
        "name": name, "about": "https://mcp.example.dev", "failed": null, "from": null, "home": null,
        "here": { "claude": "in", "codex": "missing", "opencode": "missing" }, "offIn": [], "repository": null,
        "roles": ["lead", "reviewer", "coordinator"],
        "signIn": { "claude": "yes", "codex": "none", "opencode": "none" }, "sources": [], "way": "address",
    })
}

fn tools(checked: Option<&str>) -> Value {
    let sync = json!({ "on": false, "settle": [], "since": [], "targets": [], "errors": [] });
    json!({
        "enabled": true, "servers": [row("linear"), row("notion")], "skills": [row("dataviz")],
        "serverSync": sync, "skillSync": sync, "places": [], "checkedAt": checked,
    })
}

fn opened_on(checked: Option<&str>) -> Opened {
    let opened = opened();
    let tools = tools(checked);
    opened
        .calls
        .answer("GetAgentTools", move |_| Ok(tools.clone()));
    for tag in [
        "CheckServers",
        "CheckSetup",
        "SetToolRoles",
        "SetToolInProject",
        "SetToolSync",
    ] {
        opened.calls.accept(tag);
    }
    opened
}

fn model(opened: &Opened, servers: bool) -> Rc<AgentToolsModel> {
    let model = AgentToolsModel::new(opened.workspace.clone(), servers, &opened.scope);
    opened.runtime.run();
    model.look();
    opened.runtime.run();
    model.look();
    model
}

/// What a call was asked, without its command's id.
fn asked(opened: &Opened, tag: &str) -> Vec<Value> {
    let mut made = opened.calls.made_of(tag);
    for one in &mut made {
        one.as_object_mut().expect("a payload").remove("commandId");
    }
    made
}

#[test]
fn shows_a_change_at_once_and_reads_again_what_was_kept() {
    let opened = opened_on(None);
    let model = model(&opened, true);
    let roles = |at: usize| model.tools().expect("read").servers[at].roles.len();
    model.set_roles(Tool::Server, "linear", None, &[]);
    assert_eq!((roles(0), roles(1)), (0, 3), "at once, and that one alone");
    model.set_in_project(Tool::Server, "notion", "p1", false);
    assert_eq!(model.tools().expect("read").servers[1].off_in, ["p1"]);
    model.set_sync(Tool::Skill, true, false);
    let now = model.tools().expect("read");
    assert!(now.skill_sync.on && !now.server_sync.on);
    let before = asked(&opened, "GetAgentTools").len();
    opened.runtime.run();
    assert_eq!(
        asked(&opened, "SetToolRoles"),
        [
            json!({ "kind": "server", "name": "linear", "roles": [], "projectId": null, "repository": null })
        ]
    );
    assert!(asked(&opened, "GetAgentTools").len() > before);
    assert_eq!(roles(0), 3, "as the runtime kept it");
}

#[test]
fn asks_the_agents_how_their_servers_stand_once_and_not_where_they_were_just_asked() {
    let stale = opened_on(Some("2020-01-01T00:00:00Z"));
    model(&stale, true);
    assert_eq!(asked(&stale, "CheckServers").len(), 1);
    let now = jiff::Timestamp::now().to_string();
    let fresh = opened_on(Some(&now));
    model(&fresh, true);
    assert!(asked(&fresh, "CheckServers").is_empty());
    // The skills ask what of the person's own setup is loaded instead.
    let skills = opened_on(None);
    model(&skills, false);
    assert!(asked(&skills, "CheckServers").is_empty());
    assert_eq!(asked(&skills, "CheckSetup").len(), 1);
}

#[test]
fn says_why_a_server_couldnt_be_added_and_is_busy_until_it_is() {
    let opened = opened_on(None);
    let model = model(&opened, true);
    opened.calls.answer("AddServer", |_| {
        Err(althar_client::Failed::of(
            serde_json::from_value(json!({
                "_tag": "ApiError", "reason": "Refused", "message": "Codex has a linear already.",
            }))
            .expect("an error"),
        ))
    });
    let adding = model.add(
        &json!({ "name": "linear", "url": "https://x.dev" }),
        &["codex".into()],
    );
    assert!(model.busy(), "at once");
    let said = opened.runtime.finish(adding);
    assert_eq!(said.as_deref(), Some("Codex has a linear already."));
    assert!(!model.busy());
    assert_eq!(
        asked(&opened, "AddServer"),
        [json!({ "server": { "name": "linear", "url": "https://x.dev" }, "agents": ["codex"] })]
    );
}

fn card(installed: Value) -> Value {
    json!({
        "id": "release-notes", "name": "release-notes", "description": null, "license": "MIT", "instructions": "Write.",
        "source": { "kind": "github", "repo": "acme/skills", "ref": "HEAD", "sha": "a1", "subpath": "skills/release-notes" },
        "treeHash": "c", "files": [], "findings": [], "installable": true, "installed": installed, "changes": [],
    })
}

fn installed(repo: &str) -> Value {
    json!({
        "id": "release-notes", "source": "github", "description": null, "license": null, "repo": repo,
        "subpath": "skills/release-notes", "ref": "HEAD", "sha": "a0", "treeHash": "b", "review": "reviewed",
        "active": true, "canRollBack": false,
    })
}

#[test]
fn reviews_a_newer_version_found_as_the_skills_open_and_adds_it() {
    let opened = opened_on(None);
    let skill = installed("acme/skills");
    let kept = skill.clone();
    opened.calls.answer("ListSkills", move |_| {
        Ok(json!({ "enabled": true, "skills": [kept.clone()] }))
    });
    opened.calls.answer("CheckSkillUpdates", |_| {
        Ok(json!([{ "state": "available", "id": "release-notes", "card": card(installed("acme/skills")) }]))
    });
    opened
        .calls
        .answer("ApproveSkill", move |_| Ok(skill.clone()));
    let model = SkillsModel::new(opened.workspace.clone(), &opened.scope);
    opened.runtime.run();
    model.look();
    opened.runtime.run();
    assert!(model.available("release-notes") && !model.reviewing());
    model.review_update("release-notes");
    let open = model.card().expect("its card");
    assert_eq!(installs_over(&open), (true, None), "an update");
    model.install(false);
    assert!(model.busy(), "at once");
    opened.runtime.run();
    assert!(!model.reviewing() && !model.available("release-notes"));
    let asked = asked(&opened, "ApproveSkill");
    assert_eq!(
        (&asked[0]["sha"], &asked[0]["replace"]),
        (&json!("a1"), &json!(false))
    );
}

#[test]
fn says_which_skill_one_of_the_same_name_from_elsewhere_replaces() {
    let card = serde_json::from_value(card(installed("other/skills"))).expect("a card");
    assert_eq!(installs_over(&card), (false, Some("other/skills".into())));
}

#[test]
fn why_one_couldnt_be_removed_isnt_said_of_the_next_one_added() {
    let opened = opened_on(None);
    opened.calls.refuse(
        "UninstallSkill",
        althar_contract::ErrorCode::NotFound(Default::default()),
    );
    let model = SkillsModel::new(opened.workspace.clone(), &opened.scope);
    model.remove("dataviz");
    opened.runtime.run();
    assert!(model.error().is_some(), "said on the page");
    model.start_adding();
    assert_eq!(model.error(), None);
}
