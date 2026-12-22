//! Who changed a section's settings last, where an agent did (ADR-097, `settingChanges.test.tsx`), and in Tasks, the
//! projects whose own rules are another than what new projects start with (`tasksSettings.test.tsx`).

mod support;

use althar_contract::{ErrorCode, NewProjectDefaults};
use althar_window::features::settings::changed_by::ChangedBy;
use althar_window::features::settings::differing::DifferingProjects;
use jiff::Timestamp;
use serde_json::{Value, json};

use support::{Opened, opened};

fn change(section: &str, label: &str, by: Value, at: &str, changes: Value) -> Value {
    json!({
        "key": label, "label": label, "section": section, "by": by, "at": at, "threadId": "thr_1", "changes": changes,
    })
}

fn now() -> Timestamp {
    "2026-12-01T10:00:00Z".parse().unwrap()
}

#[test]
fn says_one_line_for_each_agent_with_what_its_change_moved_and_nothing_of_another_section() {
    let on = opened();
    let coordinator = json!({ "kind": "coordinator", "taskId": null, "title": null });
    let lead = json!({ "kind": "lead", "taskId": "tsk_1", "title": "Fix the header" });
    let changed = json!([
        change(
            "althar/tasks",
            "Rounds of review",
            coordinator.clone(),
            "2026-12-01T08:00:00Z",
            json!(["one", "two"])
        ),
        change(
            "althar/tasks",
            "Countdown",
            coordinator.clone(),
            "2026-12-01T09:00:00Z",
            json!(["three", "four"])
        ),
        change(
            "althar/tasks",
            "Sending",
            lead,
            "2026-12-01T09:30:00Z",
            Value::Null
        ),
        change(
            "althar/agents",
            "Models",
            coordinator,
            "2026-12-01T09:30:00Z",
            Value::Null
        ),
    ]);
    on.calls
        .answer("GetSettingChanges", move |_| Ok(changed.clone()));
    let model = ChangedBy::new(&on.workspace, None, &on.scope);
    assert!(model.shown("althar/tasks", now()).is_empty());
    on.runtime.run();

    let shown = model.shown("althar/tasks", now());
    assert_eq!(shown.len(), 2);
    assert!(shown[0].says.contains("Rounds of review") && shown[0].says.contains("Countdown"));
    assert!(shown[1].says.contains("Fix the header"));
    // The first few, until the rest are asked for; and those again.
    assert_eq!(shown[0].lines, ["one", "two", "three"]);
    assert!(!shown[0].more.as_ref().unwrap().1);
    assert_eq!(shown[1].more, None);
    model.toggle(&shown[0].key);
    let whole = &model.shown("althar/tasks", now())[0];
    assert_eq!(whole.lines.len(), 4);
    assert!(whole.more.as_ref().unwrap().1);
    model.toggle(&whole.key);
    assert_eq!(model.shown("althar/tasks", now())[0].lines.len(), 3);

    assert!(model.shown("althar/skills", now()).is_empty());
}

fn defaults() -> Value {
    json!({
        "accountStrategy": "most_room", "afterMergeReview": "major", "end": "draft", "moveIssues": true,
        "postScreenshots": false, "pushCommits": true, "resolveConflicts": true, "rotateAccounts": true,
        "usageLimit": "move",
    })
}

fn template() -> NewProjectDefaults {
    serde_json::from_value(defaults()).unwrap()
}

fn project(id: &str, name: &str) -> Value {
    json!({
        "id": id, "ink": "clay", "lastWorkAt": null, "name": name, "onlyAccounts": null, "repositories": [],
        "repository": null, "rotateAccounts": false, "running": 0, "slug": id, "tasks": 0,
        "usageLimit": "wait", "working": 0, "worktrees": null, "yours": 0,
    })
}

fn rules_of(id: &str) -> Value {
    json!({
        "projectId": id, "revision": 1, "permissions": "rules", "allowEverything": false,
        "alwaysAsk": ["default-branch", "force-push", "many-branches", "delete-branch", "deploy", "outside"],
        "never": [], "alwaysAllow": [], "commands": [], "end": null, "worksIn": "worktree",
        "resolveConflicts": false, "pushCommits": true, "postScreenshots": false, "trustedBots": [],
        "suggestedBots": [], "leadsReachWeb": true, "usageLimit": "move", "rotateAccounts": true,
        "accountStrategy": "most_room", "onlyAccounts": null, "branchPattern": null, "titlePattern": null,
        "moveIssues": true, "linkIssues": true, "afterMergeReview": "major",
        "repositoryFiles": { "writeSkills": false, "writeOpenSpec": false, "pushProtected": false },
        "conventions": [{ "repository": "api", "branch": null, "title": null, "template": null }],
        "sandbox": {
            "commands": ["bunx playwright", "node scripts/e2e.ts", "ps", "env -i"],
            "hosts": ["github.com", "registry.npmjs.org"],
            "edits": { "commands": { "added": [], "removed": [] }, "hosts": { "added": [], "removed": [] } },
        },
        "tally": [
            { "kind": "outside", "asked": 13, "allowed": 13, "refused": 0, "workedAround": 0 },
            { "kind": "unclear", "asked": 0, "allowed": 0, "refused": 5, "workedAround": 4 },
        ],
    })
}

/// A project's rules: as the template has them, with no end chosen; Heron's own usage limit and pushes.
fn rules_with(id: &str) -> Value {
    let mut rules = rules_of(id);
    let has = rules.as_object_mut().unwrap();
    has.extend(defaults().as_object().unwrap().clone());
    has.insert("end".into(), Value::Null);
    if id == "p2" {
        has.insert("usageLimit".into(), json!("wait"));
        has.insert("pushCommits".into(), json!(false));
    }
    rules
}

/// Two projects: Kestrel as the template has it, with no end chosen; Heron with its own usage limit and pushes.
fn projects(on: &Opened) {
    let listed =
        json!({ "cursor": 0, "projects": [project("p1", "Kestrel"), project("p2", "Heron")] });
    on.calls.answer("ListProjects", move |_| Ok(listed.clone()));
    on.calls.answer("GetProjectRules", |asked| {
        Ok(rules_with(asked["projectId"].as_str().unwrap()))
    });
}

#[test]
fn says_which_projects_have_another_value_and_brings_them_in_line_in_one_press() {
    let on = opened();
    projects(&on);
    let model = DifferingProjects::new(on.workspace.clone(), &on.scope);
    assert!(model.differing(&template()).is_empty());
    on.runtime.run();
    // The projects are read, then each one's rules.
    let _ = model.differing(&template());
    on.runtime.run();
    let differing = model.differing(&template());
    let rows: Vec<_> = differing.iter().map(|(key, _)| *key).collect();
    assert_eq!(rows, ["pushCommits", "usageLimit"]);
    let (_, usage) = &differing[1];
    assert_eq!(usage.len(), 1);
    assert_eq!(
        (usage[0].name.as_str(), &usage[0].value),
        ("Heron", &json!("wait"))
    );

    // Kept, it says the project's rules as they are now.
    on.calls.answer("SetProjectRules", |asked| {
        Ok(rules_with(asked["projectId"].as_str().unwrap()))
    });
    model.in_every_project("usageLimit", &template());
    assert_eq!(model.busy(), Some("usageLimit"));
    on.runtime.run();
    assert_eq!((model.busy(), model.failed()), (None, None));
    let sent = on.calls.made_of("SetProjectRules");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (&sent[0]["projectId"], &sent[0]["usageLimit"]),
        (&json!("p2"), &json!("move"))
    );

    on.calls
        .refuse("SetProjectRules", ErrorCode::NotFound(Default::default()));
    model.in_every_project("pushCommits", &template());
    on.runtime.run();
    assert_eq!(model.busy(), None);
    assert!(model.failed().is_some());
}
